// =============================================================================
// 歌单与收藏业务编排服务（PlaylistService）
// 核心规则：
//   1. 用户收藏/加歌时，先按需把外部音源曲目元信息 UPSERT 到 `tracks` 快照表；
//   2. 严格校验歌单归属权（`owner_id == current_user_id`），彻底杜绝水平越权；
//   3. 系统默认「我喜欢」歌单不允许被删除；
//   4. 兼容未登录游客访问旧 `/api/v1/favorites` 接口，实现前后端零破坏平滑升级。
// =============================================================================

use chrono::Utc;
use musicfree_types::{FavoriteRecord, PlaylistSummary};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::repositories::playlist_repo::{self, NewPlaylistRow, UpsertTrackRow};
use crate::state::AppState;

/// 添加曲目到歌单/收藏的通用输入
pub struct TrackSnapshotInput {
    pub track_id: String,
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artists: String,
    pub album: String,
    pub duration_ms: i64,
    pub cover_url: Option<String>,
    pub quality_label: String,
    pub ext: String,
}

/// 确保用户拥有默认「我喜欢」歌单（若历史账号缺少则自动补建）并返回其歌单 ID
pub async fn ensure_favorite_playlist(state: &AppState, user_id: &str) -> AppResult<String> {
    if let Some(pid) = playlist_repo::find_favorite_playlist_id(&state.db, user_id).await? {
        return Ok(pid);
    }
    let pid = Uuid::new_v4().to_string();
    playlist_repo::create_playlist(
        &state.db,
        NewPlaylistRow {
            id: &pid,
            user_id,
            name: "我喜欢的音乐",
            description: "系统默认收藏歌单",
            is_favorite: true,
            is_public: false,
            now: Utc::now(),
        },
    )
    .await?;
    Ok(pid)
}

/// 获取当前用户的所有歌单
pub async fn list_my_playlists(state: &AppState, user_id: &str) -> AppResult<Vec<PlaylistSummary>> {
    ensure_favorite_playlist(state, user_id).await?;
    playlist_repo::list_user_playlists(&state.db, user_id).await
}

/// 新建用户自定义歌单
pub async fn create_user_playlist(
    state: &AppState,
    user_id: &str,
    name: &str,
    description: Option<&str>,
    is_public: bool,
) -> AppResult<PlaylistSummary> {
    let clean_name = name.trim();
    if clean_name.is_empty() || clean_name.len() > 60 {
        return Err(AppError::BadRequest(
            "歌单名称长度需在 1~60 个字符之间".to_string(),
        ));
    }
    let pid = Uuid::new_v4().to_string();
    playlist_repo::create_playlist(
        &state.db,
        NewPlaylistRow {
            id: &pid,
            user_id,
            name: clean_name,
            description: description.unwrap_or("").trim(),
            is_favorite: false,
            is_public,
            now: Utc::now(),
        },
    )
    .await
}

/// 删除自建歌单（校验归属权 + 禁止删除系统默认「我喜欢」歌单）
pub async fn delete_user_playlist(
    state: &AppState,
    user_id: &str,
    playlist_id: &str,
) -> AppResult<bool> {
    let (owner_id, is_favorite, _) = playlist_repo::find_playlist_owner(&state.db, playlist_id)
        .await?
        .ok_or_else(|| AppError::NotFound("歌单不存在".to_string()))?;

    if owner_id != user_id {
        return Err(AppError::Forbidden("无权删除他人创建的歌单".to_string()));
    }
    if is_favorite {
        return Err(AppError::BadRequest(
            "系统默认「我喜欢」歌单不支持删除".to_string(),
        ));
    }
    playlist_repo::delete_playlist(&state.db, playlist_id).await
}

/// 查看歌单内曲目（私密歌单仅创建者可见，公开歌单允许查看）
pub async fn get_playlist_tracks(
    state: &AppState,
    requester_user_id: &str,
    playlist_id: &str,
) -> AppResult<Vec<FavoriteRecord>> {
    let (owner_id, _, is_public) = playlist_repo::find_playlist_owner(&state.db, playlist_id)
        .await?
        .ok_or_else(|| AppError::NotFound("歌单不存在".to_string()))?;

    if owner_id != requester_user_id && !is_public {
        return Err(AppError::Forbidden(
            "该歌单为私密歌单，无权访问".to_string(),
        ));
    }
    playlist_repo::list_playlist_tracks(&state.db, playlist_id).await
}

