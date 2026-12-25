// =============================================================================
// 曲目快照与歌单数据访问层（tracks / playlists / playlist_tracks / 兼容 favorites）
// 核心设计：
//   1. `upsert_track` 实现外部歌源曲目的“按需懒写入”，避免全网爬库也消除重复冗余；
//   2. 歌单支持统一管理「我喜欢」(is_favorite = true) 与用户自建歌单，严格按 user_id 隔离。
// =============================================================================

use chrono::{DateTime, Utc};
use musicfree_types::{FavoriteRecord, PlaylistSummary};
use sqlx::Row;

use crate::db::{parse_rfc3339_utc, Database};
use crate::error::AppResult;

/// 写入 tracks 元数据快照的入参结构
pub struct UpsertTrackRow<'a> {
    pub id: &'a str,
    pub source: &'a str,
    pub source_id: &'a str,
    pub title: &'a str,
    pub artists: &'a str,
    pub album: &'a str,
    pub duration_ms: i64,
    pub cover_url: Option<&'a str>,
    pub quality_label: &'a str,
    pub ext: &'a str,
    pub now: DateTime<Utc>,
}

/// 按需懒写入/更新曲目元数据快照（以 `(source, source_id)` 唯一，绝不存过期直链）
pub async fn upsert_track(db: &Database, row: UpsertTrackRow<'_>) -> AppResult<String> {
    match db {
        Database::Sqlite(pool) => {
            sqlx::query(
                r#"
                INSERT INTO tracks (id, source, source_id, title, artists, album, duration_ms, cover_url, quality_label, ext, updated_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                ON CONFLICT(source, source_id) DO UPDATE SET
                    title = excluded.title,
                    artists = excluded.artists,
                    album = excluded.album,
                    duration_ms = CASE WHEN excluded.duration_ms > 0 THEN excluded.duration_ms ELSE tracks.duration_ms END,
                    cover_url = COALESCE(excluded.cover_url, tracks.cover_url),
                    quality_label = excluded.quality_label,
                    ext = excluded.ext,
                    updated_at = excluded.updated_at
                "#,
            )
            .bind(row.id)
            .bind(row.source)
            .bind(row.source_id)
            .bind(row.title)
            .bind(row.artists)
            .bind(row.album)
            .bind(row.duration_ms)
            .bind(row.cover_url)
            .bind(row.quality_label)
            .bind(row.ext)
            .bind(row.now.to_rfc3339())
            .execute(pool)
            .await?;

            // 查询真实落库主键（兼容首次写入与冲突更新两种情况）
            let real_id: String =
                sqlx::query_scalar("SELECT id FROM tracks WHERE source = ?1 AND source_id = ?2")
                    .bind(row.source)
                    .bind(row.source_id)
                    .fetch_one(pool)
                    .await?;
            Ok(real_id)
        }
        Database::Postgres(pool) => {
            let real_id: String = sqlx::query_scalar(
                r#"
                INSERT INTO tracks (id, source, source_id, title, artists, album, duration_ms, cover_url, quality_label, ext, updated_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                ON CONFLICT(source, source_id) DO UPDATE SET
                    title = EXCLUDED.title,
                    artists = EXCLUDED.artists,
                    album = EXCLUDED.album,
                    duration_ms = CASE WHEN EXCLUDED.duration_ms > 0 THEN EXCLUDED.duration_ms ELSE tracks.duration_ms END,
                    cover_url = COALESCE(EXCLUDED.cover_url, tracks.cover_url),
                    quality_label = EXCLUDED.quality_label,
                    ext = EXCLUDED.ext,
                    updated_at = EXCLUDED.updated_at
                RETURNING id
                "#,
            )
            .bind(row.id)
            .bind(row.source)
            .bind(row.source_id)
            .bind(row.title)
            .bind(row.artists)
            .bind(row.album)
            .bind(row.duration_ms)
            .bind(row.cover_url)
            .bind(row.quality_label)
            .bind(row.ext)
            .bind(row.now)
            .fetch_one(pool)
            .await?;
            Ok(real_id)
        }
    }
}

/// 创建歌单入参结构体（避免函数参数过多触发 clippy::too_many_arguments）
pub struct NewPlaylistRow<'a> {
    pub id: &'a str,
    pub user_id: &'a str,
    pub name: &'a str,
    pub description: &'a str,
    pub is_favorite: bool,
    pub is_public: bool,
    pub now: DateTime<Utc>,
}

/// 创建歌单（注册时自动创建默认「我喜欢」歌单，平时用于自建歌单）
pub async fn create_playlist(db: &Database, row: NewPlaylistRow<'_>) -> AppResult<PlaylistSummary> {
    match db {
        Database::Sqlite(pool) => {
            let now_str = row.now.to_rfc3339();
            sqlx::query(
                r#"
                INSERT INTO playlists (id, user_id, name, description, cover_url, is_favorite, is_public, created_at, updated_at)
                VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7, ?7)
                "#,
            )
            .bind(row.id)
            .bind(row.user_id)
            .bind(row.name)
            .bind(row.description)
            .bind(i32::from(row.is_favorite))
            .bind(i32::from(row.is_public))
            .bind(&now_str)
            .execute(pool)
            .await?;
        }
        Database::Postgres(pool) => {
            sqlx::query(
                r#"
                INSERT INTO playlists (id, user_id, name, description, cover_url, is_favorite, is_public, created_at, updated_at)
                VALUES ($1, $2, $3, $4, NULL, $5, $6, $7, $7)
                "#,
            )
            .bind(row.id)
            .bind(row.user_id)
            .bind(row.name)
            .bind(row.description)
            .bind(row.is_favorite)
            .bind(row.is_public)
            .bind(row.now)
            .execute(pool)
            .await?;
        }
    }

    Ok(PlaylistSummary {
        id: row.id.to_string(),
        user_id: row.user_id.to_string(),
        name: row.name.to_string(),
        description: row.description.to_string(),
        cover_url: None,
        is_favorite: row.is_favorite,
        is_public: row.is_public,
        track_count: 0,
        created_at: row.now,
    })
}

