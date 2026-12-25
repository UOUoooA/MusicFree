// =============================================================================
// Phase 3 后端自动化集成测试：AI SSE 流式输出 + 多轮对话记忆持久化 + 越权隔离
// =============================================================================

use std::time::Instant;

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use musicfree_core::MusicEngine;
use musicfree_server::{
    build_app, cache::CacheService, config::AppConfig, db::Database, state::AppState,
};
use serde_json::{json, Value};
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

async fn setup_test_app() -> axum::Router {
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
    app: &axum::Router,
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
async fn test_ai_sse_stream_memory_and_owner_isolation() {
    let app = setup_test_app().await;

    // 1. 注册两个测试账号：Alice 与 Bob
    let (_, reg_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "username": "alice_ai",
            "email": "alice_ai@musicfree.dev",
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
            "username": "bob_ai",
            "email": "bob_ai@musicfree.dev",
            "password": "password123"
        })),
    )
    .await;
    let token_b = must_some(
        reg_b["data"]["tokens"]["access_token"].as_str(),
        "应返回 Bob Token",
    )
    .to_string();

    // 2. 先给 Alice 写入一条听歌历史，验证真实听歌画像能自动注入 AI 推荐
    let (hs, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/history",
        Some(&token_a),
        Some(json!({
            "track_id": "netease:demo_taste_1",
            "source": "netease",
            "source_id": "demo_taste_1",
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

    // 3. Alice 发起 SSE 流式选歌请求
    let sse_req = must_ok(
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/ai/chat/stream")
            .header(header::AUTHORIZATION, format!("Bearer {token_a}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "prompt": "按我最近的口味挑几首歌" }).to_string(),
            )),
        "构造 SSE 请求失败",
    );

    let sse_resp = must_ok(app.clone().oneshot(sse_req).await, "SSE 调用失败");
    assert_eq!(sse_resp.status(), StatusCode::OK);
    let content_type = sse_resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        content_type.contains("text/event-stream"),
        "响应应为标准 SSE 流: {content_type}"
    );

    let body_bytes = must_ok(sse_resp.into_body().collect().await, "读取 SSE 流失败").to_bytes();
    let sse_text = String::from_utf8_lossy(&body_bytes);

    assert!(sse_text.contains("event: meta"), "缺少 meta 事件");
    assert!(sse_text.contains("event: delta"), "缺少 delta 事件");
    assert!(sse_text.contains("event: tracks"), "缺少 tracks 事件");
    assert!(sse_text.contains("event: done"), "缺少 done 事件");
    assert!(
        sse_text.contains("\"personalized\":true"),
        "应检测到登录用户的真实听歌画像"
    );

    // 4. 验证会话与多轮消息已持久化落库，且自然融入用户常听歌手
    let (cs, convs) = send_json(
        &app,
        Method::GET,
        "/api/v1/ai/conversations",
        Some(&token_a),
        None,
    )
    .await;
    assert_eq!(cs, StatusCode::OK);
    let conv_list = must_some(convs["data"].as_array(), "应返回会话列表");
    assert_eq!(conv_list.len(), 1);
    let conv_id = must_some(conv_list[0]["id"].as_str(), "应包含会话 ID");

    let (ms, msgs) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/ai/conversations/{conv_id}/messages"),
        Some(&token_a),
        None,
    )
    .await;
    assert_eq!(ms, StatusCode::OK);
    let msg_arr = must_some(msgs["data"].as_array(), "应返回消息数组");
    assert_eq!(msg_arr.len(), 2, "应持久化 1 条用户提问 + 1 条 AI 回复");
    assert_eq!(msg_arr[0]["role"], "user");
    assert_eq!(msg_arr[1]["role"], "assistant");
    assert!(
        msg_arr[1]["content"]
            .as_str()
            .unwrap_or("")
            .contains("方大同"),
        "AI 回复中应自然融合用户的真实常听歌手"
    );

    // 5. 越权防护测试：Bob 尝试读取或删除 Alice 的会话必须被 40301 拦截
    let (forbid_get, get_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/ai/conversations/{conv_id}/messages"),
        Some(&token_b),
        None,
    )
    .await;
    assert_eq!(forbid_get, StatusCode::FORBIDDEN);
    assert_eq!(get_body["code"], 40301);

    let (forbid_del, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/ai/conversations/{conv_id}"),
        Some(&token_b),
        None,
    )
    .await;
    assert_eq!(forbid_del, StatusCode::FORBIDDEN);

    // 6. Alice 自己删除会话成功，再次查询为空
    let (del_ok, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/ai/conversations/{conv_id}"),
        Some(&token_a),
        None,
    )
    .await;
    assert_eq!(del_ok, StatusCode::OK);

    let (_, after_del) = send_json(
        &app,
        Method::GET,
        "/api/v1/ai/conversations",
        Some(&token_a),
        None,
    )
    .await;
    assert_eq!(after_del["data"].as_array().map(Vec::len), Some(0));
}
