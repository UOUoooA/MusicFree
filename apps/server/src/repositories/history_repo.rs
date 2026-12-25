// =============================================================================
// 播放历史数据访问层（play_histories）
// 职责：
//   - 写入单次播放流水；
//   - 联表 tracks 分页查询用户最近播放记录；
//   - 聚合计算近 N 天的听歌统计（总次数、总时长、Top 曲目、Top 歌手）。
// 严格遵守 SQL 规范：零 SELECT *、全参数绑定、SQLite 与 PostgreSQL 双驱动兼容。
// =============================================================================

use chrono::{DateTime, Duration, Utc};
use musicfree_types::{ListeningStats, PlayHistoryItem, TopArtistStat, TopTrackStat};
use sqlx::Row;

use crate::db::{parse_rfc3339_utc, Database};
use crate::error::AppResult;

/// 写入一条播放历史记录，返回自增主键 ID
pub async fn insert_play_history(
    db: &Database,
    user_id: &str,
    track_id: &str,
    played_ms: i64,
    now: DateTime<Utc>,
) -> AppResult<i64> {
    let id = match db {
        Database::Sqlite(pool) => {
            let res = sqlx::query(
                r#"
                INSERT INTO play_histories (user_id, track_id, played_ms, played_at)
                VALUES (?1, ?2, ?3, ?4)
                "#,
            )
            .bind(user_id)
            .bind(track_id)
            .bind(played_ms)
            .bind(now.to_rfc3339())
            .execute(pool)
            .await?;
            res.last_insert_rowid()
        }
        Database::Postgres(pool) => {
            sqlx::query_scalar(
                r#"
                INSERT INTO play_histories (user_id, track_id, played_ms, played_at)
                VALUES ($1, $2, $3, $4)
                RETURNING id
                "#,
            )
            .bind(user_id)
            .bind(track_id)
            .bind(played_ms)
            .bind(now)
            .fetch_one(pool)
            .await?
        }
    };
    Ok(id)
}

/// 分页查询用户最近播放历史（按 played_at 倒序，联表 tracks 补全曲目元信息）
pub async fn list_recent_history(
    db: &Database,
    user_id: &str,
    limit: i64,
    offset: i64,
) -> AppResult<Vec<PlayHistoryItem>> {
    match db {
        Database::Sqlite(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT h.id, h.track_id, t.source, t.source_id, t.title, t.artists, t.album,
                       t.duration_ms, t.cover_url, t.quality_label, t.ext, h.played_ms, h.played_at
                FROM play_histories h
                INNER JOIN tracks t ON h.track_id = t.id
                WHERE h.user_id = ?1
                ORDER BY h.played_at DESC, h.id DESC
                LIMIT ?2 OFFSET ?3
                "#,
            )
            .bind(user_id)
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| PlayHistoryItem {
                    id: r.get("id"),
                    track_id: r.get("track_id"),
                    source: r.get("source"),
                    source_id: r.get("source_id"),
                    title: r.get("title"),
                    artists: r.get("artists"),
                    album: r.get("album"),
                    duration_ms: r.get("duration_ms"),
                    cover_url: r.get("cover_url"),
                    quality_label: r.get("quality_label"),
                    ext: r.get("ext"),
                    played_ms: r.get("played_ms"),
                    played_at: parse_rfc3339_utc(&r.get::<String, _>("played_at")),
                })
                .collect())
        }
        Database::Postgres(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT h.id, h.track_id, t.source, t.source_id, t.title, t.artists, t.album,
                       t.duration_ms, t.cover_url, t.quality_label, t.ext, h.played_ms, h.played_at
                FROM play_histories h
                INNER JOIN tracks t ON h.track_id = t.id
                WHERE h.user_id = $1
                ORDER BY h.played_at DESC, h.id DESC
                LIMIT $2 OFFSET $3
                "#,
            )
            .bind(user_id)
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| PlayHistoryItem {
                    id: r.get("id"),
                    track_id: r.get("track_id"),
                    source: r.get("source"),
                    source_id: r.get("source_id"),
                    title: r.get("title"),
                    artists: r.get("artists"),
                    album: r.get("album"),
                    duration_ms: r.get("duration_ms"),
                    cover_url: r.get("cover_url"),
                    quality_label: r.get("quality_label"),
                    ext: r.get("ext"),
                    played_ms: r.get("played_ms"),
                    played_at: r.get("played_at"),
                })
                .collect())
        }
    }
}

