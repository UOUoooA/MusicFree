// =============================================================================
// AI 音乐顾问路由模块（/api/v1/ai · 真实 Tool-Calling 音乐 Agent 流式透传版）
// 路由清单：
//   - GET    /api/v1/ai/status                       查询服务端是否预置默认大模型
//   - POST   /api/v1/ai/test                         真实握手测试用户的 API 地址、Key 与模型名
//   - POST   /api/v1/ai/recommend                    一次性调用真实模型推荐（未配置返回 41201）
//   - POST   /api/v1/ai/chat/stream                  真 SSE 流式 Agent（支持 Tool Calling + 实时行动状态 + 自动降级）
//   - GET    /api/v1/ai/conversations                查询当前用户历史对话列表
//   - GET    /api/v1/ai/conversations/{id}/messages  拉取会话内多轮消息与推荐曲目
//   - DELETE /api/v1/ai/conversations/{id}           删除指定对话（含防越权校验）
// =============================================================================

use std::collections::BTreeMap;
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
use musicfree_types::{AiChatMessage, AiConversationSummary, ApiResponse, Track};
use reqwest::{Client, Response};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::error::{AppError, AppResult};
use crate::middleware::auth::{AuthUser, OptionalAuthUser};
use crate::middleware::rate_limit::check_ai_daily_quota;
use crate::middleware::request_id::RequestId;
use crate::services::ai_service::{self, ClientLlmConfig, ResolvedLlmConfig, SearchTagFilter};
use crate::state::AppState;

/// 单轮对话允许 Agent 自主执行工具的最大轮数（防止死循环并控制响应速度）
const MAX_AGENT_TOOL_ROUNDS: usize = 3;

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

/// 流式解析 OpenAI `delta.tool_calls` 分片时的增量拼接槽
#[derive(Debug, Default)]
struct PendingToolCall {
    id: String,
    name: String,
    arguments: String,
}

