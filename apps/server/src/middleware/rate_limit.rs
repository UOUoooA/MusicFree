// =============================================================================
// 接口限流与防刷模块（基于 Redis 优先 + 内存平滑降级）
// 设计要点：
//   - 统一 Key 命名空间：`mf:rl:{scope}:{subject}`（遵循 ARCHITECTURE.md 规范）；
//   - 支持按登录用户 ID 优先识别，未登录游客按代理透传 IP（X-Forwarded-For / X-Real-IP）识别；
//   - 超限时统一返回 AppError::TooManyRequests（HTTP 429 + 业务码 42901 + Retry-After 头）。
// =============================================================================

use axum::http::HeaderMap;
use chrono::Utc;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// 从请求头提取客户端标识（登录用户用 user_id，游客用客户端 IP）
pub fn resolve_subject(headers: &HeaderMap, user_id: Option<&str>) -> String {
    if let Some(uid) = user_id {
        return format!("u:{uid}");
    }
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .or_else(|| headers.get("x-real-ip").and_then(|v| v.to_str().ok()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("local");
    format!("ip:{ip}")
}

/// 通用限流检查：在 `window_secs` 秒内最多允许 `limit` 次调用，超限返回 42901
pub async fn check_rate_limit(
    state: &AppState,
    scope: &str,
    subject: &str,
    limit: u64,
    window_secs: u64,
    friendly_tip: &str,
) -> AppResult<()> {
    if limit == 0 {
        return Ok(());
    }
    let key = format!("mf:rl:{scope}:{subject}");
    let (count, retry_after_secs) = state.cache.incr_with_ttl(&key, window_secs).await;
    if count > limit {
        tracing::warn!(
            scope = scope,
            subject = subject,
            count = count,
            limit = limit,
            retry_after_secs = retry_after_secs,
            "触发接口限流保护"
        );
        return Err(AppError::TooManyRequests {
            message: format!("{friendly_tip}（请在 {retry_after_secs} 秒后重试）"),
            retry_after_secs,
        });
    }
    Ok(())
}

/// AI 每日配额限流检查（按 UTC 日期自然日桶计数，保护大模型账单）
pub async fn check_ai_daily_quota(
    state: &AppState,
    headers: &HeaderMap,
    user_id: Option<&str>,
) -> AppResult<()> {
    let limit = state.config.rate_limit_ai_per_day;
    let subject = resolve_subject(headers, user_id);
    let day = Utc::now().format("%Y-%m-%d");
    let scoped = format!("{subject}:{day}");
    check_rate_limit(
        state,
        "ai",
        &scoped,
        limit,
        86_400,
        "今日 AI 策展体验次数已达上限",
    )
    .await
}
