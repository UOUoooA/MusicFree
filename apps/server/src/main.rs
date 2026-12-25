// =============================================================================
// MusicFree 独立 Rust 后端服务入口（基于 Axum 异步 Web 框架）
// 职责：
//   1. 加载环境变量与日志系统；
//   2. 初始化数据库（本地 SQLite / 云端 PostgreSQL）与缓存（Redis / Moka 内存）；
//   3. 装配路由、CORS 跨域、Gzip 压缩与 HTTP 请求追踪中间件；
//   4. 监听端口对外提供标准 REST API（未来可直接部署到云服务器）。
// =============================================================================

mod cache;
mod config;
mod db;
mod routes;
mod state;

use std::net::SocketAddr;
use std::time::Instant;

use anyhow::Result;
use axum::Router;
use musicfree_core::MusicEngine;
use tower_http::compression::CompressionLayer;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::cache::CacheService;
use crate::config::AppConfig;
use crate::db::Database;
use crate::state::AppState;

/// `#[tokio::main]` 会启动多线程异步运行时，用于高并发处理网络 IO 与多源搜歌
#[tokio::main]
async fn main() -> Result<()> {
    // 1. 从 .env 与系统环境变量读取运行配置
    let config = AppConfig::from_env();

    // 2. 初始化结构化日志（可通过 RUST_LOG 环境变量动态调整日志级别）
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                "musicfree_server=debug,musicfree_core=debug,tower_http=info".into()
            }),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    // 3. 初始化核心基础设施：数据库 + 缓存 + 四源异步音乐引擎
    let db = Database::connect(&config.database_url).await?;
    let cache =
        CacheService::connect(config.redis_url.as_deref(), config.search_cache_ttl_secs).await;
    let engine = MusicEngine::new();

    // 4. 构造全局共享状态（Axum 会在每个请求中零开销克隆 Arc 句柄传给处理函数）
    let state = AppState {
        config: config.clone(),
        engine,
        db,
        cache,
        started_at: Instant::now(),
    };

    // 5. 配置跨域策略（开发阶段允许桌面端/浏览器跨域调用，上生产可收紧为指定域名）
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    // 6. 装配统一路由树与中间件（所有接口统一挂在 /api/v1 版本前缀下）
    let app = Router::new()
        .nest("/api/v1", routes::api_router())
        .layer(CompressionLayer::new()) // 响应体自动 Gzip 压缩，节省带宽
        .layer(TraceLayer::new_for_http()) // 自动记录每条请求的耗时与状态码
        .layer(cors)
        .with_state(state);

    // 7. 绑定 TCP 地址并启动 HTTP 服务
    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    tracing::info!(
        addr = %addr,
        db = state_db_hint(&config.database_url),
        "MusicFree Rust 后端服务已启动"
    );

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

/// 仅用于启动日志中快速展示当前使用的数据库类型
fn state_db_hint(url: &str) -> &'static str {
    if url.starts_with("postgres") {
        "postgres"
    } else {
        "sqlite"
    }
}
