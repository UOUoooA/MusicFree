use musicfree_types::{AudioQuality, MusicSource, Track};
use reqwest::Client;
use serde_json::Value;

use crate::error::CoreError;
use crate::providers::{BoxFuture, MusicProvider};

pub struct MiguProvider {
    client: Client,
}

impl MiguProvider {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

impl MusicProvider for MiguProvider {
    fn source(&self) -> MusicSource {
        MusicSource::Migu
    }

    fn search<'a>(&'a self, keyword: &'a str, limit: usize) -> BoxFuture<'a, Result<Vec<Track>, CoreError>> {
        Box::pin(async move {
            let url = format!(
                "https://pd.musicapp.migu.cn/MIGUM3.0/v1.0/content/search_all.do?text={}&pageNo=1&pageSize={}&searchSwitch=%7B%22song%22%3A1%7D",
                urlencoding::encode(keyword),
                limit
            );
            let resp: Value = self
                .client
                .get(&url)
                .header("Referer", "https://music.migu.cn/")
                .header("channel", "0146921")
                .send()
                .await?
                .json()
                .await?;

            let list = resp
                .pointer("/songResultData/result")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            let mut tracks = Vec::with_capacity(list.len());
            for s in list {
                let cid = s
                    .get("copyrightId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if cid.is_empty() {
                    continue;
                }
                let title = s
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("未知曲目")
                    .to_string();
                let artists = s
                    .get("singers")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                            .collect::<Vec<_>>()
                            .join(" / ")
                    })
                    .unwrap_or_else(|| "未知歌手".to_string());
                let album = s
                    .pointer("/albums/0/name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let cover_url = s
                    .pointer("/imgItems/0/img")
                    .and_then(|v| v.as_str())
                    .map(|u| u.replace("http://", "https://"));

                tracks.push(Track {
                    id: format!("migu:{cid}"),
                    source: MusicSource::Migu,
                    source_id: cid.to_string(),
                    title,
                    artists,
                    album,
                    duration_ms: 0,
                    cover_url,
                    stream_url: None,
                    quality: AudioQuality::High,
                    quality_label: AudioQuality::High.label().to_string(),
                    bitrate_kbps: Some(320),
                    ext: "mp3".to_string(),
                });
            }
            Ok(tracks)
        })
    }

    fn resolve_stream<'a>(
        &'a self,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<(String, AudioQuality, String), CoreError>> {
        Box::pin(async move {
            let url = format!(
                "https://app.c.nf.migu.cn/MIGUM2.0/strategy/listen-url/v2.2?copyrightId={}&toneFlag=HQ&resourceType=2",
                source_id
            );
            let resp: Value = self
                .client
                .get(&url)
                .header("channel", "0146921")
                .header("Referer", "https://music.migu.cn/")
                .send()
                .await?
                .json()
                .await?;
            if let Some(u) = resp
                .pointer("/data/url")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Ok((u.replace("http://", "https://"), AudioQuality::High, "mp3".to_string()));
            }
            Err(CoreError::StreamNotFound(format!("migu:{source_id}")))
        })
    }

    fn fetch_lyric<'a>(
        &'a self,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<(String, Option<String>), CoreError>> {
        Box::pin(async move {
            let url = format!(
                "https://music.migu.cn/v3/api/music/audioPlayer/getLyric?copyrightId={}",
                source_id
            );
            let resp: Value = self
                .client
                .get(&url)
                .header("Referer", "https://music.migu.cn/")
                .send()
                .await?
                .json()
                .await?;
            let lrc = resp
                .get("lyric")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            Ok((lrc, None))
        })
    }
}
