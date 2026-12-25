// =============================================================================
// AI 后端能力扩展路由（/api/v1/ai）
// 定位：作为你的 AI 后端练手试验场，当前已实现“自然语言情绪/场景点歌”。
// 后续你可以在此继续扩展：
//   - SSE 流式对话（axum::response::Sse）
//   - 听歌记录向量化 + RAG 个性化推荐
//   - Function Calling 自动控制播放器切歌/建歌单
// =============================================================================

use std::time::Instant;

use axum::{
    extract::{Extension, State},
    http::HeaderMap,
    routing::post,
    Json, Router,
};
use musicfree_types::ApiResponse;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{AppError, AppResult};
use crate::middleware::auth::OptionalAuthUser;
use crate::middleware::rate_limit::check_ai_daily_quota;
use crate::middleware::request_id::RequestId;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/recommend", post(ai_recommend))
}

/// 前端发来的自然语言心情/场景输入
#[derive(Debug, Deserialize)]
struct RecommendReq {
    prompt: String,
}

/// 返回给前端的推荐结果：说明文字 + 可直接点搜的关键词列表
#[derive(Debug, Serialize)]
struct RecommendResp {
    /// "llm" 表示走真实大模型；"local_fallback" 表示未配 Key 时的本地规则兜底
    mode: String,
    summary: String,
    keywords: Vec<String>,
}

/// POST /api/v1/ai/recommend
/// 若 `.env` 中配置了 `LLM_BASE_URL` 与 `LLM_API_KEY`，则调用 OpenAI 兼容 Chat Completions 接口；
/// 否则平滑回退到内置关键词规则，确保没买 API Key 时也能正常联调前端。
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

    // 每日 AI 调用额度保护（按登录用户或来源 IP 计数，防止大模型费用被刷爆）
    check_ai_daily_quota(&state, &headers, user.as_ref().map(|u| u.user_id.as_str())).await?;

    // 分支 1：已配置大模型接口时，发送标准 OpenAI 兼容对话请求并解析结构化 JSON 输出
    if let (Some(base), Some(key)) = (&state.config.llm_base_url, &state.config.llm_api_key) {
        let model = state
            .config
            .llm_model
            .clone()
            .unwrap_or_else(|| "gpt-4o-mini".to_string());
        let endpoint = format!("{}/chat/completions", base.trim_end_matches('/'));
        let body = json!({
            "model": model,
            "temperature": 0.7,
            "messages": [
                {
                    "role": "system",
                    "content": "你是 MusicFree 的 AI 音乐策展师。根据用户输入的心情或场景，返回一段简短高级的中文推荐语，并给出 3-5 个可直接用于音乐搜索的中文/英文关键词（歌名或歌手）。请严格输出 JSON：{\"summary\":\"...\",\"keywords\":[\"...\"]}"
                },
                { "role": "user", "content": prompt }
            ]
        });

        if let Ok(resp) = state
            .engine
            .http_client()
            .post(&endpoint)
            .bearer_auth(key)
            .json(&body)
            .send()
            .await
        {
            if let Ok(val) = resp.json::<Value>().await {
                if let Some(content) = val
                    .pointer("/choices/0/message/content")
                    .and_then(|v| v.as_str())
                {
                    if let Ok(parsed) = serde_json::from_str::<Value>(content) {
                        let summary = parsed
                            .get("summary")
                            .and_then(|v| v.as_str())
                            .unwrap_or("已为你定制今日歌单关键词")
                            .to_string();
                        let keywords = parsed
                            .get("keywords")
                            .and_then(|v| v.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|i| i.as_str().map(|s| s.to_string()))
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_else(|| vec![prompt.to_string()]);
                        return Ok(Json(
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
                        ));
                    }
                }
            }
        }
    }

    // 分支 2：未配置大模型 Key（或调用失败）时的轻量本地规则兜底
    let keywords = if prompt.contains("代码") || prompt.contains("专注") || prompt.contains("学习")
    {
        vec![
            "Lo-Fi".into(),
            "坂本龙一".into(),
            "Synthwave".into(),
            "纯音乐 专注".into(),
        ]
    } else if prompt.contains("深夜") || prompt.contains("雨") || prompt.contains("emo") {
        vec![
            "陈奕迅".into(),
            "方大同".into(),
            "Cigarettes After Sex".into(),
            "孙燕姿".into(),
        ]
    } else {
        vec![
            "周杰伦".into(),
            "陶喆".into(),
            "林俊杰".into(),
            "Daft Punk".into(),
        ]
    };

    Ok(Json(
        ApiResponse::ok(
            RecommendResp {
                mode: "local_fallback".to_string(),
                summary: format!(
                    "已根据「{prompt}」生成精选检索词（在 .env 配置 LLM_API_KEY 后可开启大模型深度策展）"
                ),
                keywords,
            },
            start.elapsed().as_millis() as u64,
            false,
        )
        .with_request_id(req_id.0),
    ))
}
