use musicfree_types::{AudioQuality, MusicSource, Track};
use reqwest::Client;
use serde_json::Value;

use crate::error::CoreError;
use crate::providers::{BoxFuture, MusicProvider};

pub struct KuwoProvider {
    client: Client,
}

impl KuwoProvider {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

impl MusicProvider for KuwoProvider {
    fn source(&self) -> MusicSource {
        MusicSource::Kuwo
    }

    fn search<'a>(&'a self, keyword: &'a str, limit: usize) -> BoxFuture<'a, Result<Vec<Track>, CoreError>> {
        Box::pin(async move {
            let url = format!(
                "https://search.kuwo.cn/r.s?all={}&ft=music&itemset=web_2013&client=kt&pn=0&rn={}&rformat=json&encoding=utf8",
                urlencoding::encode(keyword),
                limit
            );
            let text = self
                .client
                .get(&url)
                .header("Referer", "https://www.kuwo.cn/")
                .send()
                .await?
                .text()
                .await?;

            // 酷我旧搜索接口有时返回单引号伪 JSON，做一次安全归一化
            let normalized = text.replace('\'', "\"");
            let json: Value = serde_json::from_str(&normalized)
                .or_else(|_| serde_json::from_str(&text))
                .map_err(|e| CoreError::Parse(format!("kuwo json: {e}")))?;

            let list = json
                .get("abslist")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            let mut tracks = Vec::with_capacity(list.len());
            for item in list {
                let raw_id = item.get("MUSICRID").and_then(|v| v.as_str()).unwrap_or("");
                let source_id = raw_id.trim_start_matches("MUSIC_").to_string();
                if source_id.is_empty() {
                    continue;
                }
                let title = item
                    .get("SONGNAME")
                    .or_else(|| item.get("NAME"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("未知曲目")
                    .to_string();
                let artists = item
                    .get("ARTIST")
                    .and_then(|v| v.as_str())
                    .unwrap_or("未知歌手")
                    .replace('&', " / ");
                let album = item
                    .get("ALBUM")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let duration_s = item
                    .get("DURATION")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                let cover_url = item
                    .get("web_albumpic_short")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|p| {
                        if p.starts_with("http") {
                            p.to_string()
                        } else {
                            format!("https://img1.kuwo.cn/star/albumcover/{p}")
                        }
                    });
                let has_lossless = item
                    .get("MINFO")
                    .and_then(|v| v.as_str())
                    .map(|m| m.contains("flac"))
                    .unwrap_or(false);
                let (quality, br, ext) = if has_lossless {
                    (AudioQuality::Lossless, Some(960), "flac")
                } else {
                    (AudioQuality::High, Some(320), "mp3")
                };

                tracks.push(Track {
                    id: format!("kuwo:{source_id}"),
                    source: MusicSource::Kuwo,
                    source_id,
                    title,
                    artists,
                    album,
                    duration_ms: duration_s * 1000,
                    cover_url,
                    stream_url: None,
                    quality,
                    quality_label: quality.label().to_string(),
                    bitrate_kbps: br,
                    ext: ext.to_string(),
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
                "https://antiserver.kuwo.cn/anti.s?type=convert_url3&rid={}&format=mp3",
                source_id
            );
            let json: Value = self
                .client
                .get(&url)
                .header("Referer", "https://www.kuwo.cn/")
                .send()
                .await?
                .json()
                .await?;
            if let Some(stream) = json.get("url").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                return Ok((stream.to_string(), AudioQuality::High, "mp3".to_string()));
            }
            Err(CoreError::StreamNotFound(format!("kuwo:{source_id}")))
        })
    }

    fn fetch_lyric<'a>(
        &'a self,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<(String, Option<String>), CoreError>> {
        Box::pin(async move {
            let url = format!(
                "https://m.kuwo.cn/newh5/singles/songinfoandlrc?musicId={}",
                source_id
            );
            let json: Value = self.client.get(&url).send().await?.json().await?;
            let lines = json
                .pointer("/data/lrclist")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let mut lrc = String::new();
            for line in lines {
                let sec = line
                    .get("time")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(0.0);
                let text = line.get("lineLyric").and_then(|v| v.as_str()).unwrap_or("");
                let m = (sec / 60.0).floor() as u32;
                let s = sec - (m as f64) * 60.0;
                lrc.push_str(&format!("[{:02}:{:05.2}]{}\n", m, s, text));
            }
            Ok((lrc, None))
        })
    }
}
