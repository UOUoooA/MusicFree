// =============================================================================
// Phase 2 端到端集成测试：播放历史沉淀、听歌洞察统计与 Redis/内存限流拦截
// 覆盖核心验证项：
//   1. 上报播放历史（自动懒写入 tracks 表并去重）与分页查询排序正确；
//   2. `/api/v1/history/stats` 聚合统计总次数、去重曲目数、总时长、Top 曲目与 Top 歌手；
//   3. 登录防撞库限流：超过每分钟配额立即返回 HTTP 429 + 业务码 42901 + Retry-After 头；
//   4. AI 每日配额限流：超限精准返回 42901，且不同用户的配额相互隔离。
// =============================================================================

use std::time::Instant;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use musicfree_core::MusicEngine;
use musicfree_server::{
    build_app, cache::CacheService, config::AppConfig, db::Database, state::AppState,
};
use serde_json::{json, Value};
use tower::ServiceExt;

async fn make_app_with_limits(auth_per_min: u64, ai_per_day: u64) -> axum::Router {
    let config = AppConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        database_url: "sqlite::memory:".to_string(),
        redis_url: None,
        jwt_secret: "phase2-test-secret-key-32bytes-minimum".to_string(),
        jwt_access_ttl_secs: 1800,
        jwt_refresh_ttl_days: 7,
        search_cache_ttl_secs: 60,
        rate_limit_search_per_min: 30,
        rate_limit_auth_per_min: auth_per_min,
        rate_limit_ai_per_day: ai_per_day,
        llm_base_url: None,
        llm_api_key: None,
        llm_model: None,
        releases_dir: "data/releases-test".to_string(),
    };

    let db = match Database::connect("sqlite::memory:").await {
        Ok(d) => d,
        Err(e) => panic!("初始化内存数据库失败: {e}"),
    };
    let cache = CacheService::connect(None, 60).await;
    build_app(AppState {
        config,
        engine: MusicEngine::new(),
        db,
        cache,
        started_at: Instant::now(),
    })
}

async fn send(
    app: &axum::Router,
    method: Method,
    uri: &str,
    bearer: Option<&str>,
    ip: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Option<String>, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(tok) = bearer {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
    }
    if let Some(xff) = ip {
        builder = builder.header("x-forwarded-for", xff);
    }
    let payload = body.map(|v| v.to_string()).unwrap_or_default();
    let req = match builder.body(Body::from(payload)) {
        Ok(r) => r,
        Err(e) => panic!("构造请求失败: {e}"),
    };
    let resp = match app.clone().oneshot(req).await {
        Ok(r) => r,
        Err(e) => panic!("执行 oneshot 失败: {e}"),
    };
    let status = resp.status();
    let retry_after = resp
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .map(ToString::to_string);
    let bytes = match resp.into_body().collect().await {
        Ok(c) => c.to_bytes(),
        Err(e) => panic!("读取响应失败: {e}"),
    };
    let parsed: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));
    (status, retry_after, parsed)
}