/// 查询某用户的全部歌单（默认「我喜欢」排首位，同时聚合每个歌单内的曲目数）
pub async fn list_user_playlists(db: &Database, user_id: &str) -> AppResult<Vec<PlaylistSummary>> {
    match db {
        Database::Sqlite(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT p.id, p.user_id, p.name, p.description, p.cover_url, p.is_favorite, p.is_public, p.created_at,
                       COUNT(pt.track_id) AS track_count
                FROM playlists p
                LEFT JOIN playlist_tracks pt ON p.id = pt.playlist_id
                WHERE p.user_id = ?1
                GROUP BY p.id
                ORDER BY p.is_favorite DESC, p.created_at DESC
                "#,
            )
            .bind(user_id)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| PlaylistSummary {
                    id: r.get("id"),
                    user_id: r.get("user_id"),
                    name: r.get("name"),
                    description: r.get("description"),
                    cover_url: r.get("cover_url"),
                    is_favorite: r.get::<i64, _>("is_favorite") != 0,
                    is_public: r.get::<i64, _>("is_public") != 0,
                    track_count: r.get("track_count"),
                    created_at: parse_rfc3339_utc(&r.get::<String, _>("created_at")),
                })
                .collect())
        }
        Database::Postgres(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT p.id, p.user_id, p.name, p.description, p.cover_url, p.is_favorite, p.is_public, p.created_at,
                       COUNT(pt.track_id) AS track_count
                FROM playlists p
                LEFT JOIN playlist_tracks pt ON p.id = pt.playlist_id
                WHERE p.user_id = $1
                GROUP BY p.id
                ORDER BY p.is_favorite DESC, p.created_at DESC
                "#,
            )
            .bind(user_id)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| PlaylistSummary {
                    id: r.get("id"),
                    user_id: r.get("user_id"),
                    name: r.get("name"),
                    description: r.get("description"),
                    cover_url: r.get("cover_url"),
                    is_favorite: r.get("is_favorite"),
                    is_public: r.get("is_public"),
                    track_count: r.get("track_count"),
                    created_at: r.get("created_at"),
                })
                .collect())
        }
    }
}

