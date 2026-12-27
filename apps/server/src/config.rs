// =============================================================================
// 后端运行配置模块
// 所有敏感信息与部署参数统一通过 .env 或系统环境变量注入，严禁硬编码到源码中。
// =============================================================================

use std::env;

/// 默认开发态 JWT 密钥（仅用于本地零配置启动，线上必须通过 JWT_SECRET 覆盖）
pub const DEV_DEFAULT_JWT_SECRET: &str = "musicfree-dev-secret-please-change-in-production-32bytes";

/// 应用全局配置结构体
#[derive(Debug, Clone)]
pub struct AppConfig {
    /// 监听网卡地址：本地开发默认 127.0.0.1，Docker/云服务器上通常设为 0.0.0.0
    pub host: String,
    /// HTTP 服务监听端口（默认 3080）
    pub port: u16,
    /// 数据库连接串：sqlite://...（本地零配置）或 postgres://...（云端生产库）
    pub database_url: String,
    /// Redis 连接串（可选）：留空或连接失败时自动降级为内存缓存
    pub redis_url: Option<String>,
    /// JWT 签名密钥（HS256）
    pub jwt_secret: String,
    /// 短期 Access Token 有效期（秒，默认 1800 秒 = 30 分钟）
    pub jwt_access_ttl_secs: u64,
    /// 长期 Refresh Token 有效期（天，默认 14 天）
    pub jwt_refresh_ttl_days: i64,
    /// 搜歌结果缓存有效期（秒），默认 300 秒
    pub search_cache_ttl_secs: u64,
    /// 搜歌接口每分钟限流次数（按 IP / UserID，默认 30 次/分钟）
    pub rate_limit_search_per_min: u64,
    /// 登录/注册防撞库每分钟限流次数（按 IP，默认 15 次/分钟）
    pub rate_limit_auth_per_min: u64,
    /// AI 推荐接口每日调用配额（按 UserID / IP，默认 30 次/天）
    pub rate_limit_ai_per_day: u64,
    /// 预留 AI 后端配置：OpenAI 兼容接口地址（如 DeepSeek / OpenAI / OneAPI）
    pub llm_base_url: Option<String>,
    /// 预留 AI 后端配置：大模型 API Key
    pub llm_api_key: Option<String>,
    /// 预留 AI 后端配置：模型名称（如 deepseek-chat / gpt-4o-mini）
    pub llm_model: Option<String>,
    /// 桌面安装包分发存储目录（本地默认 data/releases，Docker 挂载 /app/releases）
    pub releases_dir: String,
}

impl AppConfig {
    /// 从当前目录的 `.env` 文件与系统环境变量加载配置，未设置时回退到安全默认值
    pub fn from_env() -> Self {
        let _ = dotenvy::dotenv();

        let host = env::var("SERVER_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let port = env::var("SERVER_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(3080);
        let database_url = env::var("DATABASE_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "sqlite://data/musicfree.db?mode=rwc".to_string());
        let redis_url = env::var("REDIS_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let jwt_secret = env::var("JWT_SECRET")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| s.len() >= 16)
            .unwrap_or_else(|| DEV_DEFAULT_JWT_SECRET.to_string());
        let jwt_access_ttl_secs = env::var("JWT_ACCESS_TTL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1800);
        let jwt_refresh_ttl_days = env::var("JWT_REFRESH_TTL_DAYS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(14);
        let search_cache_ttl_secs = env::var("SEARCH_CACHE_TTL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(300);
        let rate_limit_search_per_min = env::var("RATE_LIMIT_SEARCH_PER_MIN")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30);
        let rate_limit_auth_per_min = env::var("RATE_LIMIT_AUTH_PER_MIN")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(15);
        let rate_limit_ai_per_day = env::var("RATE_LIMIT_AI_PER_DAY")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30);

        let opt_env = |k: &str| {
            env::var(k)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };

        let releases_dir = env::var("RELEASES_DIR")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "data/releases".to_string());

        Self {
            host,
            port,
            database_url,
            redis_url,
            jwt_secret,
            jwt_access_ttl_secs,
            jwt_refresh_ttl_days,
            search_cache_ttl_secs,
            rate_limit_search_per_min,
            rate_limit_auth_per_min,
            rate_limit_ai_per_day,
            llm_base_url: opt_env("LLM_BASE_URL"),
            llm_api_key: opt_env("LLM_API_KEY"),
            llm_model: opt_env("LLM_MODEL"),
            releases_dir,
        }
    }
}
