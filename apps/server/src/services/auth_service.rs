// =============================================================================
// 认证与会话业务服务（AuthService）
// 核心安全设计：
//   1. 密码采用 Argon2id + 随机盐哈希，永不明文落库；
//   2. Access Token 使用短期 JWT（默认 30 分钟），签发后自带唯一 jti；
//   3. Refresh Token 使用高熵随机串，库中仅存 SHA-256 哈希；每次刷新执行“令牌轮换”，
//      旧 Refresh Token 立即吊销，被盗重放时可直接拦截；
//   4. 登出时同时吊销 Refresh Token 并将剩余有效期的 Access Token jti 写入缓存黑名单。
// =============================================================================

use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use chrono::{Duration, Utc};
use jsonwebtoken::{encode, EncodingKey, Header};
use musicfree_types::{AuthResponse, AuthTokens, UserProfile};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::middleware::auth::{AccessTokenClaims, AuthUser};
use crate::repositories::playlist_repo::{self, NewPlaylistRow};
use crate::repositories::user_repo::{self, NewSessionRow, NewUserRow};
use crate::state::AppState;

/// 注册业务入参
pub struct RegisterInput {
    pub username: String,
    pub email: String,
    pub password: String,
    pub nickname: Option<String>,
    pub device_name: String,
    pub ip_address: String,
}

/// 登录业务入参（account 支持邮箱或用户名）
pub struct LoginInput {
    pub account: String,
    pub password: String,
    pub device_name: String,
    pub ip_address: String,
}

/// 注册新账号：校验格式 -> 查重 -> Argon2id 哈希 -> 建用户 -> 建默认「我喜欢」歌单 -> 签发双 Token
pub async fn register(state: &AppState, input: RegisterInput) -> AppResult<AuthResponse> {
    let username = input.username.trim().to_lowercase();
    let email = input.email.trim().to_lowercase();
    let nickname = input
        .nickname
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&username)
        .to_string();

    validate_username(&username)?;
    validate_email(&email)?;
    validate_password(&input.password)?;

    if user_repo::exists_by_username_or_email(&state.db, &username, &email).await? {
        return Err(AppError::Conflict("用户名或邮箱已被注册".to_string()));
    }

    // Argon2id 属于 CPU 密集型运算，放入 Tokio blocking 线程池避免阻塞异步事件循环
    let raw_pwd = input.password;
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&raw_pwd))
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("密码哈希任务异常: {e}")))??;

    let now = Utc::now();
    let user_id = Uuid::new_v4().to_string();

    user_repo::insert_user(
        &state.db,
        NewUserRow {
            id: &user_id,
            username: &username,
            email: &email,
            password_hash: &password_hash,
            nickname: &nickname,
            now,
        },
    )
    .await?;

    // 自动为新用户初始化系统默认「我喜欢」歌单
    let fav_playlist_id = Uuid::new_v4().to_string();
    playlist_repo::create_playlist(
        &state.db,
        NewPlaylistRow {
            id: &fav_playlist_id,
            user_id: &user_id,
            name: "我喜欢的音乐",
            description: "系统默认收藏歌单",
            is_favorite: true,
            is_public: false,
            now,
        },
    )
    .await?;

    let tokens = issue_token_pair(
        state,
        &user_id,
        "user",
        &input.device_name,
        &input.ip_address,
    )
    .await?;

    let profile = UserProfile {
        id: user_id,
        username,
        email,
        nickname,
        avatar_url: None,
        role: "user".to_string(),
        created_at: now,
    };

    tracing::info!(user_id = %profile.id, username = %profile.username, "新用户注册成功");
    Ok(AuthResponse {
        user: profile,
        tokens,
    })
}

