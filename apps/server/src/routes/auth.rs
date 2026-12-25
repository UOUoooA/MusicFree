// =============================================================================
// 认证鉴权路由模块（/api/v1/auth）
// 职责：极薄 HTTP 协议转换层，所有密码哈希、双 Token 轮换与黑名单均由 auth_service 处理。
//   - POST /api/v1/auth/register 注册新用户并自动建默认「我喜欢」歌单
//   - POST /api/v1/auth/login    邮箱或用户名 + 密码登录
//   - POST /api/v1/auth/refresh  Refresh Token 轮换续期
//   - POST /api/v1/auth/logout   安全登出（吊销会话 + 短期 JWT 进黑名单）
//   - GET  /api/v1/auth/me       获取当前登录用户资料（演示 AuthUser 声明式鉴权）
// =============================================================================

use std::time::Instant;

use axum::{
    extract::{Extension, State},
    http::HeaderMap,
    routing::{get, post},
    Json, Router,
};
use musicfree_types::{ApiResponse, AuthResponse, AuthTokens, UserProfile};
use serde::Deserialize;

use crate::error::AppResult;
use crate::middleware::auth::AuthUser;
use crate::middleware::rate_limit::{check_rate_limit, resolve_subject};
use crate::middleware::request_id::RequestId;
use crate::services::auth_service::{self, LoginInput, RegisterInput};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/register", post(register))
        .route("/login", post(login))
        .route("/refresh", post(refresh))
        .route("/logout", post(logout))
        .route("/me", get(me))
}

#[derive(Debug, Deserialize)]
struct RegisterReq {
    username: String,
    email: String,
    password: String,
    nickname: Option<String>,
    device_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LoginReq {
    /// 支持输入邮箱或用户名
    account: String,
    password: String,
    device_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RefreshReq {
    refresh_token: String,
    device_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LogoutReq {
    refresh_token: Option<String>,
    #[serde(default)]
    all_devices: bool,
}

/// 从请求头提取客户端设备描述与代理透传 IP（用于会话审计）
fn extract_client_meta(headers: &HeaderMap, device_override: Option<String>) -> (String, String) {
    let device = device_override
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            headers
                .get("user-agent")
                .and_then(|v| v.to_str().ok())
                .map(|ua| ua.chars().take(64).collect())
        })
        .unwrap_or_else(|| "MusicFree Client".to_string());

    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .unwrap_or("")
        .to_string();

    (device, ip)
}

async fn register(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    headers: HeaderMap,
    Json(req): Json<RegisterReq>,
) -> AppResult<Json<ApiResponse<AuthResponse>>> {
    let start = Instant::now();
    // 防恶意批量注册：按来源 IP 限流
    let subject = resolve_subject(&headers, None);
    check_rate_limit(
        &state,
        "auth",
        &subject,
        state.config.rate_limit_auth_per_min,
        60,
        "注册或登录尝试过于频繁",
    )
    .await?;
    let (device_name, ip_address) = extract_client_meta(&headers, req.device_name);

    let data = auth_service::register(
        &state,
        RegisterInput {
            username: req.username,
            email: req.email,
            password: req.password,
            nickname: req.nickname,
            device_name,
            ip_address,
        },
    )
    .await?;

    Ok(Json(
        ApiResponse::ok(data, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}

async fn login(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    headers: HeaderMap,
    Json(req): Json<LoginReq>,
) -> AppResult<Json<ApiResponse<AuthResponse>>> {
    let start = Instant::now();
    // 防暴力撞库：按来源 IP 限流
    let subject = resolve_subject(&headers, None);
    check_rate_limit(
        &state,
        "auth",
        &subject,
        state.config.rate_limit_auth_per_min,
        60,
        "注册或登录尝试过于频繁",
    )
    .await?;
    let (device_name, ip_address) = extract_client_meta(&headers, req.device_name);

    let data = auth_service::login(
        &state,
        LoginInput {
            account: req.account,
            password: req.password,
            device_name,
            ip_address,
        },
    )
    .await?;

    Ok(Json(
        ApiResponse::ok(data, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}

async fn refresh(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    headers: HeaderMap,
    Json(req): Json<RefreshReq>,
) -> AppResult<Json<ApiResponse<AuthTokens>>> {
    let start = Instant::now();
    let (device_name, ip_address) = extract_client_meta(&headers, req.device_name);

    let tokens =
        auth_service::refresh_tokens(&state, &req.refresh_token, &device_name, &ip_address).await?;

    Ok(Json(
        ApiResponse::ok(tokens, start.elapsed().as_millis() as u64, false)
            .with_request_id(req_id.0),
    ))
}

async fn logout(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
    Json(req): Json<LogoutReq>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let start = Instant::now();
    auth_service::logout(&state, &user, req.refresh_token.as_deref(), req.all_devices).await?;
    Ok(Json(
        ApiResponse::ok(true, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}

async fn me(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
) -> AppResult<Json<ApiResponse<UserProfile>>> {
    let start = Instant::now();
    let profile = auth_service::get_me(&state, &user.user_id).await?;
    Ok(Json(
        ApiResponse::ok(profile, start.elapsed().as_millis() as u64, false)
            .with_request_id(req_id.0),
    ))
}
