use std::time::Instant;

use axum::{
    extract::{Path, State},
    routing::{delete, get},
    Json, Router,
};
use chrono::Utc;
use musicfree_types::{ApiResponse, FavoriteRecord};
use serde::Deserialize;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_favorites).post(add_favorite))
        .route("/{track_id}", delete(remove_favorite))
}

async fn list_favorites(State(state): State<AppState>) -> Json<ApiResponse<Vec<FavoriteRecord>>> {
    let start = Instant::now();
    match state.db.list_favorites().await {
        Ok(list) => Json(ApiResponse::ok(list, start.elapsed().as_millis() as u64, false)),
        Err(e) => Json(ApiResponse::err(500, e.to_string(), start.elapsed().as_millis() as u64)),
    }
}

#[derive(Debug, Deserialize)]
struct AddFavoriteReq {
    track_id: String,
    source: String,
    source_id: String,
    title: String,
    artists: String,
    album: Option<String>,
    duration_ms: Option<i64>,
    cover_url: Option<String>,
    quality_label: Option<String>,
    ext: Option<String>,
}

async fn add_favorite(
    State(state): State<AppState>,
    Json(req): Json<AddFavoriteReq>,
) -> Json<ApiResponse<FavoriteRecord>> {
    let start = Instant::now();
    let record = FavoriteRecord {
        track_id: req.track_id,
        source: req.source,
        source_id: req.source_id,
        title: req.title,
        artists: req.artists,
        album: req.album.unwrap_or_default(),
        duration_ms: req.duration_ms.unwrap_or(0),
        cover_url: req.cover_url,
        quality_label: req.quality_label.unwrap_or_else(|| "标准".to_string()),
        ext: req.ext.unwrap_or_else(|| "mp3".to_string()),
        created_at: Utc::now(),
    };

    match state.db.upsert_favorite(&record).await {
        Ok(()) => Json(ApiResponse::ok(record, start.elapsed().as_millis() as u64, false)),
        Err(e) => Json(ApiResponse::err(500, e.to_string(), start.elapsed().as_millis() as u64)),
    }
}

async fn remove_favorite(
    State(state): State<AppState>,
    Path(track_id): Path<String>,
) -> Json<ApiResponse<bool>> {
    let start = Instant::now();
    match state.db.delete_favorite(&track_id).await {
        Ok(deleted) => Json(ApiResponse::ok(deleted, start.elapsed().as_millis() as u64, false)),
        Err(e) => Json(ApiResponse::err(500, e.to_string(), start.elapsed().as_millis() as u64)),
    }
}
