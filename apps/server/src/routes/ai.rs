use std::time::Instant;

use axum::{extract::State, routing::post, Json, Router};
use musicfree_types::ApiResponse;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/recommend", post(ai_recommend))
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

/// AI 语义点歌接口（配置 LLM_BASE_URL / LLM_API_KEY 后直连 OpenAI 兼容大模型）
async fn ai_recommend(
    State(state): State<AppState>,
    Json(req): Json<RecommendReq>,
) -> Json<ApiResponse<RecommendResp>> {
    let start = Instant::now();
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return Json(ApiResponse::err(400, "请输入你此刻的心情或听歌场景", 0));
    }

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
                if let Some(content) = val.pointer("/choices/0/message/content").and_then(|v| v.as_str()) {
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
                        return Json(ApiResponse::ok(
                            RecommendResp {
                                mode: "llm".to_string(),
                                summary,
                                keywords,
                            },
                            start.elapsed().as_millis() as u64,
                            false,
                        ));
                    }
                }
            }
        }
    }

    // 未配置大模型 Key 时的轻量本地规则兜底（开箱即可联调测试）
    let keywords = if prompt.contains("代码") || prompt.contains("专注") || prompt.contains("学习") {
        vec!["Lo-Fi".into(), "坂本龙一".into(), "Synthwave".into(), "纯音乐 专注".into()]
    } else if prompt.contains("深夜") || prompt.contains("雨") || prompt.contains("emo") {
        vec!["陈奕迅".into(), "方大同".into(), "Cigarettes After Sex".into(), "孙燕姿".into()]
    } else {
        vec!["周杰伦".into(), "陶喆".into(), "林俊杰".into(), "Daft Punk".into()]
    };

    Json(ApiResponse::ok(
        RecommendResp {
            mode: "local_fallback".to_string(),
            summary: format!("已根据「{prompt}」生成精选检索词（在 .env 配置 LLM_API_KEY 后可开启大模型深度策展）"),
            keywords,
        },
        start.elapsed().as_millis() as u64,
        false,
    ))
}
