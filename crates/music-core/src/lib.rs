pub mod error;
pub mod providers;

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::future::join_all;
use musicfree_types::{AudioQuality, LyricPayload, MusicSource, SearchResult, SourceInfo, SourceSearchStat, Track};
use reqwest::Client;

use crate::error::CoreError;
use crate::providers::{
    kuwo::KuwoProvider, migu::MiguProvider, netease::NeteaseProvider, qq::QqProvider, MusicProvider,
};

/// 核心多源异步音乐引擎（可在 Axum 后端与 Tauri 桌面端共同复用）
#[derive(Clone)]
pub struct MusicEngine {
    client: Client,
    providers: Vec<Arc<dyn MusicProvider>>,
}

impl MusicEngine {
    pub fn new() -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .connect_timeout(Duration::from_secs(6))
            .danger_accept_invalid_certs(true)
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36")
            .build()
            .expect("failed to build reqwest client");

        let providers: Vec<Arc<dyn MusicProvider>> = vec![
            Arc::new(NeteaseProvider::new(client.clone())),
            Arc::new(QqProvider::new(client.clone())),
            Arc::new(KuwoProvider::new(client.clone())),
            Arc::new(MiguProvider::new(client.clone())),
        ];

        Self { client, providers }
    }

    pub fn http_client(&self) -> &Client {
        &self.client
    }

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

    fn find_provider(&self, source: MusicSource) -> Result<Arc<dyn MusicProvider>, CoreError> {
        self.providers
            .iter()
            .find(|p| p.source() == source)
            .cloned()
            .ok_or_else(|| CoreError::UnsupportedSource(source.as_str().to_string()))
    }

    /// 并发搜索多个音乐源并按来源交错聚合结果
    pub async fn search(
        &self,
        keyword: &str,
        sources: &[MusicSource],
        limit_per_source: usize,
    ) -> SearchResult {
        let active_sources: Vec<MusicSource> = if sources.is_empty() {
            MusicSource::all()
        } else {
            sources.to_vec()
        };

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

        // 轮询交错合并，确保各音源排名靠前的歌曲均衡呈现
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

    /// 实时解析音频播放直链
    pub async fn resolve_stream(
        &self,
        source: MusicSource,
        source_id: &str,
    ) -> Result<(String, AudioQuality, String), CoreError> {
        let provider = self.find_provider(source)?;
        provider.resolve_stream(source_id).await
    }

    /// 获取同步歌词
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
