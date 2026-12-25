// =============================================================================
// JWT 鉴权提取器（AuthUser / OptionalAuthUser）
// 使用方式：
//   - 强登录接口：在 Handler 参数中直接写 `user: AuthUser`，未登录/过期自动拦截返回 40101；
//   - 兼容游客接口：写 `user: OptionalAuthUser`，已登录拿到用户信息，未登录则为 None。
// =============================================================================

use axum::{
    extract::FromRequestParts,
    http::{header, request::Parts},
};
use jsonwebtoken::{decode, DecodingKey, Validation};
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::state::AppState;

/// 写入 JWT Payload 的标准声明（Claims）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessTokenClaims {
    /// Subject：用户唯一 ID（UUID）
    pub sub: String,
    /// JWT 唯一编号（用于主动登出时写入 Redis 黑名单）
    pub jti: String,
    /// 用户角色（user / admin）
    pub role: String,
    /// 签发时间戳（Unix 秒）
    pub iat: usize,
    /// 过期时间戳（Unix 秒）
    pub exp: usize,
}

/// 强鉴权提取器：注入到需要登录的 Handler 中
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user_id: String,
    pub jti: String,
    pub role: String,
    pub exp: usize,
}

/// 可选鉴权提取器：支持“登录用户走云端隔离，游客走默认降级”的平滑接口
#[derive(Debug, Clone)]
pub struct OptionalAuthUser(pub Option<AuthUser>);

/// 从请求头 `Authorization: Bearer <token>` 提取并验证 JWT，同时检查 Redis 黑名单
async fn extract_auth_user(parts: &Parts, state: &AppState) -> Result<AuthUser, AppError> {
    let auth_header = parts
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| AppError::Unauthorized("缺少身份令牌，请先登录".to_string()))?;

    let token = auth_header
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::Unauthorized("令牌格式错误，需使用 Bearer Token".to_string()))?;

    let token_data = decode::<AccessTokenClaims>(
        token,
        &DecodingKey::from_secret(state.config.jwt_secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|_| AppError::Unauthorized("登录状态已过期或令牌无效".to_string()))?;

    let claims = token_data.claims;

    // 检查该 Token 是否已在主动登出时加入黑名单（优先查 Redis，降级查 Moka）
    let blacklist_key = format!("mf:auth:blacklist:{}", claims.jti);
    if state.cache.get(&blacklist_key).await.is_some() {
        return Err(AppError::Unauthorized(
            "当前会话已退出，请重新登录".to_string(),
        ));
    }

    Ok(AuthUser {
        user_id: claims.sub,
        jti: claims.jti,
        role: claims.role,
        exp: claims.exp,
    })
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        extract_auth_user(parts, state).await
    }
}

impl FromRequestParts<AppState> for OptionalAuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if parts.headers.get(header::AUTHORIZATION).is_none() {
            return Ok(Self(None));
        }
        // 如果携带了 Authorization 头，则严格校验，避免前端带着过期 Token 静默降级成游客
        let user = extract_auth_user(parts, state).await?;
        Ok(Self(Some(user)))
    }
}
