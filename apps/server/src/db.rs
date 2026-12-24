use std::path::Path;

use anyhow::Result;
use chrono::{DateTime, Utc};
use musicfree_types::FavoriteRecord;
use sqlx::{PgPool, Row, SqlitePool};

/// 双引擎数据库封装：本地开发/单机零配置 SQLite，上云无缝切 PostgreSQL
#[derive(Clone)]
pub enum Database {
    Sqlite(SqlitePool),
    Postgres(PgPool),
}

impl Database {
    pub async fn connect(database_url: &str) -> Result<Self> {
        if database_url.starts_with("postgres://") || database_url.starts_with("postgresql://") {
            let pool = PgPool::connect(database_url).await?;
            let db = Self::Postgres(pool);
            db.migrate().await?;
            tracing::info!("PostgreSQL 数据库已连接并完成表结构迁移");
            Ok(db)
        } else {
            // 确保本地 sqlite 目录存在
            if let Some(path_part) = database_url.strip_prefix("sqlite://") {
                let clean = path_part.split('?').next().unwrap_or(path_part);
                if let Some(parent) = Path::new(clean).parent() {
                    if !parent.as_os_str().is_empty() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                }
            }
            let pool = SqlitePool::connect(database_url).await?;
            let db = Self::Sqlite(pool);
            db.migrate().await?;
            tracing::info!(url = database_url, "SQLite 数据库已连接并完成表结构迁移");
            Ok(db)
        }
    }

    pub fn driver_name(&self) -> &'static str {
        match self {
            Self::Sqlite(_) => "sqlite",
            Self::Postgres(_) => "postgres",
        }
    }

    async fn migrate(&self) -> Result<()> {
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    r#"
                    CREATE TABLE IF NOT EXISTS favorites (
                        track_id TEXT PRIMARY KEY,
                        source TEXT NOT NULL,
                        source_id TEXT NOT NULL,
                        title TEXT NOT NULL,
                        artists TEXT NOT NULL,
                        album TEXT NOT NULL DEFAULT '',
                        duration_ms INTEGER NOT NULL DEFAULT 0,
                        cover_url TEXT,
                        quality_label TEXT NOT NULL DEFAULT '标准',
                        ext TEXT NOT NULL DEFAULT 'mp3',
                        created_at TEXT NOT NULL
                    );
                    "#,
                )
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    r#"
                    CREATE TABLE IF NOT EXISTS favorites (
                        track_id TEXT PRIMARY KEY,
                        source TEXT NOT NULL,
                        source_id TEXT NOT NULL,
                        title TEXT NOT NULL,
                        artists TEXT NOT NULL,
                        album TEXT NOT NULL DEFAULT '',
                        duration_ms BIGINT NOT NULL DEFAULT 0,
                        cover_url TEXT,
                        quality_label TEXT NOT NULL DEFAULT '标准',
                        ext TEXT NOT NULL DEFAULT 'mp3',
                        created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
                    );
                    "#,
                )
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn list_favorites(&self) -> Result<Vec<FavoriteRecord>> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT track_id, source, source_id, title, artists, album, duration_ms, cover_url, quality_label, ext, created_at FROM favorites ORDER BY created_at DESC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let ts_str: String = r.get("created_at");
                        let created_at = DateTime::parse_from_rfc3339(&ts_str)
                            .map(|dt| dt.with_timezone(&Utc))
                            .unwrap_or_else(|_| Utc::now());
                        FavoriteRecord {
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
                            created_at,
                        }
                    })
                    .collect())
            }
            Self::Postgres(pool) => {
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

    pub async fn upsert_favorite(&self, rec: &FavoriteRecord) -> Result<()> {
        match self {
            Self::Sqlite(pool) => {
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
            Self::Postgres(pool) => {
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

    pub async fn delete_favorite(&self, track_id: &str) -> Result<bool> {
        let affected = match self {
            Self::Sqlite(pool) => {
                sqlx::query("DELETE FROM favorites WHERE track_id = ?1")
                    .bind(track_id)
                    .execute(pool)
                    .await?
                    .rows_affected()
            }
            Self::Postgres(pool) => {
                sqlx::query("DELETE FROM favorites WHERE track_id = $1")
                    .bind(track_id)
                    .execute(pool)
                    .await?
                    .rows_affected()
            }
        };
        Ok(affected > 0)
    }
}