#[tokio::test]
async fn test_play_history_and_listening_stats() {
    let app = make_app_with_limits(50, 50).await;

    // 1. 注册测试用户
    let (st, _, reg) = send(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some("10.0.0.1"),
        Some(json!({
            "username": "listener1",
            "email": "listener1@musicfree.dev",
            "password": "Password123"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let token = reg["data"]["tokens"]["access_token"]
        .as_str()
        .unwrap_or("")
        .to_string();

    // 2. 连续上报 3 次播放：孙燕姿《我不难过》听 2 次（共 360000ms），陶喆《流沙》听 1 次（120000ms）
    let track_sun = json!({
        "track_id": "netease:287398",
        "source": "netease",
        "source_id": "287398",
        "title": "我不难过",
        "artists": "孙燕姿",
        "album": "未完成",
        "duration_ms": 320000,
        "quality_label": "Hi-Res",
        "ext": "flac",
        "played_ms": 180000
    });
    let track_tao = json!({
        "track_id": "qq:001tao",
        "source": "qq",
        "source_id": "001tao",
        "title": "流沙",
        "artists": "陶喆",
        "album": "David Tao",
        "duration_ms": 240000,
        "quality_label": "SQ 无损",
        "ext": "flac",
        "played_ms": 120000
    });

    for payload in [track_sun.clone(), track_tao, track_sun] {
        let (st, _, res) = send(
            &app,
            Method::POST,
            "/api/v1/history",
            Some(&token),
            None,
            Some(payload),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(res["code"], 0);
    }

    // 3. 分页查询最近 2 条历史：最新一条应是《我不难过》，第二条应是《流沙》
    let (st, _, list) = send(
        &app,
        Method::GET,
        "/api/v1/history?limit=2&offset=0",
        Some(&token),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let arr = list["data"].as_array();
    assert_eq!(arr.map_or(0, Vec::len), 2);
    assert_eq!(list["data"][0]["title"], "我不难过");
    assert_eq!(list["data"][1]["title"], "流沙");

    // 4. 查询近 30 天听歌洞察统计
    let (st, _, stats) = send(
        &app,
        Method::GET,
        "/api/v1/history/stats?days=30",
        Some(&token),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(stats["data"]["total_plays"], 3);
    assert_eq!(stats["data"]["unique_tracks"], 2);
    assert_eq!(stats["data"]["total_played_ms"], 480000);
    assert_eq!(stats["data"]["top_tracks"][0]["title"], "我不难过");
    assert_eq!(stats["data"]["top_tracks"][0]["play_count"], 2);
    assert_eq!(stats["data"]["top_artists"][0]["artist"], "孙燕姿");
    assert_eq!(stats["data"]["top_artists"][0]["play_count"], 2);
}

#[tokio::test]
async fn test_auth_and_ai_rate_limiting() {
    // 严格配置：每分钟最多 3 次认证尝试、每天最多 2 次 AI 推荐
    let app = make_app_with_limits(3, 2).await;

    // 1. 同一 IP 连续 3 次错误登录 -> 全部正常走到业务层返回 40102
    for _ in 0..3 {
        let (st, _, body) = send(
            &app,
            Method::POST,
            "/api/v1/auth/login",
            None,
            Some("203.0.113.10"),
            Some(json!({ "account": "nobody", "password": "wrong" })),
        )
        .await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
        assert_eq!(body["code"], 40102);
    }

    // 2. 第 4 次立即触发防撞库限流 -> HTTP 429 + 业务码 42901 + Retry-After 响应头
    let (st, retry_after, body) = send(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some("203.0.113.10"),
        Some(json!({ "account": "nobody", "password": "wrong" })),
    )
    .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["code"], 42901);
    assert!(retry_after.is_some());

    // 3. AI 每日配额测试：前 2 次放行至业务校验（未配 API 返回 41201），第 3 次被 42901 限流拦截，换 IP 依然放行
    for _ in 0..2 {
        let (st, _, body) = send(
            &app,
            Method::POST,
            "/api/v1/ai/recommend",
            None,
            Some("198.51.100.5"),
            Some(json!({ "prompt": "深夜写代码" })),
        )
        .await;
        assert_eq!(st, StatusCode::PRECONDITION_FAILED);
        assert_eq!(body["code"], 41201);
    }

    let (st, retry_after, body) = send(
        &app,
        Method::POST,
        "/api/v1/ai/recommend",
        None,
        Some("198.51.100.5"),
        Some(json!({ "prompt": "深夜写代码" })),
    )
    .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["code"], 42901);
    assert!(retry_after.is_some());

    // 另一独立 IP 不受影响（不被 429 拦截）
    let (st, _, body) = send(
        &app,
        Method::POST,
        "/api/v1/ai/recommend",
        None,
        Some("198.51.100.6"),
        Some(json!({ "prompt": "雨天放松" })),
    )
    .await;
    assert_eq!(st, StatusCode::PRECONDITION_FAILED);
    assert_eq!(body["code"], 41201);
}
