// =============================================================================
// Phase 1 端到端集成测试（基于 SQLite 内存库 + Axum oneshot，零端口污染）
// 覆盖核心验证项：
//   1. Argon2id 密码加盐哈希与校验；
//   2. 注册 + 重复注册 40901 拦截 + 自动创建默认「我喜欢」歌单；
//   3. 未登录访问 /auth/me 被 40101 拦截，携带 JWT 正常通过且响应头含 X-Request-Id；
//   4. 自建歌单 + 按需懒写入 tracks 快照表 + 水平越权（40301）防御；
//   5. Refresh Token 轮换防重放（旧 Token 二次使用报 40102）；
//   6. 安全登出后原短期 JWT 命中黑名单立即报 40101。
// =============================================================================

use std::time::Instant;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use musicfree_core::MusicEngine;
use musicfree_server::{
    build_app,
    cache::CacheService,
    config::AppConfig,
    db::Database,
    services::auth_service::{hash_password, verify_password},
    state::AppState,
};
use serde_json::{json, Value};
use tower::ServiceExt;

/// 构造隔离的测试用应用实例（内存 SQLite + Moka 内存缓存）
async fn make_test_app() -> axum::Router {
    let config = AppConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        database_url: "sqlite::memory:".to_string(),
        redis_url: None,
        jwt_secret: "unit-test-super-secret-jwt-key-32bytes".to_string(),
        jwt_access_ttl_secs: 1800,
        jwt_refresh_ttl_days: 7,
        search_cache_ttl_secs: 60,
        rate_limit_search_per_min: 100,
        rate_limit_auth_per_min: 100,
        rate_limit_ai_per_day: 100,
        llm_base_url: None,
        llm_api_key: None,
        llm_model: None,
        releases_dir: "data/releases-test".to_string(),
    };

    let db = match Database::connect("sqlite::memory:").await {
        Ok(d) => d,
        Err(e) => panic!("无法初始化内存测试数据库: {e}"),
    };
    let cache = CacheService::connect(None, 60).await;
    let engine = MusicEngine::new();

    build_app(AppState {
        config,
        engine,
        db,
        cache,
        started_at: Instant::now(),
    })
}

/// 辅助函数：发送 JSON 请求并返回 (HTTP 状态码, 是否带 X-Request-Id, 解析后的 JSON)
async fn send_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, bool, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(tok) = bearer {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
    }
    let payload = body.map(|v| v.to_string()).unwrap_or_default();
    let req = match builder.body(Body::from(payload)) {
        Ok(r) => r,
        Err(e) => panic!("构造测试请求失败: {e}"),
    };

    let resp = match app.clone().oneshot(req).await {
        Ok(r) => r,
        Err(e) => panic!("执行 oneshot 请求失败: {e}"),
    };
    let status = resp.status();
    let has_req_id = resp.headers().contains_key("x-request-id");
    let bytes = match resp.into_body().collect().await {
        Ok(c) => c.to_bytes(),
        Err(e) => panic!("读取测试响应体失败: {e}"),
    };
    let parsed: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));
    (status, has_req_id, parsed)
}

#[test]
fn test_argon2_password_hash_and_verify() {
    let h1 = match hash_password("StrongPass123!") {
        Ok(h) => h,
        Err(e) => panic!("密码哈希失败: {e}"),
    };
    let h2 = match hash_password("StrongPass123!") {
        Ok(h) => h,
        Err(e) => panic!("密码哈希失败: {e}"),
    };
    // 每次哈希必须使用不同随机盐
    assert_ne!(h1, h2);
    assert!(verify_password("StrongPass123!", &h1));
    assert!(!verify_password("WrongPass!", &h1));
}

