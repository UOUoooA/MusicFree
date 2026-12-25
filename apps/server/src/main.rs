// =============================================================================
// MusicFree 独立 Rust 后端可执行入口（main.rs）
// 职责：
//   1. 加载配置与结构化日志，并检查生产安全基线（如默认 JWT 密钥告警）；
//   2. 初始化数据库（SQLite / PostgreSQL）、缓存（Redis / Moka）与多源引擎；
//   3. 监听端口对外提供 HTTP 服务，并支持 Ctrl+C 优雅停机（Graceful Shutdown）。
// =============================================================================

use std::net::SocketAddr;
use std::time::Instant;

use anyhow::Result;
use musicfree_core::MusicEngine;
use musicfree_server::{
    build_app,
    cache::CacheService,
    config::{AppConfig, DEV_DEFAULT_JWT_SECRET},
    db::Database,
    state::AppState,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<()> {
    // 1. 加载 .env 与系统环境变量
    let config = AppConfig::from_env();

    // 2. 初始化结构化 tracing 日志
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                "musicfree_server=debug,musicfree_core=debug,tower_http=info".into()
            }),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    // 安全提醒：若检测到仍在使用默认开发密钥，在日志中明确告警
    if config.jwt_secret == DEV_DEFAULT_JWT_SECRET {
        tracing::warn!(
            "当前使用默认开发 JWT_SECRET，部署到云服务器前请务必在 .env 中更换为高强度随机密钥"
        );
    }

    // 3. 初始化基础设施层
    let db = Database::connect(&config.database_url).await?;
    let cache =
        CacheService::connect(config.redis_url.as_deref(), config.search_cache_ttl_secs).await;
    let engine = MusicEngine::new();

    let state = AppState {
        config: config.clone(),
        engine,
        db,
        cache,
        started_at: Instant::now(),
    };

    // 4. 装配完整路由与中间件
    let app = build_app(state);

    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    tracing::info!(
        addr = %addr,
        db = state_db_hint(&config.database_url),
        "MusicFree Rust 后端服务已启动（Phase 1：四层架构 + 双 Token 鉴权 + 7 表模型）"
    );

    // 5. 绑定端口并启用优雅停机（收到 Ctrl+C 后等待在途请求安全结束再退出）
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("MusicFree 后端服务已优雅停止");
    Ok(())
}

/// 监听系统停机信号（Ctrl+C）
async fn shutdown_signal() {
    if let Err(err) = tokio::signal::ctrl_c().await {
        tracing::error!(error = %err, "监听 Ctrl+C 停机信号失败");
    }
    tracing::info!("收到停机信号，正在等待在途请求完成...");
}

fn state_db_hint(url: &str) -> &'static str {
    if url.starts_with("postgres") {
        "postgres"
    } else {
        "sqlite"
    }
}
