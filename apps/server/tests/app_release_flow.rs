// =============================================================================
// 自托管版本分发与自动检查更新端到端集成测试（app_release_flow）
// 验证闭环：
//   1. 未发版时 GET /api/v1/app/version 优雅返回 has_release = false；
//   2. 普通用户 POST /api/v1/app/releases 被 RBAC 实时鉴权拒绝（403 / 40301）；
//   3. 将账号提权为 admin 后上传安装包，自动计算 SHA-256 并原子写入 latest.json；
//   4. GET /api/v1/app/version 立刻可见新版本，GET /api/v1/app/download/{file} 返回原样字节流；
//   5. 非法文件名 / 路径穿越探测被严格拒绝（400）。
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
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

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

#[tokio::test]
async fn test_app_release_rbac_upload_and_download_flow() {
    let temp_dir = std::env::temp_dir().join(format!("mf-release-test-{}", Uuid::new_v4()));
    let releases_dir = temp_dir.to_string_lossy().to_string();

    let config = AppConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        database_url: "sqlite::memory:".to_string(),
        redis_url: None,
        jwt_secret: "release-test-secret-key-32bytes-minimum".to_string(),
        jwt_access_ttl_secs: 1800,
        jwt_refresh_ttl_days: 7,
        search_cache_ttl_secs: 60,
        rate_limit_search_per_min: 30,
        rate_limit_auth_per_min: 30,
        rate_limit_ai_per_day: 30,
        llm_base_url: None,
        llm_api_key: None,
        llm_model: None,
        releases_dir: releases_dir.clone(),
    };

    let db = must_ok(
        Database::connect("sqlite::memory:").await,
        "初始化内存库失败",
    );
    let cache = CacheService::connect(None, 60).await;
    let app = build_app(AppState {
        config,
        engine: MusicEngine::new(),
        db: db.clone(),
        cache,
        started_at: Instant::now(),
    });

    // 1. 初始无发布版本
    let v0_resp = must_ok(
        app.clone()
            .oneshot(must_ok(
                Request::builder()
                    .method(Method::GET)
                    .uri("/api/v1/app/version")
                    .body(Body::empty()),
                "构造请求失败",
            ))
            .await,
        "调用 version 失败",
    );
    assert_eq!(v0_resp.status(), StatusCode::OK);
    let v0_bytes = must_ok(v0_resp.into_body().collect().await, "读取响应失败").to_bytes();
    let v0_json: Value = must_ok(serde_json::from_slice(&v0_bytes), "解析 JSON 失败");
    assert_eq!(v0_json["data"]["has_release"], false);

    // 2. 注册普通用户并尝试上传发布 -> 必须返回 403 / 40301
    let reg_req = must_ok(
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/auth/register")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "username": "release_boss",
                    "email": "boss@musicfree.dev",
                    "password": "password123"
                })
                .to_string(),
            )),
        "构造注册请求失败",
    );
    let reg_resp = must_ok(app.clone().oneshot(reg_req).await, "注册失败");
    let reg_bytes = must_ok(reg_resp.into_body().collect().await, "读取注册响应失败").to_bytes();
    let reg_json: Value = must_ok(serde_json::from_slice(&reg_bytes), "解析注册 JSON 失败");
    let token = must_some(
        reg_json["data"]["tokens"]["access_token"].as_str(),
        "缺少 Token",
    )
    .to_string();

    let fake_installer = b"MZ-FAKE-MUSICFREE-NSIS-INSTALLER-PAYLOAD-V110".to_vec();
    let expected_sha256 = hex::encode(Sha256::digest(&fake_installer));

    let upload_uri = "/api/v1/app/releases?version=1.1.0&filename=MusicFree_1.1.0_x64-setup.exe&notes=test&force_update=false";
    let forbid_resp = must_ok(
        app.clone()
            .oneshot(must_ok(
                Request::builder()
                    .method(Method::POST)
                    .uri(upload_uri)
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::from(fake_installer.clone())),
                "构造上传请求失败",
            ))
            .await,
        "调用上传失败",
    );
    assert_eq!(forbid_resp.status(), StatusCode::FORBIDDEN);

    // 3. 在数据库将 release_boss 提权为 admin（即使复用旧 JWT，实时查库也立刻生效！）
    if let Database::Sqlite(pool) = &db {
        must_ok(
            sqlx::query("UPDATE users SET role = 'admin' WHERE username = 'release_boss'")
                .execute(pool)
                .await,
            "提权失败",
        );
    }

    let ok_resp = must_ok(
        app.clone()
            .oneshot(must_ok(
                Request::builder()
                    .method(Method::POST)
                    .uri(upload_uri)
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::from(fake_installer.clone())),
                "构造管理员上传失败",
            ))
            .await,
        "管理员上传失败",
    );
    assert_eq!(ok_resp.status(), StatusCode::OK);
    let ok_bytes = must_ok(ok_resp.into_body().collect().await, "读取上传响应失败").to_bytes();
    let ok_json: Value = must_ok(serde_json::from_slice(&ok_bytes), "解析上传 JSON 失败");
    assert_eq!(ok_json["data"]["version"], "1.1.0");
    assert_eq!(ok_json["data"]["sha256"], expected_sha256);

    // 4. 公开查询版本 & 流式下载验证字节完全一致
    let v1_resp = must_ok(
        app.clone()
            .oneshot(must_ok(
                Request::builder()
                    .method(Method::GET)
                    .uri("/api/v1/app/version")
                    .body(Body::empty()),
                "构造 version 请求失败",
            ))
            .await,
        "查询 version 失败",
    );
    let v1_bytes = must_ok(v1_resp.into_body().collect().await, "读取 version 失败").to_bytes();
    let v1_json: Value = must_ok(serde_json::from_slice(&v1_bytes), "解析 version 失败");
    assert_eq!(v1_json["data"]["has_release"], true);
    assert_eq!(v1_json["data"]["latest"]["version"], "1.1.0");

    // 4.5 回归校验：携带 Accept-Encoding: gzip 下载安装包时，后端必须跳过压缩并保留 Content-Length
    let dl_resp = must_ok(
        app.clone()
            .oneshot(must_ok(
                Request::builder()
                    .method(Method::GET)
                    .uri("/api/v1/app/download/MusicFree_1.1.0_x64-setup.exe")
                    .header(header::ACCEPT_ENCODING, "gzip, br")
                    .body(Body::empty()),
                "构造下载请求失败",
            ))
            .await,
        "下载失败",
    );
    assert_eq!(dl_resp.status(), StatusCode::OK);
    assert!(
        dl_resp.headers().get(header::CONTENT_ENCODING).is_none(),
        "安装包二进制流绝不可再套一层 gzip 压缩"
    );
    assert_eq!(
        dl_resp
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()),
        Some(fake_installer.len().to_string().as_str()),
        "下载响应必须保留精确 Content-Length 供客户端显示进度条"
    );
    let dl_bytes = must_ok(dl_resp.into_body().collect().await, "读取下载流失败").to_bytes();
    assert_eq!(dl_bytes.as_ref(), fake_installer.as_slice());

    // 5. 路径穿越拦截验证
    let bad_resp = must_ok(
        app.clone()
            .oneshot(must_ok(
                Request::builder()
                    .method(Method::GET)
                    .uri("/api/v1/app/download/..secret.exe")
                    .body(Body::empty()),
                "构造非法下载请求失败",
            ))
            .await,
        "非法下载测试失败",
    );
    assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);

    let _ = std::fs::remove_dir_all(&temp_dir);
}
