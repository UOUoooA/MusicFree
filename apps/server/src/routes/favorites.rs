// =============================================================================
// 收藏夹路由模块（/api/v1/favorites）
// 设计亮点（向下兼容 + 平滑升级）：
//   - 若请求携带有效 JWT（`OptionalAuthUser`），自动读写该用户的「我喜欢」歌单（tracks + playlist_tracks）；
//   - 若为未登录游客，平滑回退到轻量本地 favorites 表，确保旧前端代码零破坏运行。
// =============================================================================

use std::time::Instant;

use axum::{
    extract::{Extension, Path, State},
    routing::{delete, get},
    Json, Router,
};
use musicfree_types::{ApiResponse, FavoriteRecord};

use crate::error::AppResult;
use crate::middleware::auth::OptionalAuthUser;
use crate::middleware::request_id::RequestId;
use crate::routes::playlists::AddTrackReq;
use crate::services::playlist_service;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_favorites).post(add_favorite))
        .route("/{track_id}", delete(remove_favorite))
}

/// 查询收藏列表（登录态走个人「我喜欢」歌单，游客走本地表）
async fn list_favorites(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    OptionalAuthUser(user): OptionalAuthUser,
) -> AppResult<Json<ApiResponse<Vec<FavoriteRecord>>>> {
    let start = Instant::now();
    let uid = user.as_ref().map(|u| u.user_id.as_str());
    let list = playlist_service::list_favorites(&state, uid).await?;
    Ok(Json(
        ApiResponse::ok(list, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}

/// 添加收藏（登录态自动先落库 tracks 元数据快照，再绑定到个人「我喜欢」歌单）
async fn add_favorite(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    OptionalAuthUser(user): OptionalAuthUser,
    Json(req): Json<AddTrackReq>,
) -> AppResult<Json<ApiResponse<FavoriteRecord>>> {
    let start = Instant::now();
    let uid = user.as_ref().map(|u| u.user_id.as_str());
    let rec = playlist_service::add_favorite(&state, uid, req.into()).await?;
    Ok(Json(
        ApiResponse::ok(rec, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}

/// 取消收藏
async fn remove_favorite(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    OptionalAuthUser(user): OptionalAuthUser,
    Path(track_id): Path<String>,
) -> AppResult<Json<ApiResponse<bool>>> {
    let start = Instant::now();
    let uid = user.as_ref().map(|u| u.user_id.as_str());
    let deleted = playlist_service::remove_favorite(&state, uid, &track_id).await?;
    Ok(Json(
        ApiResponse::ok(deleted, start.elapsed().as_millis() as u64, false)
            .with_request_id(req_id.0),
    ))
}
