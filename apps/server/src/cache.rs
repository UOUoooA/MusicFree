// =============================================================================
// 缓存抽象层（Redis 分布式缓存 + Moka 进程内内存缓存）
// 设计思路：
//   - 云端部署开启 Redis 时，读写同步到 Redis（多实例共享缓存，支持 TTL 过期）；
//   - 本地开发没启动 Redis 时，自动平滑降级为 Moka 高性能异步内存缓存，不阻塞开发。
// =============================================================================

use std::time::Duration;

use moka::future::Cache;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

#[derive(Clone)]
pub struct CacheService {
    /// Redis 异步连接管理器（内置自动断线重连），未启用时为 None
    redis: Option<ConnectionManager>,
    /// 本地内存缓存（即使接了 Redis 也同时作为进程内一级热缓存 / 故障兜底）
    memory: Cache<String, String>,
    /// 默认过期时间
    default_ttl: Duration,
}

impl CacheService {
    /// 初始化缓存服务：尝试连接 Redis，失败则记录警告并优雅降级
    pub async fn connect(redis_url: Option<&str>, ttl_secs: u64) -> Self {
        let memory = Cache::builder()
            .max_capacity(2048) // 最多缓存 2048 条记录，防止内存无限增长
            .time_to_live(Duration::from_secs(ttl_secs))
            .build();

        let mut redis_mgr = None;
        if let Some(url) = redis_url {
            match redis::Client::open(url) {
                Ok(client) => match ConnectionManager::new(client).await {
                    Ok(mgr) => {
                        tracing::info!(url = url, "Redis 缓存已连接");
                        redis_mgr = Some(mgr);
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "Redis 连接失败，自动降级为 Moka 内存缓存");
                    }
                },
                Err(e) => {
                    tracing::warn!(error = %e, "Redis URL 无效，自动降级为 Moka 内存缓存");
                }
            }
        } else {
            tracing::info!("未配置 REDIS_URL，使用 Moka 高性能内存缓存");
        }

        Self {
            redis: redis_mgr,
            memory,
            default_ttl: Duration::from_secs(ttl_secs),
        }
    }

    /// 返回当前激活的缓存后端名称，用于 /api/v1/health 监控面板展示
    pub fn backend_name(&self) -> &'static str {
        if self.redis.is_some() {
            "redis"
        } else {
            "memory(moka)"
        }
    }

    /// 读取缓存：优先查 Redis，未命中或异常时回退查本地 Moka 内存
    pub async fn get(&self, key: &str) -> Option<String> {
        if let Some(mut conn) = self.redis.clone() {
            if let Ok(val) = conn.get::<_, Option<String>>(key).await {
                if val.is_some() {
                    return val;
                }
            }
        }
        self.memory.get(key).await
    }

    /// 写入缓存：同时写入本地内存与 Redis（带 TTL 自动过期）
    pub async fn set(&self, key: &str, value: &str, ttl_secs: Option<u64>) {
        let ttl = ttl_secs.unwrap_or(self.default_ttl.as_secs());
        self.memory.insert(key.to_string(), value.to_string()).await;
        if let Some(mut conn) = self.redis.clone() {
            let _: Result<(), _> = conn.set_ex(key, value, ttl).await;
        }
    }
}
