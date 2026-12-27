// =============================================================================
// Phase 3 后端自动化集成测试：BYOK 真实 OpenAI 流式透传 + 41201 未配置拦截 + 记忆持久化 + 越权隔离
// 亮点：在测试内部拉起一个真实监听随机端口的 OpenAI 兼容 SSE 上游测试服务，
//       真正验证 reqwest stream:true 逐 Token 解析、[[SEARCH:...]] 隐式剔除与听歌画像注入！
// =============================================================================

use std::convert::Infallible;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    response::sse::{Event, Sse},
    routing::post,
    Json, Router,
};
use futures::stream;
use http_body_util::BodyExt;
use musicfree_core::MusicEngine;
use musicfree_server::{
    build_app, cache::CacheService, config::AppConfig, db::Database, state::AppState,
};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;

fn must_ok<T, E: std::fmt::Display>(res: Result<T, E>, ctx: &str) -> T {
    match res {
        Ok(v) => v,
        Err(e) => panic!("{ctx}: {e}"),
    }
}

fn must_some<T>(opt: Option<T>, ctx: &str) -> T {
    match opt {
        Some(v) => v,
        None => panic!("{ctx}"),
    }
}

/// 在随机本地端口启动一个严格符合 OpenAI Chat Completions SSE 协议的测试上游，
/// 同时记录收到的完整请求体，以便断言 System Prompt 确实注入了用户听歌画像！
async fn spawn_fake_openai_server() -> (String, Arc<Mutex<Vec<Value>>>) {
    let captured = Arc::new(Mutex::new(Vec::<Value>::new()));
    let captured_clone = captured.clone();

    let fake_router = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(payload): Json<Value>| {
            let store = captured_clone.clone();
            async move {
                if let Ok(mut guard) = store.lock() {
                    guard.push(payload.clone());
                }
                let is_stream = payload
                    .get("stream")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if !is_stream {
                    return axum::response::IntoResponse::into_response(Json(json!({
                        "choices": [{ "message": { "content": "OK" } }]
                    })));
                }

                // 故意把 `[[SEARCH:` 拆成跨 chunk 分片，实测 SearchTagFilter 防截断稳定性！
                let chunks = vec![
                    "想听说唱？先从这几首制作",
                    "和韵脚都很顶的经典开始听起：\n1. Kendrick Lamar\n2. 派克特\n[[SEA",
                    "RCH: Kendrick Lamar | 派克特 | 法老]]",
                ];
                let events: Vec<Result<Event, Infallible>> = chunks
                    .into_iter()
                    .map(|c| {
                        Ok(Event::default().data(
                            json!({ "choices": [{ "delta": { "content": c } }] }).to_string(),
                        ))
                    })
                    .chain(std::iter::once(Ok(Event::default().data("[DONE]"))))
                    .collect();

                axum::response::IntoResponse::into_response(Sse::new(stream::iter(events)))
            }
        }),
    );

    let listener = must_ok(TcpListener::bind("127.0.0.1:0").await, "绑定随机端口失败");
    let addr = must_ok(listener.local_addr(), "读取本地地址失败");
    tokio::spawn(async move {
        let _ = axum::serve(listener, fake_router).await;
    });

    (format!("http://{addr}/v1"), captured)
}

async fn setup_test_app() -> Router {
    let config = AppConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        database_url: "sqlite::memory:".to_string(),
        redis_url: None,
        jwt_secret: "phase3-test-secret-key-32bytes-minimum".to_string(),
        jwt_access_ttl_secs: 1800,
        jwt_refresh_ttl_days: 7,
        search_cache_ttl_secs: 60,
        rate_limit_search_per_min: 30,
        rate_limit_auth_per_min: 30,
        rate_limit_ai_per_day: 50,
        llm_base_url: None,
        llm_api_key: None,
        llm_model: None,
        releases_dir: "data/releases-test".to_string(),
    };

    let db = must_ok(
        Database::connect("sqlite::memory:").await,
        "初始化内存 SQLite 失败",
    );
    let cache = CacheService::connect(None, 60).await;
    build_app(AppState {
        config,
        engine: MusicEngine::new(),
        db,
        cache,
        started_at: Instant::now(),
    })
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    let req = if let Some(b) = body {
        must_ok(
            builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string())),
            "构造请求失败",
        )
    } else {
        must_ok(builder.body(Body::empty()), "构造空请求失败")
    };

    let resp = must_ok(app.clone().oneshot(req).await, "路由调用失败");
    let status = resp.status();
    let bytes = must_ok(resp.into_body().collect().await, "读取响应体失败").to_bytes();
    let json = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    (status, json)
}

