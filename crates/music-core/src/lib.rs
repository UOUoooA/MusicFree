// =============================================================================
// MusicFree 多源异步音乐核心引擎（独立 crate，前后端均可复用）
// 核心机制：
//   - 通过 `MusicProvider` trait 抽象出统一音源接口，新增音源只需实现该 trait；
//   - 搜索阶段用 `join_all` 并发拉取四大音源并轮询交错合并结果，避免单个慢源拖累整体；
//   - 播放解析阶段在各 provider 内采用 `select_ok` 竞速池，首个拿到有效直链即刻返回。
// =============================================================================

pub mod error;
pub mod providers;

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::future::join_all;
use musicfree_types::{
    AlbumDetail, ArtistCard, ArtistDetail, AudioQuality, LyricPayload, LyricSearchHit, MusicSource,
    SearchResult, SourceInfo, SourceSearchStat, Track,
};
use reqwest::Client;

use crate::error::CoreError;
use crate::providers::{
    kuwo::KuwoProvider, migu::MiguProvider, netease::NeteaseProvider, qq::QqProvider, MusicProvider,
};

/// 核心多源异步音乐引擎
/// 内部使用双连接池隔离设计：
///   - `client`：短超时（10s）连接池，专用于搜歌、歌词、歌手档案等元数据接口，防慢节点拖垮响应；
///   - `stream_client`：长流专用连接池（10s 建连 + 30s 空闲读超时、无总时长上限），专用于 20~80MB 无损音频流式代理与下载，
///     彻底杜绝大无损文件在 10 秒处被强行掐断导致客户端报 `error decoding response body`。
#[derive(Clone)]
pub struct MusicEngine {
    client: Client,
    stream_client: Client,
    providers: Vec<Arc<dyn MusicProvider>>,
}

impl MusicEngine {
    /// 初始化全局复用的 HTTP 连接池并注册四个内置音源提供者
    pub fn new() -> Self {
        let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

        let client = Client::builder()
            .timeout(Duration::from_secs(10)) // 元数据短超时，防止死等
            .connect_timeout(Duration::from_secs(6)) // TCP/TLS 建连超时
            .danger_accept_invalid_certs(true) // 兼容部分第三方解析节点证书过期问题
            .user_agent(ua)
            .build()
            .unwrap_or_else(|_| Client::new());

        let stream_client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(30)) // 仅检测单次读空闲超时，不限制整首歌总下载时长
            .no_gzip()
            .no_brotli()
            .danger_accept_invalid_certs(true)
            .user_agent(ua)
            .build()
            .unwrap_or_else(|_| Client::new());

        let providers: Vec<Arc<dyn MusicProvider>> = vec![
            Arc::new(NeteaseProvider::new(client.clone())),
            Arc::new(QqProvider::new(client.clone())),
            Arc::new(KuwoProvider::new(client.clone())),
            Arc::new(MiguProvider::new(client.clone())),
        ];

