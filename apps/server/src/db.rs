// =============================================================================
// 数据库连接池与版本化迁移管理模块（SQLite / PostgreSQL 双驱动）
// 职责：
//   - 根据 DATABASE_URL 自动初始化 SQLite 或 PostgreSQL 异步连接池；
//   - 启动时自动执行版本化迁移脚本（migrations/{sqlite,postgres}/0001_init_core.sql）；
//   - 具体业务表的 SQL 操作全部下沉到 `repositories/` 模块，保持本文件精简单一。
// =============================================================================

use std::path::Path;

use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::{Executor, PgPool, SqlitePool};

const SQLITE_MIGRATION_0001: &str = include_str!("../migrations/sqlite/0001_init_core.sql");
const POSTGRES_MIGRATION_0001: &str = include_str!("../migrations/postgres/0001_init_core.sql");

/// 双引擎数据库连接池（内部基于 Arc 引用计数，Clone 零拷贝）
#[derive(Clone)]
pub enum Database {
    Sqlite(SqlitePool),
    Postgres(PgPool),
}

impl Database {
    /// 建立数据库连接并自动执行初始化迁移
    pub async fn connect(database_url: &str) -> Result<Self> {
        if database_url.starts_with("postgres://") || database_url.starts_with("postgresql://") {
            let pool = PgPool::connect(database_url).await?;
            let db = Self::Postgres(pool);
            db.migrate().await?;
            tracing::info!("PostgreSQL 数据库已连接并完成 0001 核心表迁移");
            Ok(db)
        } else {
            // SQLite 模式：自动创建父目录（内存数据库 sqlite::memory: 除外）
            if let Some(path_part) = database_url.strip_prefix("sqlite://") {
                let clean = path_part.split('?').next().unwrap_or(path_part);
                if clean != ":memory:" {
                    if let Some(parent) = Path::new(clean).parent() {
                        if !parent.as_os_str().is_empty() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                    }
                }
            }
            let pool = SqlitePool::connect(database_url).await?;
            // SQLite 默认不强制外键约束，此处显式开启外键完整性检查
            sqlx::query("PRAGMA foreign_keys = ON;")
                .execute(&pool)
                .await?;
            let db = Self::Sqlite(pool);
            db.migrate().await?;
            tracing::info!(
                url = database_url,
                "SQLite 数据库已连接并完成 0001 核心表迁移"
            );
            Ok(db)
        }
    }

    /// 返回当前驱动名，供 /api/v1/health 接口展示
    pub fn driver_name(&self) -> &'static str {
        match self {
            Self::Sqlite(_) => "sqlite",
            Self::Postgres(_) => "postgres",
        }
    }

    /// 执行对应方言的幂等迁移脚本（支持按分号拆条在双驱动上稳定执行）
    async fn migrate(&self) -> Result<()> {
        match self {
            Self::Sqlite(pool) => {
                pool.execute(SQLITE_MIGRATION_0001).await?;
            }
            Self::Postgres(pool) => {
                pool.execute(POSTGRES_MIGRATION_0001).await?;
            }
        }
        Ok(())
    }
}

/// 辅助函数：将 SQLite 中存储的 RFC3339 时间字符串安全解析为 UTC 时间戳
pub fn parse_rfc3339_utc(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}
