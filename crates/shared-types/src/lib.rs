// =============================================================================
// 前后端及多 Crate 共享领域模型与接口契约（musicfree-types）
// 职责：
//   统一定义枚举、业务 DTO（歌曲、用户、令牌、歌单、历史）与标准 API 响应信封，
//   确保后端路由、服务层、核心引擎以及未来桌面端 IPC 使用完全一致的数据结构。
// =============================================================================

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
    /// 返回全部内置音源列表
    pub fn all() -> Vec<Self> {
        vec![Self::Netease, Self::Qq, Self::Kuwo, Self::Migu]
    }

    /// 转为标准小写标识（用于数据库存储、Redis Key 与接口路径）
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Netease => "netease",
            Self::Qq => "qq",
            Self::Kuwo => "kuwo",
            Self::Migu => "migu",
        }
    }

    /// 转为面向前端展示的中文名
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Netease => "网易云音乐",
            Self::Qq => "QQ 音乐",
            Self::Kuwo => "酷我音乐",
            Self::Migu => "咪咕音乐",
        }
    }

    /// 宽松解析外部传入的音源名（兼容大小写与简写）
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
    /// 获取中文音质勋章文案
    pub fn label(&self) -> &'static str {
        match self {
            Self::Master => "母带",
            Self::HiRes => "Hi-Res",
            Self::Lossless => "SQ 无损",
            Self::High => "HQ 高品",
            Self::Standard => "标准",
        }
    }

    /// 根据文件格式与码率粗略归档到 5 档音质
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

/// 统一音轨实体（搜索结果与数据库 tracks 快照共用）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    /// 全局唯一复合 ID：例如 "netease:287398"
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

/// 搜索接口返回载体
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub query: String,
    pub total: usize,
    pub tracks: Vec<Track>,
    pub source_stats: Vec<SourceSearchStat>,
}

/// 单个音源本次检索的耗时与数量统计
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceSearchStat {
    pub source: MusicSource,
    pub count: usize,
    pub latency_ms: u64,
    pub error: Option<String>,
}

/// 歌词返回载体
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricPayload {
    pub track_id: String,
    pub lrc: String,
    pub tlyric: Option<String>,
}

/// 歌词全文检索命中条目（供 AI Agent 通过一句歌词精准定位原曲）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricSearchHit {
    pub track: Track,
    pub matched_lyrics: Vec<String>,
}

/// 收藏/歌单曲目视图记录（用于接口输出与前端兼容）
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

/// 对外暴露的安全用户信息（绝不包含 password_hash 等敏感字段！）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: String,
    pub username: String,
    pub email: String,
    pub nickname: String,
    pub avatar_url: Option<String>,
    pub role: String,
    pub created_at: DateTime<Utc>,
}

/// 双 Token 凭据：短期 JWT AccessToken + 长期可吊销 RefreshToken
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub token_type: String,
    pub expires_in_secs: u64,
}

/// 注册与登录接口统一返回体
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResponse {
    pub user: UserProfile,
    pub tokens: AuthTokens,
}

/// 歌单概览模型（统一承载系统默认「我喜欢」与用户自建歌单）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistSummary {
    pub id: String,
    pub user_id: String,
    pub name: String,
    pub description: String,
    pub cover_url: Option<String>,
    pub is_favorite: bool,
    pub is_public: bool,
    pub track_count: i64,
    pub created_at: DateTime<Utc>,
}

/// 单条播放历史视图（联表 tracks 返回完整曲目快照 + 本次收听时长）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayHistoryItem {
    pub id: i64,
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
    /// 本次实际收听时长（毫秒），用于区分有效收听与秒切
    pub played_ms: i64,
    pub played_at: DateTime<Utc>,
}

/// Top 曲目统计项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopTrackStat {
    pub track_id: String,
    pub title: String,
    pub artists: String,
    pub cover_url: Option<String>,
    pub play_count: i64,
    pub total_played_ms: i64,
}

/// Top 歌手统计项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopArtistStat {
    pub artist: String,
    pub play_count: i64,
}

/// 用户听歌统计洞察（既用于前端个人看板，也是 Phase 3 AI 听歌画像的核心输入）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListeningStats {
    pub window_days: i64,
    pub total_plays: i64,
    pub unique_tracks: i64,
    pub total_played_ms: i64,
    pub top_tracks: Vec<TopTrackStat>,
    pub top_artists: Vec<TopArtistStat>,
}

/// 发现页首排：竖版高清氛围主题推荐卡（带真实专辑封面与可直接播放的曲目池）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoverHeroCard {
    pub id: String,
    pub badge: String,
    pub title: String,
    pub subtitle: String,
    pub query: String,
    pub cover_url: Option<String>,
    pub accent: String,
    pub tracks: Vec<Track>,
}