/// 查找某用户的系统默认「我喜欢」歌单 ID
pub async fn find_favorite_playlist_id(db: &Database, user_id: &str) -> AppResult<Option<String>> {
    let id = match db {
        Database::Sqlite(pool) => {
            sqlx::query_scalar(
                "SELECT id FROM playlists WHERE user_id = ?1 AND is_favorite = 1 LIMIT 1",
            )
            .bind(user_id)
            .fetch_optional(pool)
            .await?
        }
        Database::Postgres(pool) => {
            sqlx::query_scalar(
                "SELECT id FROM playlists WHERE user_id = $1 AND is_favorite = TRUE LIMIT 1",
            )
            .bind(user_id)
            .fetch_optional(pool)
            .await?
        }
    };
    Ok(id)
}

/// 按 ID 查询歌单归属与基本信息（用于权限校验，防止越权修改他人歌单）
pub async fn find_playlist_owner(
    db: &Database,
    playlist_id: &str,
) -> AppResult<Option<(String, bool, bool)>> {
    match db {
        Database::Sqlite(pool) => {
            let row = sqlx::query(
                "SELECT user_id, is_favorite, is_public FROM playlists WHERE id = ?1 LIMIT 1",
            )
            .bind(playlist_id)
            .fetch_optional(pool)
            .await?;
            Ok(row.map(|r| {
                (
                    r.get("user_id"),
                    r.get::<i64, _>("is_favorite") != 0,
                    r.get::<i64, _>("is_public") != 0,
                )
            }))
        }
        Database::Postgres(pool) => {
            let row = sqlx::query(
                "SELECT user_id, is_favorite, is_public FROM playlists WHERE id = $1 LIMIT 1",
            )
            .bind(playlist_id)
            .fetch_optional(pool)
            .await?;
            Ok(row.map(|r| (r.get("user_id"), r.get("is_favorite"), r.get("is_public"))))
        }
    }
}