#[tokio::test]
async fn test_full_auth_playlist_isolation_and_token_rotation() {
    let app = make_test_app().await;

    // 1. 未登录访问受保护接口 -> 401 / 40101
    let (st, has_rid, body) = send_json(&app, Method::GET, "/api/v1/auth/me", None, None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert!(has_rid);
    assert_eq!(body["code"], 40101);

    // 2. 注册用户 Alice -> 200，签发双 Token
    let (st, has_rid, reg) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "username": "alice_dev",
            "email": "alice@musicfree.dev",
            "password": "Password123",
            "nickname": "Alice"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(has_rid);
    assert_eq!(reg["code"], 0);
    let alice_access = reg["data"]["tokens"]["access_token"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let alice_refresh = reg["data"]["tokens"]["refresh_token"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(!alice_access.is_empty());
    assert!(alice_refresh.starts_with("mfr_"));

    // 3. 重复注册同一邮箱 -> 409 / 40901
    let (st, _, dup) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "username": "alice_other",
            "email": "alice@musicfree.dev",
            "password": "Password123"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(dup["code"], 40901);

    // 4. 携带 JWT 查询 /auth/me -> 返回 Alice 资料且不泄露 password_hash
    let (st, _, me) = send_json(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&alice_access),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(me["data"]["username"], "alice_dev");
    assert!(me["data"].get("password_hash").is_none());

    // 5. 验证注册时已自动创建默认「我喜欢」歌单，再自建一个私密歌单
    let (st, _, pls) = send_json(
        &app,
        Method::GET,
        "/api/v1/playlists",
        Some(&alice_access),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pls["data"].as_array().map_or(0, Vec::len), 1);
    assert_eq!(pls["data"][0]["is_favorite"], true);

    let (st, _, created_pl) = send_json(
        &app,
        Method::POST,
        "/api/v1/playlists",
        Some(&alice_access),
        Some(json!({ "name": "深夜 Rust 编码", "description": "冷静专注", "is_public": false })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let alice_pl_id = created_pl["data"]["id"].as_str().unwrap_or("").to_string();
    assert!(!alice_pl_id.is_empty());

    // 6. 向歌单加歌（自动按需写入 tracks 元数据表并关联）
    let (st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/playlists/{alice_pl_id}/tracks"),
        Some(&alice_access),
        Some(json!({
            "track_id": "netease:287398",
            "source": "netease",
            "source_id": "287398",
            "title": "我不难过",
            "artists": "孙燕姿",
            "album": "未完成",
            "duration_ms": 320000,
            "quality_label": "Hi-Res",
            "ext": "flac"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _, pl_tracks) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/playlists/{alice_pl_id}/tracks"),
        Some(&alice_access),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pl_tracks["data"][0]["title"], "我不难过");

    // 7. 水平越权防御：注册用户 Bob 尝试读取 Alice 的私密歌单 -> 403 / 40301
    let (_, _, bob_reg) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "username": "bob_dev",
            "email": "bob@musicfree.dev",
            "password": "Password123"
        })),
    )
    .await;
    let bob_access = bob_reg["data"]["tokens"]["access_token"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let (st, _, forb) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/playlists/{alice_pl_id}/tracks"),
        Some(&bob_access),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(forb["code"], 40301);

    // 8. Refresh Token 轮换：刷新成功拿到新双 Token，旧 Refresh Token 立即失效
    let (st, _, refreshed) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/refresh",
        None,
        Some(json!({ "refresh_token": alice_refresh })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let new_access = refreshed["data"]["access_token"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let new_refresh = refreshed["data"]["refresh_token"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert_ne!(new_refresh, alice_refresh);

    // 重放已被轮换的旧 Refresh Token -> 401 / 40102
    let (st, _, replay) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/refresh",
        None,
        Some(json!({ "refresh_token": alice_refresh })),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(replay["code"], 40102);

    // 9. 主动登出后，原 Access Token 命中黑名单立即报 401 / 40101
    let (st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/logout",
        Some(&new_access),
        Some(json!({ "refresh_token": new_refresh })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _, after_logout) = send_json(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&new_access),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(after_logout["code"], 40101);
}
