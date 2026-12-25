// =============================================================================
// 用户与登录会话数据访问层（users / user_sessions）
// 严格遵守 SQL 规范：全部显式列字段（禁 SELECT *）、全部参数化绑定防注入。
// =============================================================================

use chrono::{DateTime, Utc};
use musicfree_types::UserProfile;
use sqlx::Row;

use crate::db::{parse_rfc3339_utc, Database};
use crate::error::{AppError, AppResult};

/// 内部完整用户实体（含密码哈希，绝不直接序列化返回前端！）
#[derive(Debug, Clone)]
pub struct UserEntity {
    pub id: String,
    pub username: String,
    pub email: String,
    pub password_hash: String,
    pub nickname: String,
    pub avatar_url: Option<String>,
    pub role: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
}

impl UserEntity {
    /// 转换为对外安全的用户资料 DTO（自动剥离 password_hash）
    pub fn into_profile(self) -> UserProfile {
        UserProfile {
            id: self.id,
            username: self.username,
            email: self.email,
            nickname: self.nickname,
            avatar_url: self.avatar_url,
            role: self.role,
            created_at: self.created_at,
        }
    }
}

/// 内部会话记录实体（对应 user_sessions 表）
#[derive(Debug, Clone)]
pub struct SessionEntity {
    pub id: String,
    pub user_id: String,
    pub expires_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

/// 新建用户写入入参
pub struct NewUserRow<'a> {
    pub id: &'a str,
    pub username: &'a str,
    pub email: &'a str,
    pub password_hash: &'a str,
    pub nickname: &'a str,
    pub now: DateTime<Utc>,
}

/// 新建会话写入入参
pub struct NewSessionRow<'a> {
    pub id: &'a str,
    pub user_id: &'a str,
    pub refresh_token_hash: &'a str,
    pub device_name: &'a str,
    pub ip_address: &'a str,
    pub expires_at: DateTime<Utc>,
    pub now: DateTime<Utc>,
}

/// 检查用户名或邮箱是否已被占用
pub async fn exists_by_username_or_email(
    db: &Database,
    username: &str,
    email: &str,
) -> AppResult<bool> {
    let count: i64 = match db {
        Database::Sqlite(pool) => {
            sqlx::query_scalar("SELECT COUNT(1) FROM users WHERE username = ?1 OR email = ?2")
                .bind(username)
                .bind(email)
                .fetch_one(pool)
                .await?
        }
        Database::Postgres(pool) => {
            sqlx::query_scalar("SELECT COUNT(1) FROM users WHERE username = $1 OR email = $2")
                .bind(username)
                .bind(email)
                .fetch_one(pool)
                .await?
        }
    };
    Ok(count > 0)
}

/// 插入新用户记录
pub async fn insert_user(db: &Database, row: NewUserRow<'_>) -> AppResult<()> {
    let now_str = row.now.to_rfc3339();
    match db {
        Database::Sqlite(pool) => {
            sqlx::query(
                r#"
                INSERT INTO users (id, username, email, password_hash, nickname, avatar_url, role, status, created_at, updated_at)
                VALUES (?1, ?2, ?3, ?4, ?5, NULL, 'user', 'active', ?6, ?6)
                "#,
            )
            .bind(row.id)
            .bind(row.username)
            .bind(row.email)
            .bind(row.password_hash)
            .bind(row.nickname)
            .bind(&now_str)
            .execute(pool)
            .await
            .map_err(map_unique_user_err)?;
        }
        Database::Postgres(pool) => {
            sqlx::query(
                r#"
                INSERT INTO users (id, username, email, password_hash, nickname, avatar_url, role, status, created_at, updated_at)
                VALUES ($1, $2, $3, $4, $5, NULL, 'user', 'active', $6, $6)
                "#,
            )
            .bind(row.id)
            .bind(row.username)
            .bind(row.email)
            .bind(row.password_hash)
            .bind(row.nickname)
            .bind(row.now)
            .execute(pool)
            .await
            .map_err(map_unique_user_err)?;
        }
    }
    Ok(())
}

