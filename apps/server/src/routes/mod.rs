pub mod ai;
pub mod favorites;
pub mod music;

use axum::{extract::State, routing::get, Json, Router};
use musicfree_types::{ApiResponse, HealthStatus};

use crate::state::AppState;

pub fn api_router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .nest("/music", music::router())
        .nest("/favorites", favorites::router())
        .nest("/ai", ai::router())
}

async fn health(State(state): State<AppState>) -> Json<ApiResponse<HealthStatus>> {
    let status = HealthStatus {
        service: "musicfree-server".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        db_driver: state.db.driver_name().to_string(),
        cache_backend: state.cache.backend_name().to_string(),
        uptime_secs: state.started_at.elapsed().as_secs(),
    };
    Json(ApiResponse::ok(status, 0, false))
}
