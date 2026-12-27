// =============================================================================
// API v1 总路由注册表
// 所有接口都统一挂在 `/api/v1` 前缀下，按业务域拆分为独立子模块：
//   - /api/v1/health       健康检查与运行指标（数据库驱动、缓存后端、运行时长）
//   - /api/v1/auth/*       注册 / 登录 / 刷新令牌 / 登出 / 当前用户信息
//   - /api/v1/playlists/*  个人歌单与曲目关联管理（强鉴权）
//   - /api/v1/favorites/*  快捷收藏接口（登录走个人「我喜欢」歌单，游客平滑兼容）
//   - /api/v1/music/*      多源搜索、直链解析、音频流代理、同步歌词
//   - /api/v1/ai/*         AI 语义策展与点歌扩展入口
// =============================================================================

pub mod ai;
pub mod app_release;
pub mod auth;
pub mod favorites;
pub mod history;
pub mod music;
pub mod playlists;

use axum::{
    extract::{Extension, State},
    routing::get,
    Json, Router,
};
use musicfree_types::{ApiResponse, HealthStatus};

use crate::middleware::request_id::RequestId;
use crate::state::AppState;

/// 汇总所有业务子模块的路由树
pub fn api_router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .nest("/auth", auth::router())
        .nest("/playlists", playlists::router())
        .nest("/favorites", favorites::router())
        .nest("/history", history::router())
        .nest("/music", music::router())
        .nest("/ai", ai::router())
        .nest("/app", app_release::router())
}

/// GET /api/v1/health —— 供桌面端遥测卡片与 Docker/云服务器健康探针调用
async fn health(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
) -> Json<ApiResponse<HealthStatus>> {
    let status = HealthStatus {
        service: "musicfree-server".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        db_driver: state.db.driver_name().to_string(),
        cache_backend: state.cache.backend_name().to_string(),
        uptime_secs: state.started_at.elapsed().as_secs(),
    };
    Json(ApiResponse::ok(status, 0, false).with_request_id(req_id.0))
}
