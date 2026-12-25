// =============================================================================
// 全链路追踪中间件（X-Request-Id）
// 作用：
//   - 若调用方/网关已传入 X-Request-Id 则沿用，否则生成新的 UUID v4；
//   - 将 RequestId 存入请求 Extension（供后续 Handler 取用）并回写到 HTTP 响应头；
//   - 线上排查故障时，只需凭客户端拿到的 X-Request-Id 就能在日志里秒定位完整上下文。
// =============================================================================

use axum::{
    extract::Request,
    http::{HeaderName, HeaderValue},
    middleware::Next,
    response::Response,
};
use uuid::Uuid;

pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// 注入到请求 Extension 中的强类型 RequestId 包装
#[derive(Debug, Clone)]
pub struct RequestId(pub String);

/// Axum 中间件函数：自动生成/透传 X-Request-Id
pub async fn request_id_middleware(mut req: Request, next: Next) -> Response {
    let header_name = HeaderName::from_static(REQUEST_ID_HEADER);
    let req_id = req
        .headers()
        .get(&header_name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64)
        .map(ToString::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    req.extensions_mut().insert(RequestId(req_id.clone()));

    let mut resp = next.run(req).await;
    if let Ok(val) = HeaderValue::from_str(&req_id) {
        resp.headers_mut().insert(header_name, val);
    }
    resp
}