/// 发起一次 OpenAI 兼容流式请求（支持按需携带 `tools` 定义）
async fn send_upstream_chat_stream(
    client: &Client,
    endpoint: &str,
    llm: &ResolvedLlmConfig,
    messages: &[Value],
    tools: Option<&Value>,
) -> Result<Response, AppError> {
    let mut body = json!({
        "model": llm.model,
        "stream": true,
        "temperature": 0.65,
        "messages": messages,
    });
    if let (Some(obj), Some(tool_defs)) = (body.as_object_mut(), tools) {
        obj.insert("tools".to_string(), tool_defs.clone());
        obj.insert("tool_choice".to_string(), json!("auto"));
    }

    let mut req = client.post(endpoint).json(&body);
    if !llm.api_key.is_empty() {
        req = req.bearer_auth(&llm.api_key);
    }
    req.send()
        .await
        .map_err(|e| AppError::Upstream(format!("无法连接到模型接口，请检查网络或配置：{e}")))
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
/// 真·Tool-Calling 音乐 Agent 流式透传架构：
///   1. 严格校验每日配额与真实大模型配置（未配置直接返回 HTTP 412 / 41201）；
///   2. 携带 4 个真实音乐工具（歌词搜歌 / 曲库核验 / 歌手档案 / 个人乐库）向大模型发起流式建连；
///      若第三方中转模型不支持 `tools`（返回 400/422/501），自动无感降级并在歌词查歌场景补做 RAG 预检；
///   3. 当模型返回 `tool_calls` 时，实时通过 SSE `status` 向前端播报 Agent 行动轨迹，
///      在后端执行真实工具并将结果回喂模型，支持最多 3 轮自主思考与查证；
///   4. 最终回复逐 Token 零延迟流式吐给前端，融合工具实查曲目与检索指令弹出正版高清歌曲卡片并落库。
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

    // 1. 解析真实大模型凭据（未配置返回 41201 引导前往配置）
    let llm = ai_service::resolve_llm_config(&state, req.llm_config.as_ref())?;

    // 2. 加载历史多轮记忆与真实听歌画像（先于落库，避免上游鉴权失败残留脏消息）
    let taste = ai_service::load_user_taste_profile(&state, uid_opt.as_deref()).await;
    let existing_history = match (uid_opt.as_deref(), req.conversation_id.as_deref()) {
        (Some(uid), Some(cid)) if !cid.trim().is_empty() => {
            ai_service::get_conversation_messages(&state, uid, cid).await?
        }
        _ => Vec::new(),
    };

    let endpoint = ai_service::build_chat_completions_url(&llm.base_url);
    let llm_client = ai_service::build_llm_http_client();
    let agent_tools = ai_service::build_agent_tools();
    let mut messages = ai_service::build_llm_messages(&prompt, &taste, &existing_history);

    // 3. 首轮建连（携带 tools 定义）；若个别中转代理明确拒绝 tools，则自动平滑降级
    let mut tools_supported = true;
    let mut pre_rag_tracks: Vec<Track> = Vec::new();
    let mut pre_rag_used_lyric = false;

    let mut first_resp =
        send_upstream_chat_stream(&llm_client, &endpoint, &llm, &messages, Some(&agent_tools))
            .await?;
    let first_status = first_resp.status().as_u16();
    if !(200..300).contains(&first_status) {
        let err_body = first_resp.text().await.unwrap_or_default();
        if matches!(first_status, 400 | 422 | 501) {
            tracing::info!(
                status = first_status,
                model = %llm.model,
                "上游模型接口未启用 tools 参数，自动平滑降级为纯流式 + 歌词 RAG 兜底模式"
            );
            tools_supported = false;
            let (rag_note, rag_tracks) =
                ai_service::maybe_prefetch_lyric_rag(&state, &prompt, &existing_history).await;
            if let Some(note) = rag_note {
                messages.push(json!({ "role": "system", "content": note }));
                pre_rag_tracks = rag_tracks;
                pre_rag_used_lyric = true;
            }
            first_resp =
                send_upstream_chat_stream(&llm_client, &endpoint, &llm, &messages, None).await?;
            let retry_status = first_resp.status().as_u16();
            if !(200..300).contains(&retry_status) {
                let retry_body = first_resp.text().await.unwrap_or_default();
                return Err(AppError::Upstream(ai_service::format_upstream_llm_error(
                    retry_status,
                    &retry_body,
                )));
            }
        } else {
            return Err(AppError::Upstream(ai_service::format_upstream_llm_error(
                first_status,
                &err_body,
            )));
        }
    }

    // 4. 上游建连确认成功后，正式创建/复用会话并落库本轮用户提问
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

    // 5. 后台执行 Agent 多步工具调用 + 最终逐 Token 零延迟流式输出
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

        let mut current_resp = first_resp;
        let mut full_clean_text = String::new();
        let mut final_keywords: Vec<String> = Vec::new();
        let mut tool_discovered_tracks: Vec<Track> = pre_rag_tracks;
        let mut used_lyric_search = pre_rag_used_lyric;

        for round in 0..=MAX_AGENT_TOOL_ROUNDS {
            let mut filter = SearchTagFilter::new();
            let mut round_clean_text = String::new();
            let mut pending_calls: BTreeMap<usize, PendingToolCall> = BTreeMap::new();
            let mut byte_stream = current_resp.bytes_stream();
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
                        // A. 解析工具调用增量（choices[0].delta.tool_calls）
                        if let Some(tc_arr) = val
                            .pointer("/choices/0/delta/tool_calls")
                            .and_then(Value::as_array)
                        {
                            for (fallback_idx, item) in tc_arr.iter().enumerate() {
                                let idx = item
                                    .get("index")
                                    .and_then(Value::as_u64)
                                    .map(|n| n as usize)
                                    .unwrap_or(fallback_idx);
                                let slot = pending_calls.entry(idx).or_default();
                                if let Some(id) = item
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.is_empty())
                                {
                                    slot.id = id.to_string();
                                }
                                if let Some(name) = item
                                    .pointer("/function/name")
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.is_empty())
                                {
                                    slot.name.push_str(name);
                                }
                                if let Some(arg_piece) =
                                    item.pointer("/function/arguments").and_then(Value::as_str)
                                {
                                    slot.arguments.push_str(arg_piece);
                                }
                            }
                        }

                        // B. 解析常规文本增量（choices[0].delta.content）
                        if let Some(delta_text) = val
                            .pointer("/choices/0/delta/content")
                            .and_then(Value::as_str)
                        {
                            let safe = filter.push(delta_text);
                            if !safe.is_empty() {
                                round_clean_text.push_str(&safe);
                                full_clean_text.push_str(&safe);
                                let delta_json = json!({ "text": safe });
                                if tx
                                    .send(
                                        Event::default()
                                            .event("delta")
                                            .data(delta_json.to_string()),
                                    )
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

            let (tail_text, round_keywords) = filter.finish();
            if !tail_text.is_empty() {
                round_clean_text.push_str(&tail_text);
                full_clean_text.push_str(&tail_text);
                let _ = tx
                    .send(
                        Event::default()
                            .event("delta")
                            .data(json!({ "text": tail_text }).to_string()),
                    )
                    .await;
            }

            // 若本轮模型发起了工具调用且尚未达上限，立即执行真实工具并回喂模型开启下一轮
            let valid_calls: Vec<(usize, PendingToolCall)> = pending_calls
                .into_iter()
                .filter(|(_, tc)| !tc.name.trim().is_empty())
                .collect();

            if !valid_calls.is_empty() && tools_supported && round < MAX_AGENT_TOOL_ROUNDS {
                let mut assistant_tool_calls = Vec::with_capacity(valid_calls.len());
                let mut tool_messages = Vec::with_capacity(valid_calls.len());

                for (idx, mut tc) in valid_calls {
                    if tc.id.is_empty() {
                        tc.id = format!("call_{round}_{idx}");
                    }
                    let tool_name = tc.name.trim().to_string();
                    let tool_args = if tc.arguments.trim().is_empty() {
                        "{}".to_string()
                    } else {
                        tc.arguments.clone()
                    };

                    // 实时推送当前 Agent 正在执行的检索步骤给前端展示
                    let label = ai_service::format_tool_status_label(&tool_name, &tool_args);
                    let _ = tx
                        .send(
                            Event::default().event("status").data(
                                json!({
                                    "phase": "tool_call",
                                    "tool": tool_name,
                                    "label": label,
                                })
                                .to_string(),
                            ),
                        )
                        .await;

                    let outcome = ai_service::execute_agent_tool(
                        &state_bg,
                        uid_opt.as_deref(),
                        &tool_name,
                        &tool_args,
                    )
                    .await;
                    if outcome.from_lyric_search {
                        used_lyric_search = true;
                    }
                    tool_discovered_tracks.extend(outcome.discovered_tracks);

                    assistant_tool_calls.push(json!({
                        "id": tc.id,
                        "type": "function",
                        "function": {
                            "name": tool_name,
                            "arguments": tool_args,
                        }
                    }));
                    tool_messages.push(json!({
                        "role": "tool",
                        "tool_call_id": tc.id,
                        "content": outcome.observation_json,
                    }));
                }

                // 按 OpenAI Function Calling 规范追加本轮 assistant tool_calls + 各 tool 观察结果
                messages.push(json!({
                    "role": "assistant",
                    "content": if round_clean_text.trim().is_empty() { Value::Null } else { json!(round_clean_text) },
                    "tool_calls": assistant_tool_calls,
                }));
                messages.extend(tool_messages);

                let _ = tx
                    .send(
                        Event::default().event("status").data(
                            json!({
                                "phase": "thinking",
                                "label": "曲库查证完成，正在组织回复…",
                            })
                            .to_string(),
                        ),
                    )
                    .await;

                // 最后一轮收敛时不再提供 tools，确保模型给出最终总结回复
                let next_tools = if round + 1 < MAX_AGENT_TOOL_ROUNDS {
                    Some(&agent_tools)
                } else {
                    None
                };

                match send_upstream_chat_stream(&llm_client, &endpoint, &llm, &messages, next_tools)
                    .await
                {
                    Ok(resp) if resp.status().is_success() => {
                        current_resp = resp;
                        continue;
                    }
                    Ok(resp) => {
                        let st = resp.status().as_u16();
                        let err_txt = resp.text().await.unwrap_or_default();
                        let _ = tx
                            .send(Event::default().event("error").data(
                                json!({
                                    "message": ai_service::format_upstream_llm_error(st, &err_txt)
                                })
                                .to_string(),
                            ))
                            .await;
                        break;
                    }
                    Err(err) => {
                        let _ = tx
                            .send(
                                Event::default()
                                    .event("error")
                                    .data(json!({ "message": err.to_string() }).to_string()),
                            )
                            .await;
                        break;
                    }
                }
            }

            // 本轮为最终文本输出，收集关键词并跳出 Agent 循环
            final_keywords = round_keywords;
            break;
        }

        // 双重兜底：模型列出推荐歌单但未附 [[SEARCH:...]] 时自动从正文补提
        if final_keywords.is_empty() {
            final_keywords = ai_service::extract_fallback_keywords(&full_clean_text);
        }

        // 融合工具已查到的真实曲目 + 关键词并发补全，生成正版高清歌曲卡片
        let need_track_resolve = !final_keywords.is_empty() || !tool_discovered_tracks.is_empty();
        let tracks = if need_track_resolve {
            let _ = tx
                .send(
                    Event::default().event("status").data(
                        json!({
                            "phase": "fetching_tracks",
                            "label": "正在为你匹配可播放的高清曲目…",
                        })
                        .to_string(),
                    ),
                )
                .await;
            ai_service::resolve_final_tracks(
                &state_bg,
                &final_keywords,
                &tool_discovered_tracks,
                used_lyric_search,
                &full_clean_text,
            )
            .await
        } else {
            Vec::new()
        };

        // 若最终通过工具实查定位了原曲但关键词为空，用已定位的「歌手 歌名」补足延伸搜索胶囊
        if final_keywords.is_empty() && !tracks.is_empty() {
            final_keywords = tracks
                .iter()
                .take(4)
                .map(|t| format!("{} {}", t.artists, t.title))
                .collect();
        }

        if !final_keywords.is_empty() || !tracks.is_empty() {
            let tracks_json = json!({
                "keywords": final_keywords,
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
                    &final_keywords,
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
