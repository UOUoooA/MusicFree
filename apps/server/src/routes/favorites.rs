// =============================================================================
// 收藏夹路由模块（/api/v1/favorites）
// 演示标准的 RESTful CRUD 接口风格，底层直接对接 SQLx 双数据库（SQLite / PostgreSQL）。
// =============================================================================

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

/// 注册收藏夹相关接口：
/// - GET    /api/v1/favorites            获取全部收藏
/// - POST   /api/v1/favorites            新增/更新收藏
/// - DELETE /api/v1/favorites/{track_id} 取消收藏
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_favorites).post(add_favorite))
        .route("/{track_id}", delete(remove_favorite))
}

/// 查询当前收藏列表（按收藏时间倒序）
async fn list_favorites(State(state): State<AppState>) -> Json<ApiResponse<Vec<FavoriteRecord>>> {
    let start = Instant::now();
    match state.db.list_favorites().await {
        Ok(list) => Json(ApiResponse::ok(
            list,
            start.elapsed().as_millis() as u64,
            false,
        )),
        Err(e) => Json(ApiResponse::err(
            500,
            e.to_string(),
            start.elapsed().as_millis() as u64,
        )),
    }
}

/// 新增收藏请求体（由前端提交 JSON 自动反序列化）
#[derive(Debug, Deserialize)]
struct AddFavoriteReq {
    /// 复合主键，格式为 "{source}:{source_id}"，例如 "netease:287398"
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

/// 添加一首歌到数据库收藏表（重复收藏会自动 Upsert 更新）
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
        Ok(()) => Json(ApiResponse::ok(
            record,
            start.elapsed().as_millis() as u64,
            false,
        )),
        Err(e) => Json(ApiResponse::err(
            500,
            e.to_string(),
            start.elapsed().as_millis() as u64,
        )),
    }
}

/// 从路径参数提取 track_id 并删除对应收藏记录
async fn remove_favorite(
    State(state): State<AppState>,
    Path(track_id): Path<String>,
) -> Json<ApiResponse<bool>> {
    let start = Instant::now();
    match state.db.delete_favorite(&track_id).await {
        Ok(deleted) => Json(ApiResponse::ok(
            deleted,
            start.elapsed().as_millis() as u64,
            false,
        )),
        Err(e) => Json(ApiResponse::err(
            500,
            e.to_string(),
            start.elapsed().as_millis() as u64,
        )),
    }
}
