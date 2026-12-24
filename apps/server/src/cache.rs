use std::time::Duration;

use moka::future::Cache;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

/// 双模缓存服务：优先 Redis，未配置或不可达时平滑降级为 Moka 内存缓存
#[derive(Clone)]
pub struct CacheService {
    redis: Option<ConnectionManager>,
    memory: Cache<String, String>,
    default_ttl: Duration,
}

impl CacheService {
    pub async fn connect(redis_url: Option<&str>, ttl_secs: u64) -> Self {
        let memory = Cache::builder()
            .max_capacity(2048)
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

    pub fn backend_name(&self) -> &'static str {
        if self.redis.is_some() {
            "redis"
        } else {
            "memory(moka)"
        }
    }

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

    pub async fn set(&self, key: &str, value: &str, ttl_secs: Option<u64>) {
        let ttl = ttl_secs.unwrap_or(self.default_ttl.as_secs());
        self.memory.insert(key.to_string(), value.to_string()).await;
        if let Some(mut conn) = self.redis.clone() {
            let _: Result<(), _> = conn.set_ex(key, value, ttl).await;
        }
    }
}
