use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// 支持的音乐源枚举
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MusicSource {
    Netease,
    Qq,
    Kuwo,
    Migu,
}

impl MusicSource {
    pub fn all() -> Vec<Self> {
        vec![Self::Netease, Self::Qq, Self::Kuwo, Self::Migu]
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Netease => "netease",
            Self::Qq => "qq",
            Self::Kuwo => "kuwo",
            Self::Migu => "migu",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Netease => "网易云音乐",
            Self::Qq => "QQ 音乐",
            Self::Kuwo => "酷我音乐",
            Self::Migu => "咪咕音乐",
        }
    }

    pub fn from_str_loose(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "netease" | "wy" | "neteasemusicclient" => Some(Self::Netease),
            "qq" | "tx" | "qqmusicclient" => Some(Self::Qq),
            "kuwo" | "kw" | "kuwomusicclient" => Some(Self::Kuwo),
            "migu" | "mg" | "migumusicclient" => Some(Self::Migu),
            _ => None,
        }
    }
}

/// 音质等级（5 档专业分级，不直接暴露裸文件大小）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioQuality {
    Master,
    HiRes,
    Lossless,
    High,
    Standard,
}

impl AudioQuality {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Master => "母带",
            Self::HiRes => "Hi-Res",
            Self::Lossless => "SQ 无损",
            Self::High => "HQ 高品",
            Self::Standard => "标准",
        }
    }

    pub fn from_hint(ext: &str, bitrate_kbps: Option<u32>) -> Self {
        let ext_l = ext.to_lowercase();
        let br = bitrate_kbps.unwrap_or(0);
        if ext_l == "flac" || ext_l == "ape" || ext_l == "wav" {
            if br >= 2000 {
                Self::Master
            } else if br >= 1200 {
                Self::HiRes
            } else {
                Self::Lossless
            }
        } else if br >= 300 {
            Self::High
        } else {
            Self::Standard
        }
    }
}

/// 统一音轨实体
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    /// 全局唯一复合 ID：例如 "netease:186016"
    pub id: String,
    pub source: MusicSource,
    pub source_id: String,
    pub title: String,
    pub artists: String,
    pub album: String,
    pub duration_ms: u64,
    pub cover_url: Option<String>,
    pub stream_url: Option<String>,
    pub quality: AudioQuality,
    pub quality_label: String,
    pub bitrate_kbps: Option<u32>,
    pub ext: String,
}

/// 音源元信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceInfo {
    pub id: MusicSource,
    pub name: String,
    pub healthy: bool,
}

/// 搜索接口返回
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub query: String,
    pub total: usize,
    pub tracks: Vec<Track>,
    pub source_stats: Vec<SourceSearchStat>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceSearchStat {
    pub source: MusicSource,
    pub count: usize,
    pub latency_ms: u64,
    pub error: Option<String>,
}

/// 歌词返回
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricPayload {
    pub track_id: String,
    pub lrc: String,
    pub tlyric: Option<String>,
}

/// 收藏记录（持久化到 SQLite / PostgreSQL）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FavoriteRecord {
    pub track_id: String,
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artists: String,
    pub album: String,
    pub duration_ms: i64,
    pub cover_url: Option<String>,
    pub quality_label: String,
    pub ext: String,
    pub created_at: DateTime<Utc>,
}

/// 统一 API 响应信封
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    pub code: i32,
    pub message: String,
    pub data: Option<T>,
    pub latency_ms: u64,
    pub cache_hit: bool,
}

impl<T> ApiResponse<T> {
    pub fn ok(data: T, latency_ms: u64, cache_hit: bool) -> Self {
        Self {
            code: 0,
            message: "ok".to_string(),
            data: Some(data),
            latency_ms,
            cache_hit,
        }
    }

    pub fn err(code: i32, message: impl Into<String>, latency_ms: u64) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
            latency_ms,
            cache_hit: false,
        }
    }
}

/// 健康检查与运行指标
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthStatus {
    pub service: String,
    pub version: String,
    pub db_driver: String,
    pub cache_backend: String,
    pub uptime_secs: u64,
}
