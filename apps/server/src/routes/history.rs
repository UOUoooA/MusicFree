// =============================================================================
// 播放历史与听歌统计路由模块（/api/v1/history）
// 全部接口受 `AuthUser` 强制保护，沉淀用户听歌流水供个人看板与后续 AI 口味分析使用：
//   - POST /api/v1/history        上报一次播放记录
//   - GET  /api/v1/history        分页查询最近播放历史（?limit=20&offset=0）
//   - GET  /api/v1/history/stats  获取近 N 天听歌统计洞察（?days=30）
// =============================================================================

use std::time::Instant;

use axum::{
    extract::{Extension, Query, State},
    routing::get,
    Json, Router,
};
use musicfree_types::{ApiResponse, ListeningStats, PlayHistoryItem};
use serde::Deserialize;

use crate::error::AppResult;
use crate::middleware::auth::AuthUser;
use crate::middleware::request_id::RequestId;
use crate::routes::playlists::AddTrackReq;
use crate::services::history_service;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_history).post(record_play))
        .route("/stats", get(get_stats))
}

#[derive(Debug, Deserialize)]
struct RecordPlayReq {
    #[serde(flatten)]
    track: AddTrackReq,
    /// 本次实际收听毫秒数（用于分析完播率与偏好权重）
    #[serde(default)]
    played_ms: i64,
}

#[derive(Debug, Deserialize)]
struct ListHistoryQuery {
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct StatsQuery {
    days: Option<i64>,
}

async fn record_play(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
    Json(req): Json<RecordPlayReq>,
) -> AppResult<Json<ApiResponse<PlayHistoryItem>>> {
    let start = Instant::now();
    let item = history_service::record_play(&state, &user.user_id, req.track.into(), req.played_ms)
        .await?;
    Ok(Json(
        ApiResponse::ok(item, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}

async fn list_history(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
    Query(q): Query<ListHistoryQuery>,
) -> AppResult<Json<ApiResponse<Vec<PlayHistoryItem>>>> {
    let start = Instant::now();
    let items = history_service::list_history(&state, &user.user_id, q.limit, q.offset).await?;
    Ok(Json(
        ApiResponse::ok(items, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}

async fn get_stats(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    user: AuthUser,
    Query(q): Query<StatsQuery>,
) -> AppResult<Json<ApiResponse<ListeningStats>>> {
    let start = Instant::now();
    let stats = history_service::get_stats(&state, &user.user_id, q.days).await?;
    Ok(Json(
        ApiResponse::ok(stats, start.elapsed().as_millis() as u64, false).with_request_id(req_id.0),
    ))
}
