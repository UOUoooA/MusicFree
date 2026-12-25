// =============================================================================
// AI 音乐顾问路由模块（/api/v1/ai · 真实大模型 BYOK 流式透传版）
// 路由清单：
//   - GET    /api/v1/ai/status                   查询服务端是否预置默认大模型
//   - POST   /api/v1/ai/test                     真实握手测试用户的 API 地址、Key 与模型名
//   - POST   /api/v1/ai/recommend                一次性调用真实模型推荐（未配置返回 41201）
//   - POST   /api/v1/ai/chat/stream              真 SSE 逐 Token 流式对话 + 听歌画像 + 真曲目召回
//   - GET    /api/v1/ai/conversations            查询当前用户历史对话列表
//   - GET    /api/v1/ai/conversations/{id}/messages 拉取会话内多轮消息与推荐曲目
//   - DELETE /api/v1/ai/conversations/{id}       删除指定对话（含防越权校验）
// =============================================================================

use std::convert::Infallible;
use std::time::Instant;

use axum::{
    extract::{Extension, Path, State},
    http::HeaderMap,
    response::sse::{Event, KeepAlive, Sse},
    routing::{delete, get, post},
    Json, Router,
};
use futures::stream::{self, Stream, StreamExt};
use musicfree_types::{AiChatMessage, AiConversationSummary, ApiResponse};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::error::{AppError, AppResult};
use crate::middleware::auth::{AuthUser, OptionalAuthUser};
use crate::middleware::rate_limit::check_ai_daily_quota;
use crate::middleware::request_id::RequestId;
use crate::services::ai_service::{self, ClientLlmConfig, SearchTagFilter};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/status", get(ai_status))
        .route("/test", post(ai_test_connection))
        .route("/recommend", post(ai_recommend))
        .route("/chat/stream", post(ai_chat_stream))
        .route("/conversations", get(list_conversations))
        .route("/conversations/{id}/messages", get(get_messages))
        .route("/conversations/{id}", delete(delete_conversation))
}

#[derive(Debug, Serialize)]
struct AiStatusResp {
    server_configured: bool,
    default_model: Option<String>,
}

#[derive(Debug, Serialize)]
struct AiTestResp {
    ok: bool,
    model: String,
    latency_ms: u64,
    reply_preview: String,
}

#[derive(Debug, Deserialize)]
struct RecommendReq {
    prompt: String,
    llm_config: Option<ClientLlmConfig>,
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
    /// 用户自备大模型凭据（BYOK），仅本次请求内存透传，绝不写库或写日志
    llm_config: Option<ClientLlmConfig>,
}

/// GET /api/v1/ai/status：告知前端服务端是否已预置默认模型（不含敏感 Key）
async fn ai_status(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
) -> Json<ApiResponse<AiStatusResp>> {
    let (server_configured, default_model) = ai_service::server_llm_status(&state);
    Json(
        ApiResponse::ok(
            AiStatusResp {
                server_configured,
                default_model,
            },
            0,
            false,
        )
        .with_request_id(req_id.0),
    )
}

/// POST /api/v1/ai/test：真实测试用户填写的模型接口连通性
async fn ai_test_connection(
    Extension(req_id): Extension<RequestId>,
    Json(cfg): Json<ClientLlmConfig>,
) -> AppResult<Json<ApiResponse<AiTestResp>>> {
    let model = cfg.model.trim().to_string();
    let (latency_ms, reply_preview) = ai_service::test_llm_connection(&cfg).await?;
    Ok(Json(
        ApiResponse::ok(
            AiTestResp {
                ok: true,
                model,
                latency_ms,
                reply_preview,
            },
            latency_ms,
            false,
        )
        .with_request_id(req_id.0),
    ))
}