#[tokio::test]
async fn test_ai_byok_real_streaming_unconfigured_guard_and_isolation() {
    let app = setup_test_app().await;
    let (fake_base_url, captured_requests) = spawn_fake_openai_server().await;

    // 1. 注册 Alice 与 Bob
    let (_, reg_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "username": "alice_byok",
            "email": "alice_byok@musicfree.dev",
            "password": "password123",
            "nickname": "Alice"
        })),
    )
    .await;
    let token_a = must_some(
        reg_a["data"]["tokens"]["access_token"].as_str(),
        "应返回 Alice Token",
    )
    .to_string();

    let (_, reg_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "username": "bob_byok",
            "email": "bob_byok@musicfree.dev",
            "password": "password123"
        })),
    )
    .await;
    let token_b = must_some(
        reg_b["data"]["tokens"]["access_token"].as_str(),
        "应返回 Bob Token",
    )
    .to_string();

    // 2. 未配置任何 API 时直接发流式对话，必须精准返回 412 / 41201（零 Mock 敷衍）
    let (st_unconf, body_unconf) = send_json(
        &app,
        Method::POST,
        "/api/v1/ai/chat/stream",
        Some(&token_a),
        Some(json!({ "prompt": "我想听说唱" })),
    )
    .await;
    assert_eq!(st_unconf, StatusCode::PRECONDITION_FAILED);
    assert_eq!(body_unconf["code"], 41201);

    // 3. 测试连通性握手接口 `/api/v1/ai/test`
    let (st_test, body_test) = send_json(
        &app,
        Method::POST,
        "/api/v1/ai/test",
        None,
        Some(json!({
            "base_url": fake_base_url,
            "api_key": "sk-test-demo",
            "model": "deepseek-chat"
        })),
    )
    .await;
    assert_eq!(st_test, StatusCode::OK);
    assert_eq!(body_test["data"]["ok"], true);

    // 4. 给 Alice 写一条听歌记录，验证发往大模型的 System Prompt 确实携带真实画像
    let (hs, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/history",
        Some(&token_a),
        Some(json!({
            "track_id": "netease:demo_taste_byok",
            "source": "netease",
            "source_id": "demo_taste_byok",
            "title": "Love Song",
            "artists": "方大同",
            "album": "未来",
            "duration_ms": 268000,
            "quality_label": "SQ 无损",
            "ext": "flac",
            "played_ms": 180000
        })),
    )
    .await;
    assert_eq!(hs, StatusCode::OK);

    // 5. Alice 通过 BYOK 配置发起真实 SSE 流式对话
    let sse_req = must_ok(
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/ai/chat/stream")
            .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "prompt": "我想听说唱",
                    "llm_config": {
                        "base_url": fake_base_url,
                        "api_key": "sk-test-demo",
                        "model": "deepseek-chat"
                    }
                })
                .to_string(),
            )),
        "构造 BYOK SSE 请求失败",
    );

    let sse_resp = must_ok(app.clone().oneshot(sse_req).await, "SSE 调用失败");
    assert_eq!(sse_resp.status(), StatusCode::OK);

    let body_bytes = must_ok(sse_resp.into_body().collect().await, "读取 SSE 流失败").to_bytes();
    let sse_text = String::from_utf8_lossy(&body_bytes);

    assert!(sse_text.contains("event: meta"), "缺少 meta 事件");
    assert!(sse_text.contains("event: delta"), "缺少 delta 事件");
    assert!(sse_text.contains("event: tracks"), "缺少 tracks 事件");
    assert!(sse_text.contains("event: done"), "缺少 done 事件");
    assert!(
        !sse_text.contains("[[SEARCH:"),
        "尾部检索指令必须被完全过滤，不能暴露在前端正文中"
    );
    assert!(
        sse_text.contains("Kendrick Lamar") && sse_text.contains("派克特"),
        "应完整解析跨 chunk 的 [[SEARCH:...]] 关键词"
    );

    // 验证发给上游大模型的 System Prompt 中确实注入了「方大同」听歌画像
    let upstream_prompt_has_taste = captured_requests
        .lock()
        .map(|list| {
            list.iter().any(|req| {
                req["messages"][0]["content"]
                    .as_str()
                    .is_some_and(|s| s.contains("方大同"))
            })
        })
        .unwrap_or(false);
    assert!(
        upstream_prompt_has_taste,
        "上游 System Prompt 应注入真实听歌画像"
    );

    // 6. 验证对话落库与跨用户越权拦截（40301）
    let (_, convs) = send_json(
        &app,
        Method::GET,
        "/api/v1/ai/conversations",
        Some(&token_a),
        None,
    )
    .await;
    let conv_list = must_some(convs["data"].as_array(), "应返回会话列表");
    assert_eq!(conv_list.len(), 1);
    let conv_id = must_some(conv_list[0]["id"].as_str(), "应包含会话 ID");

    let (_, msgs) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/ai/conversations/{conv_id}/messages"),
        Some(&token_a),
        None,
    )
    .await;
    let msg_arr = must_some(msgs["data"].as_array(), "应返回消息数组");
    assert_eq!(msg_arr.len(), 2);
    assert!(
        !msg_arr[1]["content"]
            .as_str()
            .unwrap_or("")
            .contains("[[SEARCH:"),
        "入库的纯净文本也不应残留 [[SEARCH: 标记"
    );

    let (forbid_st, forbid_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/ai/conversations/{conv_id}/messages"),
        Some(&token_b),
        None,
    )
    .await;
    assert_eq!(forbid_st, StatusCode::FORBIDDEN);
    assert_eq!(forbid_body["code"], 40301);
}

