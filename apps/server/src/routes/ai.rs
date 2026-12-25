// =============================================================================
// AI 音乐顾问路由模块（/api/v1/ai）
// 提供 Phase 3 全栈 AI 工程化能力：
//   - POST   /api/v1/ai/recommend                轻量一次性推荐（兼容 Phase 2 接口）
//   - POST   /api/v1/ai/chat/stream              SSE 真流式多轮对话 + 听歌画像注入 + 真实曲目召回
//   - GET    /api/v1/ai/conversations            查询当前用户历史对话列表
//   - GET    /api/v1/ai/conversations/{id}/messages 拉取会话内多轮消息与推荐曲目
//   - DELETE /api/v1/ai/conversations/{id}       删除指定对话（含防越权校验）
// =============================================================================

use std::convert::Infallible;
use std::time::{Duration, Instant};

use axum::{
    extract::{Extension, Path, State},
    http::HeaderMap,
    response::sse::{Event, KeepAlive, Sse},
    routing::{delete, get, post},
    Json, Router,
};
use futures::stream::{self, Stream};
use musicfree_types::{AiChatMessage, AiConversationSummary, ApiResponse};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::mpsc;

use crate::error::{AppError, AppResult};
use crate::middleware::auth::{AuthUser, OptionalAuthUser};
use crate::middleware::rate_limit::check_ai_daily_quota;
use crate::middleware::request_id::RequestId;
use crate::services::ai_service;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/recommend", post(ai_recommend))
        .route("/chat/stream", post(ai_chat_stream))
        .route("/conversations", get(list_conversations))
        .route("/conversations/{id}/messages", get(get_messages))
        .route("/conversations/{id}", delete(delete_conversation))
}

#[derive(Debug, Deserialize)]
struct RecommendReq {
    prompt: String,
}

#[derive(Debug, Serialize)]
struct RecommendResp {
    mode: String,
    summary: String,
    keywords: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ChatStreamReq {
    prompt: String,
    conversation_id: Option<String>,
}

/// POST /api/v1/ai/recommend（向后兼容旧调用，复用 ai_service 能力且零开发味文案）
async fn ai_recommend(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    OptionalAuthUser(user): OptionalAuthUser,
    headers: HeaderMap,
    Json(req): Json<RecommendReq>,
) -> AppResult<Json<ApiResponse<RecommendResp>>> {
    let start = Instant::now();
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return Err(AppError::BadRequest(
            "请输入你此刻的心情或听歌场景".to_string(),
        ));
    }

    check_ai_daily_quota(&state, &headers, user.as_ref().map(|u| u.user_id.as_str())).await?;

    let taste =
        ai_service::load_user_taste_profile(&state, user.as_ref().map(|u| u.user_id.as_str()))
            .await;
    let outcome = ai_service::run_curation(&state, prompt, &taste, &[]).await;

    Ok(Json(
        ApiResponse::ok(
            RecommendResp {
                mode: outcome.mode,
                summary: outcome.summary,
                keywords: outcome.keywords,
            },
            start.elapsed().as_millis() as u64,
            false,
        )
        .with_request_id(req_id.0),
    ))
}

