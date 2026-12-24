use musicfree_types::{AudioQuality, MusicSource, Track};
use reqwest::Client;
use serde_json::Value;

use crate::error::CoreError;
use crate::providers::{BoxFuture, MusicProvider};

pub struct NeteaseProvider {
    client: Client,
}

impl NeteaseProvider {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

impl MusicProvider for NeteaseProvider {
    fn source(&self) -> MusicSource {
        MusicSource::Netease
    }

    fn search<'a>(&'a self, keyword: &'a str, limit: usize) -> BoxFuture<'a, Result<Vec<Track>, CoreError>> {
        Box::pin(async move {
            let url = format!(
                "https://music.163.com/api/cloudsearch/pc?s={}&type=1&limit={}&offset=0",
                urlencoding::encode(keyword),
                limit
            );
            let resp: Value = self
                .client
                .post(&url)
                .header("Referer", "https://music.163.com/")
                .header("Origin", "https://music.163.com")
                .send()
                .await?
                .json()
                .await?;

            let songs = resp
                .pointer("/result/songs")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            let mut tracks = Vec::with_capacity(songs.len());
            for s in songs {
                let Some(id_num) = s.get("id").and_then(|v| v.as_i64()) else {
                    continue;
                };
                let source_id = id_num.to_string();
                let title = s
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("未知曲目")
                    .to_string();
                let artists = s
                    .get("ar")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                            .collect::<Vec<_>>()
                            .join(" / ")
                    })
                    .unwrap_or_else(|| "未知歌手".to_string());
                let album = s
                    .pointer("/al/name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let cover_url = s
                    .pointer("/al/picUrl")
                    .and_then(|v| v.as_str())
                    .map(|u| format!("{}?param=400y400", u.replace("http://", "https://")));
                let duration_ms = s.get("dt").and_then(|v| v.as_u64()).unwrap_or(0);

                // 根据返回的音质字段估算最高音质
                let (quality, br, ext) = if s.get("hr").map(|v| !v.is_null()).unwrap_or(false) {
                    (AudioQuality::HiRes, Some(1800), "flac")
                } else if s.get("sq").map(|v| !v.is_null()).unwrap_or(false) {
                    (AudioQuality::Lossless, Some(960), "flac")
                } else if s.get("h").map(|v| !v.is_null()).unwrap_or(false) {
                    (AudioQuality::High, Some(320), "mp3")
                } else {
                    (AudioQuality::Standard, Some(128), "mp3")
                };

                tracks.push(Track {
                    id: format!("netease:{source_id}"),
                    source: MusicSource::Netease,
                    source_id,
                    title,
                    artists,
                    album,
                    duration_ms,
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
            // 优先尝试官方公开直链接口
            let api_url = format!(
                "https://music.163.com/api/song/enhance/player/url?ids=[{}]&br=320000",
                source_id
            );
            if let Ok(resp) = self
                .client
                .get(&api_url)
                .header("Referer", "https://music.163.com/")
                .send()
                .await
            {
                if let Ok(json) = resp.json::<Value>().await {
                    if let Some(item) = json.pointer("/data/0") {
                        if let Some(u) = item.get("url").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                            let ext = item
                                .get("type")
                                .and_then(|v| v.as_str())
                                .unwrap_or("mp3")
                                .to_lowercase();
                            let br = item.get("br").and_then(|v| v.as_u64()).map(|b| (b / 1000) as u32);
                            let q = AudioQuality::from_hint(&ext, br);
                            return Ok((u.replace("http://", "https://"), q, ext));
                        }
                    }
                }
            }
            // 兜底外链（免费曲目可直接 302 播放）
            let fallback = format!("https://music.163.com/song/media/outer/url?id={source_id}.mp3");
            Ok((fallback, AudioQuality::Standard, "mp3".to_string()))
        })
    }

    fn fetch_lyric<'a>(
        &'a self,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<(String, Option<String>), CoreError>> {
        Box::pin(async move {
            let url = format!(
                "https://music.163.com/api/song/lyric?id={}&lv=1&kv=1&tv=-1",
                source_id
            );
            let resp: Value = self
                .client
                .get(&url)
                .header("Referer", "https://music.163.com/")
                .send()
                .await?
                .json()
                .await?;
            let lrc = resp
                .pointer("/lrc/lyric")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let tlyric = resp
                .pointer("/tlyric/lyric")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.to_string());
            Ok((lrc, tlyric))
        })
    }
}
