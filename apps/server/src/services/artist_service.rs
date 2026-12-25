// =============================================================================
// 真实歌手档案与专辑详情服务（artist_service）
// 职责：
//   - 封装歌手搜索、歌手主页（高清写真 + 官方简介 + 热门 50 单曲 + 专辑墙）与单张专辑曲目拉取；
//   - 接入 Redis / Moka 二级缓存（1 小时 TTL），热门歌手二次点开 1ms 秒出，降低上游压力。
// =============================================================================

use musicfree_types::{AlbumDetail, ArtistCard, ArtistDetail};

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// 歌手档案与专辑元数据较稳定，缓存 1 小时
const ARTIST_CACHE_TTL_SECS: u64 = 3600;

/// 搜索真实歌手列表（供搜索页直达歌手卡使用）
pub async fn search_artists(
    state: &AppState,
    query: &str,
    limit: usize,
) -> AppResult<(Vec<ArtistCard>, bool)> {
    let q = query.trim();
    if q.is_empty() {
        return Ok((Vec::new(), false));
    }
    let lim = limit.clamp(1, 12);
    let cache_key = format!("mf:artists:search:v1:{}:{}", lim, q.to_lowercase());

    if let Some(cached) = state.cache.get(&cache_key).await {
        if let Ok(list) = serde_json::from_str::<Vec<ArtistCard>>(&cached) {
            return Ok((list, true));
        }
    }

    let list = state
        .engine
        .search_artists(q, lim)
        .await
        .map_err(|e| AppError::Upstream(format!("歌手检索暂不可用：{e}")))?;

    if let Ok(serialized) = serde_json::to_string(&list) {
        let ttl = if list.is_empty() {
            60
        } else {
            ARTIST_CACHE_TTL_SECS
        };
        state.cache.set(&cache_key, &serialized, Some(ttl)).await;
    }
    Ok((list, false))
}

/// 按歌手 ID 拉取完整歌手主页
pub async fn get_artist_detail(
    state: &AppState,
    artist_id: &str,
) -> AppResult<(ArtistDetail, bool)> {
    let cid = artist_id.trim();
    if cid.is_empty() {
        return Err(AppError::BadRequest("歌手 ID 不能为空".to_string()));
    }
    let cache_key = format!("mf:artist:detail:v1:{cid}");

    if let Some(cached) = state.cache.get(&cache_key).await {
        if let Ok(detail) = serde_json::from_str::<ArtistDetail>(&cached) {
            return Ok((detail, true));
        }
    }

    let detail = state
        .engine
        .fetch_artist_detail(cid)
        .await
        .map_err(|e| AppError::NotFound(format!("未找到该歌手档案：{e}")))?;

    if let Ok(serialized) = serde_json::to_string(&detail) {
        state
            .cache
            .set(&cache_key, &serialized, Some(ARTIST_CACHE_TTL_SECS))
            .await;
    }
    Ok((detail, false))
}

/// 按歌手名称直达完整歌手主页（支持全站点击任意歌手名秒开）
pub async fn get_artist_by_name(state: &AppState, name: &str) -> AppResult<(ArtistDetail, bool)> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err(AppError::BadRequest("歌手名称不能为空".to_string()));
    }
    let cache_key = format!("mf:artist:name:v1:{}", clean.to_lowercase());

    if let Some(cached) = state.cache.get(&cache_key).await {
        if let Ok(detail) = serde_json::from_str::<ArtistDetail>(&cached) {
            return Ok((detail, true));
        }
    }

    let detail = state
        .engine
        .fetch_artist_by_name(clean)
        .await
        .map_err(|e| AppError::NotFound(format!("未找到歌手「{clean}」：{e}")))?;

    if let Ok(serialized) = serde_json::to_string(&detail) {
        state
            .cache
            .set(&cache_key, &serialized, Some(ARTIST_CACHE_TTL_SECS))
            .await;
        // 同步顺手写入按 ID 索引的缓存，双向命中
        let id_key = format!("mf:artist:detail:v1:{}", detail.id);
        state
            .cache
            .set(&id_key, &serialized, Some(ARTIST_CACHE_TTL_SECS))
            .await;
    }
    Ok((detail, false))
}

/// 拉取单张专辑详情与全部真实曲目
pub async fn get_album_detail(state: &AppState, album_id: &str) -> AppResult<(AlbumDetail, bool)> {
    let aid = album_id.trim();
    if aid.is_empty() {
        return Err(AppError::BadRequest("专辑 ID 不能为空".to_string()));
    }
    let cache_key = format!("mf:album:detail:v1:{aid}");

    if let Some(cached) = state.cache.get(&cache_key).await {
        if let Ok(detail) = serde_json::from_str::<AlbumDetail>(&cached) {
            return Ok((detail, true));
        }
    }

    let detail = state
        .engine
        .fetch_album_detail(aid)
        .await
        .map_err(|e| AppError::NotFound(format!("未找到该专辑详情：{e}")))?;

    if let Ok(serialized) = serde_json::to_string(&detail) {
        state
            .cache
            .set(&cache_key, &serialized, Some(ARTIST_CACHE_TTL_SECS))
            .await;
    }
    Ok((detail, false))
}