/// 往歌单添加曲目（幂等：同一首歌重复加入同一歌单不会报错）
pub async fn add_track_to_playlist(
    db: &Database,
    playlist_id: &str,
    track_id: &str,
    now: DateTime<Utc>,
) -> AppResult<()> {
    match db {
        Database::Sqlite(pool) => {
            sqlx::query(
                r#"
                INSERT INTO playlist_tracks (playlist_id, track_id, sort_order, added_at)
                VALUES (?1, ?2, 0, ?3)
                ON CONFLICT(playlist_id, track_id) DO UPDATE SET added_at = excluded.added_at
                "#,
            )
            .bind(playlist_id)
            .bind(track_id)
            .bind(now.to_rfc3339())
            .execute(pool)
            .await?;
        }
        Database::Postgres(pool) => {
            sqlx::query(
                r#"
                INSERT INTO playlist_tracks (playlist_id, track_id, sort_order, added_at)
                VALUES ($1, $2, 0, $3)
                ON CONFLICT(playlist_id, track_id) DO UPDATE SET added_at = EXCLUDED.added_at
                "#,
            )
            .bind(playlist_id)
            .bind(track_id)
            .bind(now)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

/// 从歌单移除指定曲目
pub async fn remove_track_from_playlist(
    db: &Database,
    playlist_id: &str,
    track_id: &str,
) -> AppResult<bool> {
    let affected = match db {
        Database::Sqlite(pool) => {
            sqlx::query("DELETE FROM playlist_tracks WHERE playlist_id = ?1 AND track_id = ?2")
                .bind(playlist_id)
                .bind(track_id)
                .execute(pool)
                .await?
                .rows_affected()
        }
        Database::Postgres(pool) => {
            sqlx::query("DELETE FROM playlist_tracks WHERE playlist_id = $1 AND track_id = $2")
                .bind(playlist_id)
                .bind(track_id)
                .execute(pool)
                .await?
                .rows_affected()
        }
    };
    Ok(affected > 0)
}

/// 联表查询指定歌单内的全部曲目列表（按加入时间倒序）
pub async fn list_playlist_tracks(
    db: &Database,
    playlist_id: &str,
) -> AppResult<Vec<FavoriteRecord>> {
    match db {
        Database::Sqlite(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT t.id AS track_id, t.source, t.source_id, t.title, t.artists, t.album,
                       t.duration_ms, t.cover_url, t.quality_label, t.ext, pt.added_at
                FROM playlist_tracks pt
                INNER JOIN tracks t ON pt.track_id = t.id
                WHERE pt.playlist_id = ?1
                ORDER BY pt.sort_order ASC, pt.added_at DESC
                "#,
            )
            .bind(playlist_id)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| FavoriteRecord {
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
                    created_at: parse_rfc3339_utc(&r.get::<String, _>("added_at")),
                })
                .collect())
        }
        Database::Postgres(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT t.id AS track_id, t.source, t.source_id, t.title, t.artists, t.album,
                       t.duration_ms, t.cover_url, t.quality_label, t.ext, pt.added_at
                FROM playlist_tracks pt
                INNER JOIN tracks t ON pt.track_id = t.id
                WHERE pt.playlist_id = $1
                ORDER BY pt.sort_order ASC, pt.added_at DESC
                "#,
            )
            .bind(playlist_id)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| FavoriteRecord {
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
                    created_at: r.get("added_at"),
                })
                .collect())
        }
    }
}

/// 删除自建歌单（系统默认「我喜欢」歌单在 Service 层已禁止删除）
pub async fn delete_playlist(db: &Database, playlist_id: &str) -> AppResult<bool> {
    let affected = match db {
        Database::Sqlite(pool) => sqlx::query("DELETE FROM playlists WHERE id = ?1")
            .bind(playlist_id)
            .execute(pool)
            .await?
            .rows_affected(),
        Database::Postgres(pool) => sqlx::query("DELETE FROM playlists WHERE id = $1")
            .bind(playlist_id)
            .execute(pool)
            .await?
            .rows_affected(),
    };
    Ok(affected > 0)
}

/// 读取用户全部歌单（含「我喜欢」与所有自建歌单）中近期收藏的曲目摘要，供发现页用户画像引擎使用
/// 返回项元组：(track_id, title, artists, is_favorite_playlist)
pub async fn list_user_library_tracks(
    db: &Database,
    user_id: &str,
    limit: i64,
) -> AppResult<Vec<(String, String, String, bool)>> {
    match db {
        Database::Sqlite(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT t.id AS track_id, t.title, t.artists, p.is_favorite
                FROM playlist_tracks pt
                INNER JOIN playlists p ON pt.playlist_id = p.id
                INNER JOIN tracks t ON pt.track_id = t.id
                WHERE p.user_id = ?1
                ORDER BY pt.added_at DESC
                LIMIT ?2
                "#,
            )
            .bind(user_id)
            .bind(limit)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| {
                    (
                        r.get("track_id"),
                        r.get("title"),
                        r.get("artists"),
                        r.get::<i64, _>("is_favorite") != 0,
                    )
                })
                .collect())
        }
        Database::Postgres(pool) => {
            let rows = sqlx::query(
                r#"
                SELECT t.id AS track_id, t.title, t.artists, p.is_favorite
                FROM playlist_tracks pt
                INNER JOIN playlists p ON pt.playlist_id = p.id
                INNER JOIN tracks t ON pt.track_id = t.id
                WHERE p.user_id = $1
                ORDER BY pt.added_at DESC
                LIMIT $2
                "#,
            )
            .bind(user_id)
            .bind(limit)
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| {
                    (
                        r.get("track_id"),
                        r.get("title"),
                        r.get("artists"),
                        r.get("is_favorite"),
                    )
                })
                .collect())
        }
    }
}