        Self {
            client,
            stream_client,
            providers,
        }
    }

    /// 暴露短超时元数据 HTTP 客户端
    pub fn http_client(&self) -> &Client {
        &self.client
    }

    /// 暴露无总时长上限的音频长流专用 HTTP 客户端（供 `/api/v1/music/play` 流式转发与无损下载使用）
    pub fn stream_http_client(&self) -> &Client {
        &self.stream_client
    }

    /// 返回当前已注册的所有音源元信息
    pub fn list_sources(&self) -> Vec<SourceInfo> {
        self.providers
            .iter()
            .map(|p| SourceInfo {
                id: p.source(),
                name: p.source().display_name().to_string(),
                healthy: true,
            })
            .collect()
    }

    /// 按枚举定位对应的音源提供者
    fn find_provider(&self, source: MusicSource) -> Result<Arc<dyn MusicProvider>, CoreError> {
        self.providers
            .iter()
            .find(|p| p.source() == source)
            .cloned()
            .ok_or_else(|| CoreError::UnsupportedSource(source.as_str().to_string()))
    }

    /// 并发搜索多个音乐源，并统计每个音源的数量、耗时与错误信息
    pub async fn search(
        &self,
        keyword: &str,
        sources: &[MusicSource],
        limit_per_source: usize,
    ) -> SearchResult {
        // 未指定音源时默认全选四源
        let active_sources: Vec<MusicSource> = if sources.is_empty() {
            MusicSource::all()
        } else {
            sources.to_vec()
        };

        // 为每个选中的音源构造一个异步任务，记录各自真实耗时
        let tasks = active_sources.into_iter().filter_map(|src| {
            let provider = self.find_provider(src).ok()?;
            let kw = keyword.to_string();
            Some(async move {
                let start = Instant::now();
                let res = provider.search(&kw, limit_per_source).await;
                let latency_ms = start.elapsed().as_millis() as u64;
                (src, res, latency_ms)
            })
        });

        // 并发等待全部音源完成（总耗时取决于最慢的那个，而非四者之和）
        let outcomes = join_all(tasks).await;
        let mut buckets: Vec<Vec<Track>> = Vec::new();
        let mut stats: Vec<SourceSearchStat> = Vec::new();

        for (src, res, latency_ms) in outcomes {
            match res {
                Ok(list) => {
                    stats.push(SourceSearchStat {
                        source: src,
                        count: list.len(),
                        latency_ms,
                        error: None,
                    });
                    if !list.is_empty() {
                        buckets.push(list);
                    }
                }
                Err(e) => {
                    tracing::warn!(source = src.as_str(), error = %e, "音源搜索失败");
                    stats.push(SourceSearchStat {
                        source: src,
                        count: 0,
                        latency_ms,
                        error: Some(e.to_string()),
                    });
                }
            }
        }

        // 轮询交错合并（Round-Robin）：第 1 首依次取各源第 1 名，保证结果均衡展示
        let mut merged = Vec::new();
        let max_len = buckets.iter().map(|b| b.len()).max().unwrap_or(0);
        for idx in 0..max_len {
            for bucket in &buckets {
                if let Some(track) = bucket.get(idx) {
                    merged.push(track.clone());
                }
            }
        }

        SearchResult {
            query: keyword.to_string(),
            total: merged.len(),
            tracks: merged,
            source_stats: stats,
        }
    }

    /// 实时解析音频播放直链，返回 (直链 URL, 推算音质等级, 文件扩展名)
    pub async fn resolve_stream(
        &self,
        source: MusicSource,
        source_id: &str,
    ) -> Result<(String, AudioQuality, String), CoreError> {
        let provider = self.find_provider(source)?;
        provider.resolve_stream(source_id).await
    }

    /// 拉取指定曲目的同步 LRC 歌词（含可选翻译歌词）
    pub async fn fetch_lyric(
        &self,
        source: MusicSource,
        source_id: &str,
    ) -> Result<LyricPayload, CoreError> {
        let provider = self.find_provider(source)?;
        let (lrc, tlyric) = provider.fetch_lyric(source_id).await?;
        Ok(LyricPayload {
            track_id: format!("{}:{}", source.as_str(), source_id),
            lrc,
            tlyric,
        })
    }

    /// 搜索真实歌手列表（用于搜索页直达歌手卡片）
    pub async fn search_artists(
        &self,
        keyword: &str,
        limit: usize,
    ) -> Result<Vec<ArtistCard>, CoreError> {
        NeteaseProvider::new(self.client.clone())
            .search_artists(keyword, limit)
            .await
    }

    /// 按歌手 ID 并发拉取真实歌手主页（高清写真 + 官方简介 + 热门 50 单曲 + 专辑墙）
    pub async fn fetch_artist_detail(&self, artist_id: &str) -> Result<ArtistDetail, CoreError> {
        NeteaseProvider::new(self.client.clone())
            .fetch_artist_detail(artist_id)
            .await
    }

    /// 按歌手名字智能匹配并拉取完整歌手主页（支持全站点击任意歌手名一键直达）
    pub async fn fetch_artist_by_name(&self, name: &str) -> Result<ArtistDetail, CoreError> {
        NeteaseProvider::new(self.client.clone())
            .fetch_artist_by_name(name)
            .await
    }

    /// 拉取单张真实发行专辑的完整曲目与介绍
    pub async fn fetch_album_detail(&self, album_id: &str) -> Result<AlbumDetail, CoreError> {
        NeteaseProvider::new(self.client.clone())
            .fetch_album_detail(album_id)
            .await
    }

    /// 按歌词片段全文检索原曲（供 AI 音乐 Agent 精准听词识曲）
    pub async fn search_by_lyrics(
        &self,
        lyric_query: &str,
        limit: usize,
    ) -> Result<Vec<LyricSearchHit>, CoreError> {
        NeteaseProvider::new(self.client.clone())
            .search_by_lyrics(lyric_query, limit)
            .await
    }
}

impl Default for MusicEngine {
    fn default() -> Self {
        Self::new()
    }
}