/// 模拟支持原生 OpenAI Function Calling 的两轮流式测试上游：
///   - 第 1 轮收到 `tools` 定义，以分片 `delta.tool_calls` 发起 `get_user_library` 工具调用；
///   - 第 2 轮收到后端执行完工具回喂的 `{ role: "tool", content }`（含真实 DB 听歌记录），再流式输出最终回复。
async fn spawn_fake_tool_calling_openai_server() -> (String, Arc<Mutex<Vec<Value>>>) {
    let captured = Arc::new(Mutex::new(Vec::<Value>::new()));
    let captured_clone = captured.clone();

    let router = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(payload): Json<Value>| {
            let store = captured_clone.clone();
            async move {
                let call_idx = if let Ok(mut guard) = store.lock() {
                    guard.push(payload.clone());
                    guard.len()
                } else {
                    1
                };

                if call_idx == 1 {
                    // 故意把 tool_calls 拆成两个 SSE chunk 验证增量拼接器稳定性
                    let events: Vec<Result<Event, Infallible>> = vec![
                        Ok(Event::default().data(
                            json!({
                                "choices": [{
                                    "delta": {
                                        "tool_calls": [{
                                            "index": 0,
                                            "id": "call_lib_01",
                                            "type": "function",
                                            "function": { "name": "get_user_library", "arguments": "{" }
                                        }]
                                    }
                                }]
                            })
                            .to_string(),
                        )),
                        Ok(Event::default().data(
                            json!({
                                "choices": [{
                                    "delta": {
                                        "tool_calls": [{
                                            "index": 0,
                                            "function": { "arguments": "}" }
                                        }]
                                    }
                                }],
                                "finish_reason": "tool_calls"
                            })
                            .to_string(),
                        )),
                        Ok(Event::default().data("[DONE]")),
                    ];
                    return axum::response::IntoResponse::into_response(Sse::new(stream::iter(
                        events,
                    )));
                }

                // 第 2 轮：核实后端确实把真实数据库听歌记录通过 role=tool 回喂给了模型
                let has_tool_result = payload["messages"]
                    .as_array()
                    .is_some_and(|arr| {
                        arr.iter().any(|m| {
                            m["role"] == "tool"
                                && m["tool_call_id"] == "call_lib_01"
                                && m["content"]
                                    .as_str()
                                    .is_some_and(|c| c.contains("天才少年") && c.contains("迪诺哥"))
                        })
                    });
                let reply = if has_tool_result {
                    "翻了你的云端音乐库，你最近常听迪诺哥的《天才少年》，品味很顶！"
                } else {
                    "未收到工具结果"
                };
                let events: Vec<Result<Event, Infallible>> = vec![
                    Ok(Event::default().data(
                        json!({ "choices": [{ "delta": { "content": reply } }] }).to_string(),
                    )),
                    Ok(Event::default().data("[DONE]")),
                ];
                axum::response::IntoResponse::into_response(Sse::new(stream::iter(events)))
            }
        }),
    );

    let listener = must_ok(TcpListener::bind("127.0.0.1:0").await, "绑定随机端口失败");
    let addr = must_ok(listener.local_addr(), "读取本地地址失败");
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    (format!("http://{addr}/v1"), captured)
}

