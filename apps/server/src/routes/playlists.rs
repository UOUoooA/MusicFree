// =============================================================================
// 歌单路由模块（/api/v1/playlists）
// 全部接口受 `AuthUser` 强制保护，只操作当前登录用户的个人歌单与曲目关联。
//   - GET    /api/v1/playlists                              获取我的全部歌单
//   - POST   /api/v1/playlists                              新建自建歌单
//   - DELETE /api/v1/playlists/{playlist_id}                删除自建歌单
//   - GET    /api/v1/playlists/{playlist_id}/tracks         获取歌单内曲目
//   - POST   /api/v1/playlists/{playlist_id}/tracks         向歌单添加曲目（自动按需写入 tracks 表）
//   - DELETE /api/v1/playlists/{playlist_id}/tracks/{tid}   从歌单移除曲目
// =============================================================================

use std::time::Instant;

use axum::{
    extract::{Extension, Path, State},
    routing::{delete, get},
    Json, Router,
};
use musicfree_types::{ApiResponse, FavoriteRecord, PlaylistSummary};
use serde::Deserialize;

use crate::error::AppResult;
use crate::middleware::auth::AuthUser;
use crate::middleware::request_id::RequestId;
use crate::services::playlist_service::{self, TrackSnapshotInput};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_playlists).post(create_playlist))
        .route("/{playlist_id}", delete(delete_playlist))
        .route("/{playlist_id}/tracks", get(list_tracks).post(add_track))
        .route("/{playlist_id}/tracks/{track_id}", delete(remove_track))
}

#[derive(Debug, Deserialize)]
struct CreatePlaylistReq {
    name: String,
    description: Option<String>,
    #[serde(default)]
    is_public: bool,
}

#[derive(Debug, Deserialize)]
pub struct AddTrackReq {
    #[serde(default)]
    pub track_id: String,
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artists: String,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
    pub cover_url: Option<String>,
    pub quality_label: Option<String>,
    pub ext: Option<String>,
}

impl From<AddTrackReq> for TrackSnapshotInput {
    fn from(req: AddTrackReq) -> Self {
        Self {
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
        }
    }
}

async fn list_playlists(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
) -> AppResult<Json<ApiResponse<Vec<PlaylistSummary>>>> {
    let start = Instant::now();
    let list = playlist_service::list_my_playlists(&state, &user.user_id).await?;
    Ok(Json(
        ApiResponse::ok(list, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}

async fn create_playlist(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
    Json(req): Json<CreatePlaylistReq>,
) -> AppResult<Json<ApiResponse<PlaylistSummary>>> {
    let start = Instant::now();
    let created = playlist_service::create_user_playlist(
        &state,
        &user.user_id,
        &req.name,
        req.description.as_deref(),
        req.is_public,
    )
    .await?;
    Ok(Json(
        ApiResponse::ok(created, start.elapsed().as_millis() as u64, false)
            .with_request_id(req_id.0),
    ))
}

async fn delete_playlist(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
    Path(playlist_id): Path<String>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let start = Instant::now();
    let deleted =
        playlist_service::delete_user_playlist(&state, &user.user_id, &playlist_id).await?;
    Ok(Json(
        ApiResponse::ok(deleted, start.elapsed().as_millis() as u64, false)
            .with_request_id(req_id.0),
    ))
}

async fn list_tracks(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
    Path(playlist_id): Path<String>,
) -> AppResult<Json<ApiResponse<Vec<FavoriteRecord>>>> {
    let start = Instant::now();
    let tracks = playlist_service::get_playlist_tracks(&state, &user.user_id, &playlist_id).await?;
    Ok(Json(
        ApiResponse::ok(tracks, start.elapsed().as_millis() as u64, false)
            .with_request_id(req_id.0),
    ))
}

async fn add_track(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
    Path(playlist_id): Path<String>,
    Json(req): Json<AddTrackReq>,
) -> AppResult<Json<ApiResponse<FavoriteRecord>>> {
    let start = Instant::now();
    let rec = playlist_service::add_track_to_user_playlist(
        &state,
        &user.user_id,
        &playlist_id,
        req.into(),
    )
    .await?;
    Ok(Json(
        ApiResponse::ok(rec, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}

async fn remove_track(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
    Path((playlist_id, track_id)): Path<(String, String)>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let start = Instant::now();
    let removed = playlist_service::remove_track_from_user_playlist(
        &state,
        &user.user_id,
        &playlist_id,
        &track_id,
    )
    .await?;
    Ok(Json(
        ApiResponse::ok(removed, start.elapsed().as_millis() as u64, false)
            .with_request_id(req_id.0),
    ))
}