/// 用户登录：按邮箱/用户名查库 -> 校验账号状态与 Argon2 密码 -> 签发新双 Token
pub async fn login(state: &AppState, input: LoginInput) -> AppResult<AuthResponse> {
    let account = input.account.trim().to_lowercase();
    if account.is_empty() || input.password.is_empty() {
        return Err(AppError::BadRequest("账号和密码不能为空".to_string()));
    }

    let user = user_repo::find_by_account(&state.db, &account)
        .await?
        .ok_or_else(|| AppError::InvalidCredentials("账号或密码错误".to_string()))?;

    if user.status != "active" {
        return Err(AppError::Forbidden(
            "该账号已被禁用，请联系管理员".to_string(),
        ));
    }

    let expected_hash = user.password_hash.clone();
    let raw_pwd = input.password;
    let verified = tokio::task::spawn_blocking(move || verify_password(&raw_pwd, &expected_hash))
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("密码校验任务异常: {e}")))?;

    if !verified {
        return Err(AppError::InvalidCredentials("账号或密码错误".to_string()));
    }

    let tokens = issue_token_pair(
        state,
        &user.id,
        &user.role,
        &input.device_name,
        &input.ip_address,
    )
    .await?;

    tracing::info!(user_id = %user.id, "用户登录成功");
    Ok(AuthResponse {
        user: user.into_profile(),
        tokens,
    })
}

/// 刷新令牌（执行 Refresh Token 轮换：吊销旧会话并签发全新双 Token）
pub async fn refresh_tokens(
    state: &AppState,
    refresh_token: &str,
    device_name: &str,
    ip_address: &str,
) -> AppResult<AuthTokens> {
    let raw = refresh_token.trim();
    if raw.is_empty() {
        return Err(AppError::InvalidCredentials(
            "缺少 Refresh Token".to_string(),
        ));
    }

    let token_hash = sha256_hex(raw);
    let session = user_repo::find_session_by_hash(&state.db, &token_hash)
        .await?
        .ok_or_else(|| AppError::InvalidCredentials("刷新令牌无效，请重新登录".to_string()))?;

    let now = Utc::now();
    if session.revoked_at.is_some() || session.expires_at <= now {
        return Err(AppError::InvalidCredentials(
            "刷新令牌已失效或过期，请重新登录".to_string(),
        ));
    }

    let user = user_repo::find_by_id(&state.db, &session.user_id)
        .await?
        .ok_or_else(|| AppError::InvalidCredentials("关联账号不存在".to_string()))?;

    if user.status != "active" {
        return Err(AppError::Forbidden("账号状态异常".to_string()));
    }

    // 吊销旧 Refresh Token，防止同一令牌被重复使用
    user_repo::revoke_session_by_id(&state.db, &session.id, now).await?;

    issue_token_pair(state, &user.id, &user.role, device_name, ip_address).await
}

/// 安全登出：将当前 Access Token 加入剩余 TTL 黑名单，并吊销对应的 Refresh Token（或全部设备）
pub async fn logout(
    state: &AppState,
    auth_user: &AuthUser,
    refresh_token: Option<&str>,
    all_devices: bool,
) -> AppResult<()> {
    let now = Utc::now();

    // 1. 将当前短期 JWT 的 jti 写入缓存黑名单（过期时间仅需保留到原 JWT 自动失效）
    let now_ts = usize::try_from(now.timestamp().max(0)).unwrap_or(0);
    let remaining_secs = auth_user.exp.saturating_sub(now_ts) as u64;
    if remaining_secs > 0 {
        let blacklist_key = format!("mf:auth:blacklist:{}", auth_user.jti);
        state
            .cache
            .set(&blacklist_key, "1", Some(remaining_secs))
            .await;
    }

    // 2. 吊销数据库中的 Refresh Token 会话
    if all_devices {
        user_repo::revoke_all_user_sessions(&state.db, &auth_user.user_id, now).await?;
    } else if let Some(rt) = refresh_token.map(str::trim).filter(|s| !s.is_empty()) {
        let hash = sha256_hex(rt);
        if let Some(session) = user_repo::find_session_by_hash(&state.db, &hash).await? {
            if session.user_id == auth_user.user_id {
                user_repo::revoke_session_by_id(&state.db, &session.id, now).await?;
            }
        }
    }

    tracing::info!(user_id = %auth_user.user_id, all_devices, "用户已安全登出");
    Ok(())
}

