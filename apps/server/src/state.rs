// =============================================================================
// 全局共享应用状态（依赖注入容器）
// Axum 路由处理函数通过 `State(state): State<AppState>` 即可获取配置、数据库、缓存与音乐引擎。
// =============================================================================

use std::time::Instant;

use musicfree_core::MusicEngine;

use crate::cache::CacheService;
use crate::config::AppConfig;
use crate::db::Database;

/// 所有字段内部均基于 Arc 实现线程安全共享，Clone 只增加引用计数，无拷贝开销
#[derive(Clone)]
pub struct AppState {
    /// 全局环境变量配置
    pub config: AppConfig,
    /// 四音源并发搜索与解析引擎
    pub engine: MusicEngine,
    /// SQLite / PostgreSQL 双驱动数据库连接池
    pub db: Database,
    /// Redis / Moka 双级缓存服务
    pub cache: CacheService,
    /// 服务启动时刻，用于计算运行时间（uptime）
    pub started_at: Instant,
}