#[tokio::test]
async fn test_ai_agent_tool_calling_roundtrip() {
    let app = setup_test_app().await;
    let (fake_base_url, captured) = spawn_fake_tool_calling_openai_server().await;

    let (_, reg) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "username": "agent_tester",
            "email": "agent_tester@musicfree.dev",
            "password": "password123"
        })),
    )
    .await;
    let token = must_some(
        reg["data"]["tokens"]["access_token"].as_str(),
        "应返回 Token",
    )
    .to_string();

    // 写入一条真实播放记录，检验 Agent 能否通过 get_user_library 工具查到它
    let (hs, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/history",
        Some(&token),
        Some(json!({
            "track_id": "netease:demo_agent_dino",
            "source": "netease",
            "source_id": "demo_agent_dino",
            "title": "天才少年",
            "artists": "迪诺哥",
            "album": "我是凡凡呀",
            "duration_ms": 119000,
            "quality_label": "SQ 无损",
            "ext": "flac",
            "played_ms": 100000
        })),
    )
    .await;
    assert_eq!(hs, StatusCode::OK);

    let sse_req = must_ok(
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/ai/chat/stream")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "prompt": "翻翻我最近的音乐库",
                    "llm_config": {
                        "base_url": fake_base_url,
                        "api_key": "sk-agent-test",
                        "model": "gpt-4o-mini"
                    }
                })
                .to_string(),
            )),
        "构造 Agent SSE 请求失败",
    );

    let resp = must_ok(app.clone().oneshot(sse_req).await, "Agent SSE 调用失败");
    assert_eq!(resp.status(), StatusCode::OK);
    let sse_bytes = must_ok(resp.into_body().collect().await, "读取 SSE 失败").to_bytes();
    let sse_text = String::from_utf8_lossy(&sse_bytes);

    assert!(
        sse_text.contains("\"phase\":\"tool_call\"") && sse_text.contains("get_user_library"),
        "应向前端实时推送工具调用状态事件"
    );

    // 拼接所有 SSE delta 事件还原前端收到的完整流式文本（兼容 SearchTagFilter 末尾 9 字符缓冲分片）
    let mut assembled_reply = String::new();
    for line in sse_text.lines() {
        if let Some(raw_json) = line.strip_prefix("data:") {
            if let Ok(v) = serde_json::from_str::<Value>(raw_json.trim()) {
                if let Some(chunk) = v.get("text").and_then(Value::as_str) {
                    assembled_reply.push_str(chunk);
                }
            }
        }
    }
    assert!(
        assembled_reply.contains("迪诺哥的《天才少年》"),
        "Agent 应基于工具查出的真实数据库内容作答，实际收到：{assembled_reply}"
    );

    // 验证第 1 轮请求携带了全部 4 个工具定义
    let declared_tools_ok = captured
        .lock()
        .map(|reqs| {
            reqs.len() == 2
                && reqs[0]["tools"]
                    .as_array()
                    .is_some_and(|arr| arr.len() == 4)
        })
        .unwrap_or(false);
    assert!(
        declared_tools_ok,
        "应完成 2 轮工具交互且首轮声明 4 个音乐工具"
    );
}