/// 按“邮箱或用户名”查询用户（登录时兼容输入邮箱或用户名）
pub async fn find_by_account(db: &Database, account: &str) -> AppResult<Option<UserEntity>> {
    match db {
        Database::Sqlite(pool) => {
            let row = sqlx::query(
                "SELECT id, username, email, password_hash, nickname, avatar_url, role, status, created_at FROM users WHERE email = ?1 OR username = ?1 LIMIT 1",
            )
            .bind(account)
            .fetch_optional(pool)
            .await?;
            Ok(row.map(|r| UserEntity {
                id: r.get("id"),
                username: r.get("username"),
                email: r.get("email"),
                password_hash: r.get("password_hash"),
                nickname: r.get("nickname"),
                avatar_url: r.get("avatar_url"),
                role: r.get("role"),
                status: r.get("status"),
                created_at: parse_rfc3339_utc(&r.get::<String, _>("created_at")),
            }))
        }
        Database::Postgres(pool) => {
            let row = sqlx::query(
                "SELECT id, username, email, password_hash, nickname, avatar_url, role, status, created_at FROM users WHERE email = $1 OR username = $1 LIMIT 1",
            )
            .bind(account)
            .fetch_optional(pool)
            .await?;
            Ok(row.map(|r| UserEntity {
                id: r.get("id"),
                username: r.get("username"),
                email: r.get("email"),
                password_hash: r.get("password_hash"),
                nickname: r.get("nickname"),
                avatar_url: r.get("avatar_url"),
                role: r.get("role"),
                status: r.get("status"),
                created_at: r.get("created_at"),
            }))
        }
    }
}

/// 按用户主键 ID 查询用户资料
pub async fn find_by_id(db: &Database, user_id: &str) -> AppResult<Option<UserEntity>> {
    match db {
        Database::Sqlite(pool) => {
            let row = sqlx::query(
                "SELECT id, username, email, password_hash, nickname, avatar_url, role, status, created_at FROM users WHERE id = ?1 LIMIT 1",
            )
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
            Ok(row.map(|r| UserEntity {
                id: r.get("id"),
                username: r.get("username"),
                email: r.get("email"),
                password_hash: r.get("password_hash"),
                nickname: r.get("nickname"),
                avatar_url: r.get("avatar_url"),
                role: r.get("role"),
                status: r.get("status"),
                created_at: parse_rfc3339_utc(&r.get::<String, _>("created_at")),
            }))
        }
        Database::Postgres(pool) => {
            let row = sqlx::query(
                "SELECT id, username, email, password_hash, nickname, avatar_url, role, status, created_at FROM users WHERE id = $1 LIMIT 1",
            )
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
            Ok(row.map(|r| UserEntity {
                id: r.get("id"),
                username: r.get("username"),
                email: r.get("email"),
                password_hash: r.get("password_hash"),
                nickname: r.get("nickname"),
                avatar_url: r.get("avatar_url"),
                role: r.get("role"),
                status: r.get("status"),
                created_at: r.get("created_at"),
            }))
        }
    }
}

