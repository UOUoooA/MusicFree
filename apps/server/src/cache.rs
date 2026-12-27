// =============================================================================
// 缓存与限流计数器抽象层（Redis 分布式优先 + Moka/内存平滑降级）
// 设计思路：
//   1. 键值缓存（get / set）：有 Redis 时同步读写 Redis，无 Redis 时使用 Moka 内存缓存；
//   2. 原子限流计数（incr_with_ttl）：
//      - Redis 模式：使用原生 INCR + 首次 EXPIRE 实现跨实例共享的精准窗口计数；
//      - 内存降级模式：使用并发安全的进程内计数桶，确保未装 Redis 时限流逻辑依然 100% 生效可测。
// =============================================================================

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use moka::future::Cache;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use tokio::sync::Mutex;

/// 内存降级限流桶条目：(当前窗口累计次数, 窗口到期时刻)
type CounterMap = Arc<Mutex<HashMap<String, (u64, Instant)>>>;

#[derive(Clone)]
pub struct CacheService {
    /// Redis 异步连接管理器（内置自动断线重连），未启用时为 None
    redis: Option<ConnectionManager>,
    /// 本地内存键值缓存（同时作为进程内一级热缓存 / 故障兜底）
    memory: Cache<String, String>,
    /// 内存降级限流计数器（仅在未连 Redis 或 Redis 临时故障时兜底使用）
    local_counters: CounterMap,
    /// 默认过期时间
    default_ttl: Duration,
}

/// 对 Redis 连接串脱敏（隐藏 `redis://:password@host` 中的密码，避免写入生产日志）
fn redact_redis_url(url: &str) -> String {
    if let Some((scheme_and_auth, host_part)) = url.split_once('@') {
        if let Some((scheme, _)) = scheme_and_auth.split_once("://") {
            return format!("{scheme}://***@{host_part}");
        }
    }
    url.to_string()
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
            let safe_url = redact_redis_url(url);
            match redis::Client::open(url) {
                Ok(client) => match ConnectionManager::new(client).await {
                    Ok(mgr) => {
                        tracing::info!(url = %safe_url, "Redis 缓存与限流后端已连接");
                        redis_mgr = Some(mgr);
                    }
                    Err(e) => {
                        tracing::warn!(url = %safe_url, error = %e, "Redis 连接失败，自动降级为 Moka 内存缓存与本地限流");
                    }
                },
                Err(e) => {
                    tracing::warn!(url = %safe_url, error = %e, "Redis URL 无效，自动降级为 Moka 内存缓存与本地限流");
                }
            }
        } else {
            tracing::info!("未配置 REDIS_URL，使用 Moka 高性能内存缓存与本地限流");
        }

        Self {
            redis: redis_mgr,
            memory,
            local_counters: Arc::new(Mutex::new(HashMap::new())),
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

    /// 固定时间窗口原子自增计数，返回 `(本次自增后的累计次数, 距离窗口重置的剩余秒数)`
    /// 用于接口限流（如每分钟搜歌次数、登录防撞库、AI 每日配额）
    pub async fn incr_with_ttl(&self, key: &str, window_secs: u64) -> (u64, u64) {
        let window = window_secs.max(1);

        // 优先走 Redis 分布式原子计数
        if let Some(mut conn) = self.redis.clone() {
            if let Ok(count) = conn.incr::<_, _, u64>(key, 1).await {
                if count == 1 {
                    let _: Result<bool, _> = conn.expire(key, window as i64).await;
                    return (count, window);
                }
                let ttl_rem = conn
                    .ttl::<_, i64>(key)
                    .await
                    .ok()
                    .filter(|&t| t > 0)
                    .map_or(window, |t| t as u64);
                return (count, ttl_rem);
            }
            tracing::warn!(key = key, "Redis 限流计数异常，平滑降级到本地内存计数");
        }

        // 内存降级计数（单机或测试环境同样精准拦截）
        let now = Instant::now();
        let mut guard = self.local_counters.lock().await;
        // 惰性清理过期桶，防止 key 数量无限膨胀
        if guard.len() > 4096 {
            guard.retain(|_, (_, exp)| *exp > now);
        }

        let entry = guard
            .entry(key.to_string())
            .or_insert_with(|| (0, now + Duration::from_secs(window)));
        if entry.1 <= now {
            entry.0 = 0;
            entry.1 = now + Duration::from_secs(window);
        }
        entry.0 = entry.0.saturating_add(1);
        let remaining = entry.1.saturating_duration_since(now).as_secs().max(1);
        (entry.0, remaining)
    }
}
