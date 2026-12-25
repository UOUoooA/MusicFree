// =============================================================================
// 统一业务错误处理模块（AppError）
// 设计规范：
//   1. 所有 Service / Handler 统一返回 `AppResult<T>`（即 `Result<T, AppError>`）；
//   2. 实现 Axum 的 `IntoResponse`，自动将错误转换为标准 HTTP 状态码 + 业务码 JSON；
//   3. 对 50000 内部异常严格脱敏：详细原因写入服务端 tracing 日志，绝不向客户端泄露 SQL 或堆栈。
// =============================================================================

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use musicfree_types::ApiResponse;
use thiserror::Error;

/// 全局统一结果类型别名，简化 Handler 与 Service 函数签名
pub type AppResult<T> = Result<T, AppError>;

/// 后端标准错误枚举（业务码与 docs/ARCHITECTURE.md 严格一致）
#[derive(Debug, Error)]
pub enum AppError {
    /// 40001：参数校验不通过（如邮箱格式错误、密码太短）
    #[error("{0}")]
    BadRequest(String),

    /// 40101：未携带令牌、JWT 过期或已被登出吊销（前端收到此码应自动尝试 Refresh）
    #[error("{0}")]
    Unauthorized(String),

    /// 40102：用户名/密码错误，或 Refresh Token 无效/已过期
    #[error("{0}")]
    InvalidCredentials(String),

    /// 40301：已登录但无权访问目标资源（例如操作他人歌单）
    #[error("{0}")]
    Forbidden(String),

    /// 40401：目标资源不存在
    #[error("{0}")]
    NotFound(String),

    /// 40901：唯一约束冲突（如邮箱/用户名已被注册）
    #[error("{0}")]
    Conflict(String),

    /// 41201：前置条件未满足（例如未配置 AI 模型 API Key）
    #[error("{0}")]
    PreconditionFailed(String),

    /// 42901：触发 Redis/内存滑动窗口限流或 AI 每日配额耗尽（携带建议重试等待秒数）
    #[error("{message}")]
    TooManyRequests {
        message: String,
        retry_after_secs: u64,
    },

    /// 50201：上游音源或外部 AI 接口调用失败
    #[error("{0}")]
    Upstream(String),

    /// 50000：数据库、序列化等未预期内部异常（对客户端隐藏内部细节）
    #[error("内部服务异常: {0}")]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    /// 将错误映射为 (HTTP 状态码, 细粒度业务码, 对外安全文案)
    fn to_parts(&self) -> (StatusCode, i32, String) {
        match self {
            Self::BadRequest(msg) => (StatusCode::BAD_REQUEST, 40001, msg.clone()),
            Self::Unauthorized(msg) => (StatusCode::UNAUTHORIZED, 40101, msg.clone()),
            Self::InvalidCredentials(msg) => (StatusCode::UNAUTHORIZED, 40102, msg.clone()),
            Self::Forbidden(msg) => (StatusCode::FORBIDDEN, 40301, msg.clone()),
            Self::NotFound(msg) => (StatusCode::NOT_FOUND, 40401, msg.clone()),
            Self::Conflict(msg) => (StatusCode::CONFLICT, 40901, msg.clone()),
            Self::PreconditionFailed(msg) => (StatusCode::PRECONDITION_FAILED, 41201, msg.clone()),
            Self::TooManyRequests { message, .. } => {
                (StatusCode::TOO_MANY_REQUESTS, 42901, message.clone())
            }
            Self::Upstream(msg) => (StatusCode::BAD_GATEWAY, 50201, msg.clone()),
            Self::Internal(err) => {
                // 仅在服务端记录完整错误链路，对外返回脱敏文案
                tracing::error!(error = %err, "服务器内部异常");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    50000,
                    "服务器开小差了，请稍后重试".to_string(),
                )
            }
        }
    }
}

impl From<sqlx::Error> for AppError {
    fn from(err: sqlx::Error) -> Self {
        Self::Internal(anyhow::Error::new(err))
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let retry_after = match &self {
            Self::TooManyRequests {
                retry_after_secs, ..
            } => Some(*retry_after_secs),
            _ => None,
        };
        let (status, code, message) = self.to_parts();
        let body = Json(ApiResponse::<()>::err(code, message, 0));
        let mut resp = (status, body).into_response();
        if let Some(secs) = retry_after {
            if let Ok(val) = axum::http::HeaderValue::from_str(&secs.max(1).to_string()) {
                resp.headers_mut()
                    .insert(axum::http::header::RETRY_AFTER, val);
            }
        }
        resp
    }
}