/// POST /api/v1/ai/recommend：真实大模型一次性推荐（未配置则返回 41201）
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

    let llm = ai_service::resolve_llm_config(&state, req.llm_config.as_ref())?;
    let taste =
        ai_service::load_user_taste_profile(&state, user.as_ref().map(|u| u.user_id.as_str()))
            .await;
    let (summary, keywords) = ai_service::call_llm_once(&llm, prompt, &taste).await?;

    Ok(Json(
        ApiResponse::ok(
            RecommendResp {
                mode: "llm".to_string(),
                summary,
                keywords,
            },
            start.elapsed().as_millis() as u64,
            false,
        )
        .with_request_id(req_id.0),
    ))
}

/// POST /api/v1/ai/chat/stream
/// 真·上游大模型逐 Token 流式透传架构：
///   1. 严格校验每日配额与真实大模型配置（未配置直接返回 HTTP 412 / 业务码 41201）；
///   2. 同步向真实大模型发起 `stream: true` 建连，若 Key 错误 / 余额不足 / 模型不存在，
///      在建立 SSE 流之前直接返回精确的 HTTP 502 / 业务码 50201 错误文案；
///   3. 建连成功后，后台实时消费上游 `bytes_stream()`，经过 `SearchTagFilter` 零延迟
///      向前端透传每一个真实 Token（`event: delta`）；
///   4. 流结束后自动提取 `[[SEARCH: ...]]` 关键词并发召回 6 首真实高清歌曲（`event: tracks`）
///      并落库持久化到 `ai_messages`（`event: done`）。
async fn ai_chat_stream(
    State(state): State<AppState>,
    OptionalAuthUser(user): OptionalAuthUser,
    headers: HeaderMap,
    Json(req): Json<ChatStreamReq>,
) -> AppResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let prompt = req.prompt.trim().to_string();
    if prompt.is_empty() || prompt.chars().count() > 600 {
        return Err(AppError::BadRequest(
            "请输入 1~600 字以内的对话内容".to_string(),
        ));
    }

    let uid_opt = user.as_ref().map(|u| u.user_id.clone());
    check_ai_daily_quota(&state, &headers, uid_opt.as_deref()).await?;

    // 1. 解析真实大模型凭据（彻底告别 Mock，未配置直接 41201 引导前往设置）
    let llm = ai_service::resolve_llm_config(&state, req.llm_config.as_ref())?;

    // 2. 先校验会话归属权、加载历史多轮上下文与真实听歌画像（先于落库，避免上游失败留脏消息）
    let taste = ai_service::load_user_taste_profile(&state, uid_opt.as_deref()).await;
    let existing_history = match (uid_opt.as_deref(), req.conversation_id.as_deref()) {
        (Some(uid), Some(cid)) if !cid.trim().is_empty() => {
            ai_service::get_conversation_messages(&state, uid, cid).await?
        }
        _ => Vec::new(),
    };

    // 3. 同步向真实大模型发起 `stream: true` 请求，确保认证/余额/模型错误能即时透出
    let endpoint = ai_service::build_chat_completions_url(&llm.base_url);
    let llm_client = ai_service::build_llm_http_client();
    let messages = ai_service::build_llm_messages(&prompt, &taste, &existing_history);

    let mut upstream_req = llm_client.post(&endpoint).json(&json!({
        "model": llm.model,
        "stream": true,
        "temperature": 0.75,
        "messages": messages,
    }));
    if !llm.api_key.is_empty() {
        upstream_req = upstream_req.bearer_auth(&llm.api_key);
    }

    let upstream_resp = upstream_req
        .send()
        .await
        .map_err(|e| AppError::Upstream(format!("无法连接到模型接口，请检查网络或配置：{e}")))?;

    let status_code = upstream_resp.status().as_u16();
    if !(200..300).contains(&status_code) {
        let err_body = upstream_resp.text().await.unwrap_or_default();
        return Err(AppError::Upstream(ai_service::format_upstream_llm_error(
            status_code,
            &err_body,
        )));
    }

    // 4. 上游建连成功后再正式创建/复用会话并落库本轮用户提问
    let (conv_id_opt, conv_title, _) = ai_service::prepare_user_turn(
        &state,
        uid_opt.as_deref(),
        req.conversation_id.as_deref(),
        &prompt,
        &llm.model,
    )
    .await?;

    let (tx, rx) = mpsc::channel::<Event>(64);
    let state_bg = state.clone();
    let model_name = llm.model.clone();

    // 5. 后台异步实时透传上游每一个真实 Token，并提取尾部曲目检索标签
    tokio::spawn(async move {
        let meta_json = json!({
            "conversation_id": conv_id_opt,
            "title": conv_title,
            "model": model_name,
            "personalized": taste.is_personalized(),
        });
        if tx
            .send(Event::default().event("meta").data(meta_json.to_string()))
            .await
            .is_err()
        {
            return;
        }

        let mut filter = SearchTagFilter::new();
        let mut full_clean_text = String::new();
        let mut byte_stream = upstream_resp.bytes_stream();
        let mut line_buf = String::new();

        while let Some(chunk_res) = byte_stream.next().await {
            let Ok(bytes) = chunk_res else {
                let _ = tx
                    .send(
                        Event::default()
                            .event("error")
                            .data(json!({ "message": "模型流式传输中途断开" }).to_string()),
                    )
                    .await;
                break;
            };

            let piece = String::from_utf8_lossy(&bytes);
            line_buf.push_str(&piece);

            while let Some(nl_pos) = line_buf.find('\n') {
                let line = line_buf[..nl_pos].trim().to_string();
                line_buf = line_buf[nl_pos + 1..].to_string();

                let Some(data) = line.strip_prefix("data:") else {
                    continue;
                };
                let data = data.trim();
                if data.is_empty() || data == "[DONE]" {
                    continue;
                }

                if let Ok(val) = serde_json::from_str::<Value>(data) {
                    if let Some(delta_text) = val
                        .pointer("/choices/0/delta/content")
                        .and_then(|v| v.as_str())
                    {
                        let safe = filter.push(delta_text);
                        if !safe.is_empty() {
                            full_clean_text.push_str(&safe);
                            let delta_json = json!({ "text": safe });
                            if tx
                                .send(Event::default().event("delta").data(delta_json.to_string()))
                                .await
                                .is_err()
                            {
                                return;
                            }
                        }
                    }
                }
            }
        }

        // 冲刷过滤器尾部残余正文，并获取模型推荐的关键词
        let (tail_text, mut keywords) = filter.finish();
        if !tail_text.is_empty() {
            full_clean_text.push_str(&tail_text);
            let _ = tx
                .send(
                    Event::default()
                        .event("delta")
                        .data(json!({ "text": tail_text }).to_string()),
                )
                .await;
        }

        // 双重保险：如果模型本轮列出了具体推荐曲目但漏写了 [[SEARCH:...]]，自动从正文精准补提
        if keywords.is_empty() {
            keywords = ai_service::extract_fallback_keywords(&full_clean_text);
        }

        // 若模型本轮给出了推荐歌曲指令，并发召回真实高清曲目列表
        let tracks = if !keywords.is_empty() {
            let _ = tx
                .send(
                    Event::default()
                        .event("status")
                        .data(json!({ "phase": "fetching_tracks" }).to_string()),
                )
                .await;
            ai_service::fetch_recommended_tracks(&state_bg, &keywords).await
        } else {
            Vec::new()
        };

        if !keywords.is_empty() || !tracks.is_empty() {
            let tracks_json = json!({
                "keywords": keywords,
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
        }

        // 持久化完整回复与召回曲目到 ai_messages
        let saved_msg_id = if let Some(cid) = conv_id_opt.as_deref() {
            if !full_clean_text.trim().is_empty() {
                ai_service::save_assistant_turn(
                    &state_bg,
                    cid,
                    &full_clean_text,
                    &keywords,
                    &tracks,
                )
                .await
                .ok()
            } else {
                None
            }
        } else {
            None
        };

        let done_json = json!({
            "conversation_id": conv_id_opt,
            "message_id": saved_msg_id,
            "model": model_name,
        });
        let _ = tx
            .send(Event::default().event("done").data(done_json.to_string()))
            .await;
    });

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