/// 聚合统计近 N 天内的听歌洞察（总次数、去重曲目数、总收听时长、Top 5 单曲与 Top 5 歌手）
pub async fn get_listening_stats(
    db: &Database,
    user_id: &str,
    window_days: i64,
) -> AppResult<ListeningStats> {
    let since = Utc::now() - Duration::days(window_days);

    match db {
        Database::Sqlite(pool) => {
            let since_str = since.to_rfc3339();

            let summary = sqlx::query(
                r#"
                SELECT COUNT(1) AS total_plays,
                       COUNT(DISTINCT track_id) AS unique_tracks,
                       COALESCE(SUM(played_ms), 0) AS total_played_ms
                FROM play_histories
                WHERE user_id = ?1 AND played_at >= ?2
                "#,
            )
            .bind(user_id)
            .bind(&since_str)
            .fetch_one(pool)
            .await?;

            let top_track_rows = sqlx::query(
                r#"
                SELECT h.track_id, t.title, t.artists, t.cover_url,
                       COUNT(1) AS play_count,
                       COALESCE(SUM(h.played_ms), 0) AS total_played_ms
                FROM play_histories h
                INNER JOIN tracks t ON h.track_id = t.id
                WHERE h.user_id = ?1 AND h.played_at >= ?2
                GROUP BY h.track_id, t.title, t.artists, t.cover_url
                ORDER BY play_count DESC, total_played_ms DESC
                LIMIT 5
                "#,
            )
            .bind(user_id)
            .bind(&since_str)
            .fetch_all(pool)
            .await?;

            let top_artist_rows = sqlx::query(
                r#"
                SELECT t.artists AS artist, COUNT(1) AS play_count
                FROM play_histories h
                INNER JOIN tracks t ON h.track_id = t.id
                WHERE h.user_id = ?1 AND h.played_at >= ?2
                GROUP BY t.artists
                ORDER BY play_count DESC
                LIMIT 5
                "#,
            )
            .bind(user_id)
            .bind(&since_str)
            .fetch_all(pool)
            .await?;

            Ok(ListeningStats {
                window_days,
                total_plays: summary.get("total_plays"),
                unique_tracks: summary.get("unique_tracks"),
                total_played_ms: summary.get("total_played_ms"),
                top_tracks: top_track_rows
                    .into_iter()
                    .map(|r| TopTrackStat {
                        track_id: r.get("track_id"),
                        title: r.get("title"),
                        artists: r.get("artists"),
                        cover_url: r.get("cover_url"),
                        play_count: r.get("play_count"),
                        total_played_ms: r.get("total_played_ms"),
                    })
                    .collect(),
                top_artists: top_artist_rows
                    .into_iter()
                    .map(|r| TopArtistStat {
                        artist: r.get("artist"),
                        play_count: r.get("play_count"),
                    })
                    .collect(),
            })
        }
        Database::Postgres(pool) => {
            let summary = sqlx::query(
                r#"
                SELECT COUNT(1) AS total_plays,
                       COUNT(DISTINCT track_id) AS unique_tracks,
                       COALESCE(SUM(played_ms), 0)::BIGINT AS total_played_ms
                FROM play_histories
                WHERE user_id = $1 AND played_at >= $2
                "#,
            )
            .bind(user_id)
            .bind(since)
            .fetch_one(pool)
            .await?;

            let top_track_rows = sqlx::query(
                r#"
                SELECT h.track_id, t.title, t.artists, t.cover_url,
                       COUNT(1) AS play_count,
                       COALESCE(SUM(h.played_ms), 0)::BIGINT AS total_played_ms
                FROM play_histories h
                INNER JOIN tracks t ON h.track_id = t.id
                WHERE h.user_id = $1 AND h.played_at >= $2
                GROUP BY h.track_id, t.title, t.artists, t.cover_url
                ORDER BY play_count DESC, total_played_ms DESC
                LIMIT 5
                "#,
            )
            .bind(user_id)
            .bind(since)
            .fetch_all(pool)
            .await?;

            let top_artist_rows = sqlx::query(
                r#"
                SELECT t.artists AS artist, COUNT(1) AS play_count
                FROM play_histories h
                INNER JOIN tracks t ON h.track_id = t.id
                WHERE h.user_id = $1 AND h.played_at >= $2
                GROUP BY t.artists
                ORDER BY play_count DESC
                LIMIT 5
                "#,
            )
            .bind(user_id)
            .bind(since)
            .fetch_all(pool)
            .await?;

            Ok(ListeningStats {
                window_days,
                total_plays: summary.get("total_plays"),
                unique_tracks: summary.get("unique_tracks"),
                total_played_ms: summary.get("total_played_ms"),
                top_tracks: top_track_rows
                    .into_iter()
                    .map(|r| TopTrackStat {
                        track_id: r.get("track_id"),
                        title: r.get("title"),
                        artists: r.get("artists"),
                        cover_url: r.get("cover_url"),
                        play_count: r.get("play_count"),
                        total_played_ms: r.get("total_played_ms"),
                    })
                    .collect(),
                top_artists: top_artist_rows
                    .into_iter()
                    .map(|r| TopArtistStat {
                        artist: r.get("artist"),
                        play_count: r.get("play_count"),
                    })
                    .collect(),
            })
        }
    }
}