// =============================================================================
// 兼容旧版未登录游客收藏表的薄访问方法（保障现有前端在未登录时零破坏平滑运行）
// =============================================================================

pub async fn list_guest_favorites(db: &Database) -> AppResult<Vec<FavoriteRecord>> {
    match db {
        Database::Sqlite(pool) => {
            let rows = sqlx::query(
                "SELECT track_id, source, source_id, title, artists, album, duration_ms, cover_url, quality_label, ext, created_at FROM favorites ORDER BY created_at DESC",
            )
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| FavoriteRecord {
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
                    created_at: parse_rfc3339_utc(&r.get::<String, _>("created_at")),
                })
                .collect())
        }
        Database::Postgres(pool) => {
            let rows = sqlx::query(
                "SELECT track_id, source, source_id, title, artists, album, duration_ms, cover_url, quality_label, ext, created_at FROM favorites ORDER BY created_at DESC",
            )
            .fetch_all(pool)
            .await?;
            Ok(rows
                .into_iter()
                .map(|r| FavoriteRecord {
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
                    created_at: r.get("created_at"),
                })
                .collect())
        }
    }
}

pub async fn upsert_guest_favorite(db: &Database, rec: &FavoriteRecord) -> AppResult<()> {
    match db {
        Database::Sqlite(pool) => {
            sqlx::query(
                r#"
                INSERT INTO favorites (track_id, source, source_id, title, artists, album, duration_ms, cover_url, quality_label, ext, created_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                ON CONFLICT(track_id) DO UPDATE SET
                    title = excluded.title,
                    artists = excluded.artists,
                    album = excluded.album,
                    cover_url = excluded.cover_url,
                    quality_label = excluded.quality_label,
                    ext = excluded.ext
                "#,
            )
            .bind(&rec.track_id)
            .bind(&rec.source)
            .bind(&rec.source_id)
            .bind(&rec.title)
            .bind(&rec.artists)
            .bind(&rec.album)
            .bind(rec.duration_ms)
            .bind(&rec.cover_url)
            .bind(&rec.quality_label)
            .bind(&rec.ext)
            .bind(rec.created_at.to_rfc3339())
            .execute(pool)
            .await?;
        }
        Database::Postgres(pool) => {
            sqlx::query(
                r#"
                INSERT INTO favorites (track_id, source, source_id, title, artists, album, duration_ms, cover_url, quality_label, ext, created_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                ON CONFLICT(track_id) DO UPDATE SET
                    title = EXCLUDED.title,
                    artists = EXCLUDED.artists,
                    album = EXCLUDED.album,
                    cover_url = EXCLUDED.cover_url,
                    quality_label = EXCLUDED.quality_label,
                    ext = EXCLUDED.ext
                "#,
            )
            .bind(&rec.track_id)
            .bind(&rec.source)
            .bind(&rec.source_id)
            .bind(&rec.title)
            .bind(&rec.artists)
            .bind(&rec.album)
            .bind(rec.duration_ms)
            .bind(&rec.cover_url)
            .bind(&rec.quality_label)
            .bind(&rec.ext)
            .bind(rec.created_at)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

pub async fn delete_guest_favorite(db: &Database, track_id: &str) -> AppResult<bool> {
    let affected = match db {
        Database::Sqlite(pool) => sqlx::query("DELETE FROM favorites WHERE track_id = ?1")
            .bind(track_id)
            .execute(pool)
            .await?
            .rows_affected(),
        Database::Postgres(pool) => sqlx::query("DELETE FROM favorites WHERE track_id = $1")
            .bind(track_id)
            .execute(pool)
            .await?
            .rows_affected(),
    };
    Ok(affected > 0)
}