/// 写入新的 Refresh Token 会话记录（仅落库 SHA-256 哈希）
pub async fn insert_session(db: &Database, row: NewSessionRow<'_>) -> AppResult<()> {
    match db {
        Database::Sqlite(pool) => {
            sqlx::query(
                r#"
                INSERT INTO user_sessions (id, user_id, refresh_token_hash, device_name, ip_address, expires_at, revoked_at, created_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7)
                "#,
            )
            .bind(row.id)
            .bind(row.user_id)
            .bind(row.refresh_token_hash)
            .bind(row.device_name)
            .bind(row.ip_address)
            .bind(row.expires_at.to_rfc3339())
            .bind(row.now.to_rfc3339())
            .execute(pool)
            .await?;
        }
        Database::Postgres(pool) => {
            sqlx::query(
                r#"
                INSERT INTO user_sessions (id, user_id, refresh_token_hash, device_name, ip_address, expires_at, revoked_at, created_at)
                VALUES ($1, $2, $3, $4, $5, $6, NULL, $7)
                "#,
            )
            .bind(row.id)
            .bind(row.user_id)
            .bind(row.refresh_token_hash)
            .bind(row.device_name)
            .bind(row.ip_address)
            .bind(row.expires_at)
            .bind(row.now)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

/// 按 Refresh Token 哈希查询会话记录
pub async fn find_session_by_hash(
    db: &Database,
    token_hash: &str,
) -> AppResult<Option<SessionEntity>> {
    match db {
        Database::Sqlite(pool) => {
            let row = sqlx::query(
                "SELECT id, user_id, expires_at, revoked_at FROM user_sessions WHERE refresh_token_hash = ?1 LIMIT 1",
            )
            .bind(token_hash)
            .fetch_optional(pool)
            .await?;
            Ok(row.map(|r| {
                let revoked_opt: Option<String> = r.get("revoked_at");
                SessionEntity {
                    id: r.get("id"),
                    user_id: r.get("user_id"),
                    expires_at: parse_rfc3339_utc(&r.get::<String, _>("expires_at")),
                    revoked_at: revoked_opt.as_deref().map(parse_rfc3339_utc),
                }
            }))
        }
        Database::Postgres(pool) => {
            let row = sqlx::query(
                "SELECT id, user_id, expires_at, revoked_at FROM user_sessions WHERE refresh_token_hash = $1 LIMIT 1",
            )
            .bind(token_hash)
            .fetch_optional(pool)
            .await?;
            Ok(row.map(|r| SessionEntity {
                id: r.get("id"),
                user_id: r.get("user_id"),
                expires_at: r.get("expires_at"),
                revoked_at: r.get("revoked_at"),
            }))
        }
    }
}

/// 吊销单条会话（用于 Refresh Token 轮换或单端登出）
pub async fn revoke_session_by_id(
    db: &Database,
    session_id: &str,
    now: DateTime<Utc>,
) -> AppResult<()> {
    match db {
        Database::Sqlite(pool) => {
            sqlx::query(
                "UPDATE user_sessions SET revoked_at = ?1 WHERE id = ?2 AND revoked_at IS NULL",
            )
            .bind(now.to_rfc3339())
            .bind(session_id)
            .execute(pool)
            .await?;
        }
        Database::Postgres(pool) => {
            sqlx::query(
                "UPDATE user_sessions SET revoked_at = $1 WHERE id = $2 AND revoked_at IS NULL",
            )
            .bind(now)
            .bind(session_id)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

/// 吊销某用户在所有设备上的有效会话（用于修改密码或安全全端登出）
pub async fn revoke_all_user_sessions(
    db: &Database,
    user_id: &str,
    now: DateTime<Utc>,
) -> AppResult<()> {
    match db {
        Database::Sqlite(pool) => {
            sqlx::query(
                "UPDATE user_sessions SET revoked_at = ?1 WHERE user_id = ?2 AND revoked_at IS NULL",
            )
            .bind(now.to_rfc3339())
            .bind(user_id)
            .execute(pool)
            .await?;
        }
        Database::Postgres(pool) => {
            sqlx::query(
                "UPDATE user_sessions SET revoked_at = $1 WHERE user_id = $2 AND revoked_at IS NULL",
            )
            .bind(now)
            .bind(user_id)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

/// 将数据库唯一键冲突错误友好地转换为 40901 业务冲突错误
fn map_unique_user_err(err: sqlx::Error) -> AppError {
    if let sqlx::Error::Database(db_err) = &err {
        let msg = db_err.message().to_lowercase();
        if msg.contains("unique") || msg.contains("duplicate") {
            return AppError::Conflict("用户名或邮箱已被注册".to_string());
        }
    }
    AppError::from(err)
}
