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
    AudioQuality, LyricPayload, MusicSource, SearchResult, SourceInfo, SourceSearchStat, Track,
};
use reqwest::Client;

use crate::error::CoreError;
use crate::providers::{
    kuwo::KuwoProvider, migu::MiguProvider, netease::NeteaseProvider, qq::QqProvider, MusicProvider,
};

/// 核心多源异步音乐引擎
/// 内部使用共享 HTTP 连接池（`reqwest::Client`）与动态分发列表（`Vec<Arc<dyn MusicProvider>>`）
#[derive(Clone)]
pub struct MusicEngine {
    client: Client,
    providers: Vec<Arc<dyn MusicProvider>>,
}

impl MusicEngine {
    /// 初始化全局复用的 HTTP 连接池并注册四个内置音源提供者
    pub fn new() -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(10)) // 单次请求总超时，防止死等
            .connect_timeout(Duration::from_secs(6)) // TCP/TLS 建连超时
            .danger_accept_invalid_certs(true) // 兼容部分第三方解析节点证书过期问题
            .user_agent(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36",
            )
            .build()
            .unwrap_or_else(|_| Client::new());

        let providers: Vec<Arc<dyn MusicProvider>> = vec![
            Arc::new(NeteaseProvider::new(client.clone())),
            Arc::new(QqProvider::new(client.clone())),
            Arc::new(KuwoProvider::new(client.clone())),
            Arc::new(MiguProvider::new(client.clone())),
        ];

        Self { client, providers }
    }

    /// 暴露内部 HTTP 客户端给 Axum 音频流代理与 AI 接口复用连接池
    pub fn http_client(&self) -> &Client {
        &self.client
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
}

impl Default for MusicEngine {
    fn default() -> Self {
        Self::new()
    }
}