/// 发现页第二排：1:1 高清唱片歌单墙条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoverAlbumShelf {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub tag: String,
    pub query: String,
    pub cover_url: Option<String>,
    pub tracks: Vec<Track>,
}

/// 发现页全量聚合载荷（首排海报卡 + 中排唱片墙 + 下排高密度速听单曲 + 个性化画像信息）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoverPayload {
    /// 当前精选唱片墙批次索引
    pub batch: u8,
    /// 当前首排「为你推荐」轮换批次索引
    #[serde(default)]
    pub hero_batch: u8,
    /// 精选唱片墙总批次数（前端据此循环翻页，不再写死 3 组）
    #[serde(default = "default_discover_batches")]
    pub total_batches: u8,
    /// 是否结合当前用户的听歌画像动态生成
    #[serde(default)]
    pub personalized: bool,
    /// 面向用户的极简推荐依据提示（例如：结合你常听的 Taylor Swift、落日飞车）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_hint: Option<String>,
    pub hero_cards: Vec<DiscoverHeroCard>,
    pub shelves: Vec<DiscoverAlbumShelf>,
    pub quick_picks: Vec<Track>,
}

fn default_discover_batches() -> u8 {
    8
}

/// AI 音乐顾问会话概览（映射 ai_conversations 表）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiConversationSummary {
    pub id: String,
    pub title: String,
    pub model: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// AI 多轮对话单条消息（映射 ai_messages 表，assistant 消息携带当轮推荐曲目）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiChatMessage {
    pub id: i64,
    pub conversation_id: String,
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    pub created_at: DateTime<Utc>,
}

/// 歌手搜索卡片（用于搜索页直达卡片与相关推荐）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtistCard {
    pub id: String,
    pub name: String,
    pub alias: String,
    pub avatar_url: Option<String>,
    pub music_count: u64,
    pub album_count: u64,
}

/// 歌手发行专辑概览卡片
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlbumSummary {
    pub id: String,
    pub name: String,
    pub artist_name: String,
    pub cover_url: Option<String>,
    pub publish_year: String,
    pub publish_date: String,
    pub track_count: u64,
    pub company: String,
}

/// 真实歌手主页全量数据（高清写真 + 官方简介 + 热门 50 单曲 + 真实发行专辑墙）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtistDetail {
    pub id: String,
    pub name: String,
    pub alias: String,
    pub avatar_url: Option<String>,
    pub cover_url: Option<String>,
    pub brief_desc: String,
    pub music_count: u64,
    pub album_count: u64,
    pub hot_tracks: Vec<Track>,
    pub albums: Vec<AlbumSummary>,
}

/// 单张专辑完整详情（含整张专辑的全部真实可播曲目）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlbumDetail {
    pub id: String,
    pub name: String,
    pub artist_name: String,
    pub cover_url: Option<String>,
    pub publish_date: String,
    pub description: String,
    pub tracks: Vec<Track>,
}

/// 统一 REST API 响应信封（全站所有 JSON 接口必须遵守）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    /// 业务状态码：0 表示成功，非 0 为细粒度业务错误码（见 ARCHITECTURE.md）
    pub code: i32,
    pub message: String,
    pub data: Option<T>,
    /// 链路追踪 ID，便于线上问题排查与日志关联
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    pub latency_ms: u64,
    pub cache_hit: bool,
}

impl<T> ApiResponse<T> {
    /// 构造成功响应
    pub fn ok(data: T, latency_ms: u64, cache_hit: bool) -> Self {
        Self {
            code: 0,
            message: "ok".to_string(),
            data: Some(data),
            request_id: None,
            latency_ms,
            cache_hit,
        }
    }

    /// 构造错误响应
    pub fn err(code: i32, message: impl Into<String>, latency_ms: u64) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
            request_id: None,
            latency_ms,
            cache_hit: false,
        }
    }

    /// 附加本次请求的追踪 ID
    pub fn with_request_id(mut self, req_id: impl Into<String>) -> Self {
        self.request_id = Some(req_id.into());
        self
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

/// 桌面客户端版本发布元信息（用于自动检查更新与管理员端内发版）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppReleaseInfo {
    /// 语义化版本号（例如 "1.1.0"）
    pub version: String,
    /// 面向用户的更新说明（支持多行）
    pub notes: String,
    /// 安装包文件名（例如 "MusicFree_1.1.0_x64-setup.exe"）
    pub filename: String,
    /// 安装包字节大小
    pub size_bytes: u64,
    /// SHA-256 十六进制完整性校验摘要
    pub sha256: String,
    /// 是否强制更新（为 true 时弹窗隐藏跳过按钮）
    pub force_update: bool,
    /// 发布时间（UTC）
    pub published_at: DateTime<Utc>,
    /// 相对下载路径（前端拼接当前服务地址直连云端高速下载）
    pub download_path: String,
}

/// 客户端检查更新接口返回载荷
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppVersionPayload {
    pub has_release: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<AppReleaseInfo>,
}
