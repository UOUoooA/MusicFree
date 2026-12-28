// =============================================================================
// MusicFree 后端库入口（lib.rs）
// 为什么要把路由装配拆到 lib.rs 而不是全写在 main.rs？
//   因为集成测试和单元测试可以直接引入 `musicfree_server::build_app(state)`，
//   在内存中零端口直接测完整 HTTP 路由、中间件、鉴权与数据库闭环！
// =============================================================================

pub mod cache;
pub mod config;
pub mod db;
pub mod error;
pub mod middleware;
pub mod repositories;
pub mod routes;
pub mod services;
pub mod state;

use axum::{http::header, middleware as axum_mw, Router};
use tower_http::compression::{CompressionLayer, Predicate};
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;

use crate::middleware::request_id::request_id_middleware;
use crate::state::AppState;

/// 响应压缩白名单策略：
///   - 仅对 JSON 与纯文本响应启用 Gzip 压缩；
///   - 严格排除安装包二进制流（application/octet-stream）、音视频流（audio/*）与 SSE 事件流（text/event-stream），
///     避免对已压缩安装包二次压缩造成截断报错（error decoding response body），同时保留精确 Content-Length 供客户端展示进度条。
#[derive(Clone, Copy)]
struct CompressJsonAndTextOnly;

impl Predicate for CompressJsonAndTextOnly {
    fn should_compress<B>(&self, response: &axum::http::Response<B>) -> bool {
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| {
                let low = ct.to_lowercase();
                low.starts_with("application/json") || low.starts_with("text/plain")
            })
    }
}

/// 构建完整挂载好中间件与全局状态的 Axum Router
pub fn build_app(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .nest("/api/v1", routes::api_router())
        .layer(CompressionLayer::new().compress_when(CompressJsonAndTextOnly)) // 仅压缩 JSON/文本，保护二进制与流式接口
        .layer(TraceLayer::new_for_http()) // 自动记录请求耗时与状态码
        .layer(axum_mw::from_fn(request_id_middleware)) // 全链路 X-Request-Id 注入
        .layer(cors)
        .with_state(state)
}