/// 往指定歌单添加一首歌：先按需 UPSERT 曲目快照到 tracks 表，再写入 playlist_tracks 关联
pub async fn add_track_to_user_playlist(
    state: &AppState,
    user_id: &str,
    playlist_id: &str,
    input: TrackSnapshotInput,
) -> AppResult<FavoriteRecord> {
    let (owner_id, _, _) = playlist_repo::find_playlist_owner(&state.db, playlist_id)
        .await?
        .ok_or_else(|| AppError::NotFound("歌单不存在".to_string()))?;

    if owner_id != user_id {
        return Err(AppError::Forbidden("无权向他人歌单添加曲目".to_string()));
    }

    let now = Utc::now();
    // 统一使用 "{source}:{source_id}" 作为 tracks 主键，天然与前端保持一致
    let normalized_id = if input.track_id.trim().is_empty() {
        format!("{}:{}", input.source, input.source_id)
    } else {
        input.track_id
    };

    let real_track_id = playlist_repo::upsert_track(
        &state.db,
        UpsertTrackRow {
            id: &normalized_id,
            source: &input.source,
            source_id: &input.source_id,
            title: &input.title,
            artists: &input.artists,
            album: &input.album,
            duration_ms: input.duration_ms,
            cover_url: input.cover_url.as_deref(),
            quality_label: &input.quality_label,
            ext: &input.ext,
            now,
        },
    )
    .await?;

    playlist_repo::add_track_to_playlist(&state.db, playlist_id, &real_track_id, now).await?;

    Ok(FavoriteRecord {
        track_id: real_track_id,
        source: input.source,
        source_id: input.source_id,
        title: input.title,
        artists: input.artists,
        album: input.album,
        duration_ms: input.duration_ms,
        cover_url: input.cover_url,
        quality_label: input.quality_label,
        ext: input.ext,
        created_at: now,
    })
}

/// 从指定歌单移除一首歌（校验歌单归属）
pub async fn remove_track_from_user_playlist(
    state: &AppState,
    user_id: &str,
    playlist_id: &str,
    track_id: &str,
) -> AppResult<bool> {
    let (owner_id, _, _) = playlist_repo::find_playlist_owner(&state.db, playlist_id)
        .await?
        .ok_or_else(|| AppError::NotFound("歌单不存在".to_string()))?;

    if owner_id != user_id {
        return Err(AppError::Forbidden("无权编辑他人歌单".to_string()));
    }
    playlist_repo::remove_track_from_playlist(&state.db, playlist_id, track_id).await
}

// =============================================================================
// 面向 /api/v1/favorites 的统一服务（已登录用户自动路由到个人「我喜欢」歌单，游客走本地表）
// =============================================================================

pub async fn list_favorites(
    state: &AppState,
    user_id: Option<&str>,
) -> AppResult<Vec<FavoriteRecord>> {
    if let Some(uid) = user_id {
        let fav_pid = ensure_favorite_playlist(state, uid).await?;
        playlist_repo::list_playlist_tracks(&state.db, &fav_pid).await
    } else {
        playlist_repo::list_guest_favorites(&state.db).await
    }
}

pub async fn add_favorite(
    state: &AppState,
    user_id: Option<&str>,
    input: TrackSnapshotInput,
) -> AppResult<FavoriteRecord> {
    if let Some(uid) = user_id {
        let fav_pid = ensure_favorite_playlist(state, uid).await?;
        add_track_to_user_playlist(state, uid, &fav_pid, input).await
    } else {
        let record = FavoriteRecord {
            track_id: input.track_id,
            source: input.source,
            source_id: input.source_id,
            title: input.title,
            artists: input.artists,
            album: input.album,
            duration_ms: input.duration_ms,
            cover_url: input.cover_url,
            quality_label: input.quality_label,
            ext: input.ext,
            created_at: Utc::now(),
        };
        playlist_repo::upsert_guest_favorite(&state.db, &record).await?;
        Ok(record)
    }
}

pub async fn remove_favorite(
    state: &AppState,
    user_id: Option<&str>,
    track_id: &str,
) -> AppResult<bool> {
    if let Some(uid) = user_id {
        let fav_pid = ensure_favorite_playlist(state, uid).await?;
        playlist_repo::remove_track_from_playlist(&state.db, &fav_pid, track_id).await
    } else {
        playlist_repo::delete_guest_favorite(&state.db, track_id).await
    }
}
