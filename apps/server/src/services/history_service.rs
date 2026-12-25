// =============================================================================
// 播放历史业务服务（HistoryService）
// 职责：
//   - 上报播放记录前先将曲目元信息按需 UPSERT 到 tracks 中心表，保持数据零冗余；
//   - 严格钳制分页参数（limit 1..=50, days 1..=365），防止前端误传超大参数拖垮数据库。
// =============================================================================

use chrono::Utc;
use musicfree_types::{ListeningStats, PlayHistoryItem};

use crate::error::{AppError, AppResult};
use crate::repositories::history_repo;
use crate::repositories::playlist_repo::{self, UpsertTrackRow};
use crate::services::playlist_service::TrackSnapshotInput;
use crate::state::AppState;

/// 记录一次有效播放行为：先落库曲目快照，再写播放流水
pub async fn record_play(
    state: &AppState,
    user_id: &str,
    track: TrackSnapshotInput,
    played_ms: i64,
) -> AppResult<PlayHistoryItem> {
    if track.source.trim().is_empty() || track.source_id.trim().is_empty() {
        return Err(AppError::BadRequest("曲目音源与 ID 不能为空".to_string()));
    }
    let safe_played_ms = played_ms.clamp(0, 86_400_000);
    let now = Utc::now();

    let normalized_id = if track.track_id.trim().is_empty() {
        format!("{}:{}", track.source, track.source_id)
    } else {
        track.track_id
    };

    let real_track_id = playlist_repo::upsert_track(
        &state.db,
        UpsertTrackRow {
            id: &normalized_id,
            source: &track.source,
            source_id: &track.source_id,
            title: &track.title,
            artists: &track.artists,
            album: &track.album,
            duration_ms: track.duration_ms,
            cover_url: track.cover_url.as_deref(),
            quality_label: &track.quality_label,
            ext: &track.ext,
            now,
        },
    )
    .await?;

    let history_id =
        history_repo::insert_play_history(&state.db, user_id, &real_track_id, safe_played_ms, now)
            .await?;

    Ok(PlayHistoryItem {
        id: history_id,
        track_id: real_track_id,
        source: track.source,
        source_id: track.source_id,
        title: track.title,
        artists: track.artists,
        album: track.album,
        duration_ms: track.duration_ms,
        cover_url: track.cover_url,
        quality_label: track.quality_label,
        ext: track.ext,
        played_ms: safe_played_ms,
        played_at: now,
    })
}

/// 分页查询最近听歌历史（强制限制每页最多 50 条）
pub async fn list_history(
    state: &AppState,
    user_id: &str,
    limit: Option<i64>,
    offset: Option<i64>,
) -> AppResult<Vec<PlayHistoryItem>> {
    let safe_limit = limit.unwrap_or(20).clamp(1, 50);
    let safe_offset = offset.unwrap_or(0).max(0);
    history_repo::list_recent_history(&state.db, user_id, safe_limit, safe_offset).await
}

/// 查询用户近 N 天的听歌统计洞察（默认 30 天，范围 1~365 天）
pub async fn get_stats(
    state: &AppState,
    user_id: &str,
    days: Option<i64>,
) -> AppResult<ListeningStats> {
    let safe_days = days.unwrap_or(30).clamp(1, 365);
    history_repo::get_listening_stats(&state.db, user_id, safe_days).await
}
