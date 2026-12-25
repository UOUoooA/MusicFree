// =============================================================================
// 后端运行配置模块
// 所有敏感信息与部署参数统一通过 .env 或系统环境变量注入，严禁硬编码到源码中。
// =============================================================================

use std::env;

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
    /// 搜歌结果缓存有效期（秒），默认 300 秒
    pub search_cache_ttl_secs: u64,
    /// 预留 AI 后端配置：OpenAI 兼容接口地址（如 DeepSeek / OpenAI / OneAPI）
    pub llm_base_url: Option<String>,
    /// 预留 AI 后端配置：大模型 API Key
    pub llm_api_key: Option<String>,
    /// 预留 AI 后端配置：模型名称（如 deepseek-chat / gpt-4o-mini）
    pub llm_model: Option<String>,
}

impl AppConfig {
    /// 从当前目录的 `.env` 文件与系统环境变量加载配置，未设置时回退到安全默认值
    pub fn from_env() -> Self {
        // 尝试加载 .env（如果文件不存在则忽略，方便容器环境中直接用系统环境变量）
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
        let search_cache_ttl_secs = env::var("SEARCH_CACHE_TTL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(300);

        // 读取可选环境变量：将空字符串自动转为 None
        let opt_env = |k: &str| {
            env::var(k)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };

        Self {
            host,
            port,
            database_url,
            redis_url,
            search_cache_ttl_secs,
            llm_base_url: opt_env("LLM_BASE_URL"),
            llm_api_key: opt_env("LLM_API_KEY"),
            llm_model: opt_env("LLM_MODEL"),
        }
    }
}