/// 获取当前登录用户安全资料
pub async fn get_me(state: &AppState, user_id: &str) -> AppResult<UserProfile> {
    let user = user_repo::find_by_id(&state.db, user_id)
        .await?
        .ok_or_else(|| AppError::NotFound("用户不存在".to_string()))?;
    Ok(user.into_profile())
}

// =============================================================================
// 内部密码学与参数校验工具函数
// =============================================================================

/// 签发成对的 JWT AccessToken + 高熵 RefreshToken，并将 RefreshToken 哈希持久化
async fn issue_token_pair(
    state: &AppState,
    user_id: &str,
    role: &str,
    device_name: &str,
    ip_address: &str,
) -> AppResult<AuthTokens> {
    let now = Utc::now();
    let iat = usize::try_from(now.timestamp().max(0)).unwrap_or(0);
    let ttl = state.config.jwt_access_ttl_secs;
    let exp = iat.saturating_add(usize::try_from(ttl).unwrap_or(1800));

    let claims = AccessTokenClaims {
        sub: user_id.to_string(),
        jti: Uuid::new_v4().to_string(),
        role: role.to_string(),
        iat,
        exp,
    };

    let access_token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.config.jwt_secret.as_bytes()),
    )
    .map_err(|e| AppError::Internal(anyhow::anyhow!("JWT 签发失败: {e}")))?;

    // 使用两段随机 UUID 拼接生成高熵 Refresh Token（256 bit 级随机度），库中只保存 SHA-256 哈希
    let refresh_token = format!("mfr_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let refresh_hash = sha256_hex(&refresh_token);
    let session_id = Uuid::new_v4().to_string();
    let expires_at = now + Duration::days(state.config.jwt_refresh_ttl_days);

    user_repo::insert_session(
        &state.db,
        NewSessionRow {
            id: &session_id,
            user_id,
            refresh_token_hash: &refresh_hash,
            device_name,
            ip_address,
            expires_at,
            now,
        },
    )
    .await?;

    Ok(AuthTokens {
        access_token,
        refresh_token,
        token_type: "Bearer".to_string(),
        expires_in_secs: ttl,
    })
}

/// 使用 Argon2id + 随机盐对用户明文密码进行抗 GPU 暴力破解哈希
pub fn hash_password(plain: &str) -> AppResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(plain.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::Internal(anyhow::anyhow!("Argon2 哈希失败: {e}")))
}

/// 恒定时间比对明文密码与数据库存储的 Argon2id 哈希
pub fn verify_password(plain: &str, phc_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(phc_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(plain.as_bytes(), &parsed)
        .is_ok()
}

/// 计算字符串 SHA-256 十六进制摘要（用于存储 Refresh Token 哈希）
pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

fn validate_username(u: &str) -> AppResult<()> {
    if u.len() < 3 || u.len() > 32 {
        return Err(AppError::BadRequest(
            "用户名长度需在 3~32 个字符之间".to_string(),
        ));
    }
    if !u
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(AppError::BadRequest(
            "用户名仅支持英文字母、数字、下划线或短横线".to_string(),
        ));
    }
    Ok(())
}

fn validate_email(e: &str) -> AppResult<()> {
    let parts: Vec<&str> = e.split('@').collect();
    if e.len() > 120 || parts.len() != 2 || parts[0].is_empty() || !parts[1].contains('.') {
        return Err(AppError::BadRequest("请输入有效的邮箱地址".to_string()));
    }
    Ok(())
}

fn validate_password(p: &str) -> AppResult<()> {
    if p.len() < 6 || p.len() > 72 {
        return Err(AppError::BadRequest(
            "密码长度需在 6~72 个字符之间".to_string(),
        ));
    }
    Ok(())
}