/// POST /api/v1/ai/chat/stream
/// 真 SSE 流式推送：
///   1. 先完成配额检查、听歌画像加载、会话建档与用户消息落库；
///   2. 后台并发同时执行「流式乐评推送」与「真实曲库高清歌曲召回」；
///   3. 依次推送 `meta` -> 多个 `delta` -> `tracks` -> `done` 四阶段标准 SSE 事件。
async fn ai_chat_stream(
    State(state): State<AppState>,
    OptionalAuthUser(user): OptionalAuthUser,
    headers: HeaderMap,
    Json(req): Json<ChatStreamReq>,
) -> AppResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let prompt = req.prompt.trim().to_string();
    if prompt.is_empty() || prompt.chars().count() > 400 {
        return Err(AppError::BadRequest(
            "请输入 1~400 字以内的听歌心情或描述".to_string(),
        ));
    }

    let uid_opt = user.as_ref().map(|u| u.user_id.clone());
    check_ai_daily_quota(&state, &headers, uid_opt.as_deref()).await?;

    // 1. 先同步准备/校验会话并落库本轮用户提问，确保越权或不存在立即以标准 JSON 错误返回
    let (conv_id_opt, conv_title, history) = ai_service::prepare_user_turn(
        &state,
        uid_opt.as_deref(),
        req.conversation_id.as_deref(),
        &prompt,
    )
    .await?;

    let (tx, rx) = mpsc::channel::<Event>(64);
    let state_bg = state.clone();

    // 2. 启动后台异步流式生成与真实曲目召回任务
    tokio::spawn(async move {
        let taste = ai_service::load_user_taste_profile(&state_bg, uid_opt.as_deref()).await;

        // 推送元信息事件（包含会话 ID、标题以及是否融合了真实听歌画像）
        let meta_json = json!({
            "conversation_id": conv_id_opt,
            "title": conv_title,
            "personalized": taste.is_personalized(),
        });
        if tx
            .send(Event::default().event("meta").data(meta_json.to_string()))
            .await
            .is_err()
        {
            return;
        }

        // 执行策展推理
        let outcome = ai_service::run_curation(&state_bg, &prompt, &taste, &history).await;

        // 与文字流式吐字并行发起真实曲库并发召回，让用户在读完推荐语的瞬间秒见高清曲目列表！
        let state_for_tracks = state_bg.clone();
        let keywords_for_tracks = outcome.keywords.clone();
        let tracks_handle = tokio::spawn(async move {
            ai_service::fetch_recommended_tracks(&state_for_tracks, &keywords_for_tracks).await
        });

        // 按自然语义块（每次 3~5 个字符）流式推送 delta 事件
        let chars: Vec<char> = outcome.summary.chars().collect();
        let mut idx = 0;
        while idx < chars.len() {
            let end = (idx + 4).min(chars.len());
            let chunk: String = chars[idx..end].iter().collect();
            idx = end;
            let delta_json = json!({ "text": chunk });
            if tx
                .send(Event::default().event("delta").data(delta_json.to_string()))
                .await
                .is_err()
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        // 等待并行召回的真实高清曲目列表完成并推送 tracks 事件
        let tracks = tracks_handle.await.unwrap_or_default();
        let tracks_json = json!({
            "keywords": outcome.keywords,
            "tracks": tracks,
        });
        if tx
            .send(
                Event::default()
                    .event("tracks")
                    .data(tracks_json.to_string()),
            )
            .await
            .is_err()
        {
            return;
        }

        // 已登录用户将本轮完整 AI 回复与曲目快照落库
        let saved_msg_id = if let Some(cid) = conv_id_opt.as_deref() {
            ai_service::save_assistant_turn(
                &state_bg,
                cid,
                &outcome.summary,
                &outcome.keywords,
                &tracks,
            )
            .await
            .ok()
        } else {
            None
        };

        let done_json = json!({
            "conversation_id": conv_id_opt,
            "message_id": saved_msg_id,
            "model": outcome.model_name,
        });
        let _ = tx
            .send(Event::default().event("done").data(done_json.to_string()))
            .await;
    });

    // 3. 将 mpsc Receiver 转为 Axum Sse 标准事件流
    let event_stream = stream::unfold(rx, |mut receiver| async move {
        receiver
            .recv()
            .await
            .map(|ev| (Ok::<Event, Infallible>(ev), receiver))
    });

    Ok(Sse::new(event_stream).keep_alive(KeepAlive::default()))
}

/// GET /api/v1/ai/conversations：列出当前用户的历史 AI 对话
async fn list_conversations(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
) -> AppResult<Json<ApiResponse<Vec<AiConversationSummary>>>> {
    let start = Instant::now();
    let list = ai_service::list_conversations(&state, &user.user_id).await?;
    Ok(Json(
        ApiResponse::ok(list, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}

/// GET /api/v1/ai/conversations/{id}/messages：读取历史会话的完整多轮消息
async fn get_messages(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<ApiResponse<Vec<AiChatMessage>>>> {
    let start = Instant::now();
    let msgs = ai_service::get_conversation_messages(&state, &user.user_id, &id).await?;
    Ok(Json(
        ApiResponse::ok(msgs, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}

/// DELETE /api/v1/ai/conversations/{id}：删除指定对话
async fn delete_conversation(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let start = Instant::now();
    ai_service::delete_conversation(&state, &user.user_id, &id).await?;
    Ok(Json(
        ApiResponse::ok(true, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}
