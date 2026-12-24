use musicfree_types::{AudioQuality, MusicSource, Track};
use reqwest::Client;
use serde_json::{json, Value};

use crate::error::CoreError;
use crate::providers::{BoxFuture, MusicProvider};

pub struct QqProvider {
    client: Client,
}

impl QqProvider {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

impl MusicProvider for QqProvider {
    fn source(&self) -> MusicSource {
        MusicSource::Qq
    }

    fn search<'a>(&'a self, keyword: &'a str, limit: usize) -> BoxFuture<'a, Result<Vec<Track>, CoreError>> {
        Box::pin(async move {
            let body = json!({
                "comm": { "ct": "19", "cv": "1859", "uin": "0" },
                "req": {
                    "method": "DoSearchForQQMusicDesktop",
                    "module": "music.search.SearchCgiService",
                    "param": {
                        "grp": 1,
                        "num_per_page": limit,
                        "page_num": 1,
                        "query": keyword,
                        "search_type": 0
                    }
                }
            });

            let resp: Value = self
                .client
                .post("https://u.y.qq.com/cgi-bin/musicu.fcg")
                .header("Referer", "https://y.qq.com/")
                .json(&body)
                .send()
                .await?
                .json()
                .await?;

            let list = resp
                .pointer("/req/data/body/song/list")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            let mut tracks = Vec::with_capacity(list.len());
            for s in list {
                let Some(mid) = s.get("mid").and_then(|v| v.as_str()).filter(|m| !m.is_empty()) else {
                    continue;
                };
                let title = s
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("未知曲目")
                    .to_string();
                let artists = s
                    .get("singer")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                            .collect::<Vec<_>>()
                            .join(" / ")
                    })
                    .unwrap_or_else(|| "未知歌手".to_string());
                let album = s
                    .pointer("/album/name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let album_mid = s.pointer("/album/mid").and_then(|v| v.as_str()).unwrap_or("");
                let cover_url = if !album_mid.is_empty() {
                    Some(format!(
                        "https://y.gtimg.cn/music/photo_new/T002R300x300M000{album_mid}.jpg"
                    ))
                } else {
                    None
                };
                let duration_s = s.get("interval").and_then(|v| v.as_u64()).unwrap_or(0);
                let size_flac = s.pointer("/file/size_flac").and_then(|v| v.as_u64()).unwrap_or(0);
                let size_hires = s.pointer("/file/size_hires").and_then(|v| v.as_u64()).unwrap_or(0);

                let (quality, br, ext) = if size_hires > 0 {
                    (AudioQuality::HiRes, Some(1600), "flac")
                } else if size_flac > 0 {
                    (AudioQuality::Lossless, Some(960), "flac")
                } else {
                    (AudioQuality::High, Some(320), "mp3")
                };

                tracks.push(Track {
                    id: format!("qq:{mid}"),
                    source: MusicSource::Qq,
                    source_id: mid.to_string(),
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
            let body = json!({
                "req_0": {
                    "module": "vkey.GetVkeyServer",
                    "method": "CgiGetVkey",
                    "param": {
                        "guid": "10000",
                        "songmid": [source_id],
                        "songtype": [0],
                        "uin": "0",
                        "loginflag": 1,
                        "platform": "20"
                    }
                },
                "comm": { "uin": 0, "format": "json", "ct": 24, "cv": 0 }
            });
            let resp: Value = self
                .client
                .post("https://u.y.qq.com/cgi-bin/musicu.fcg")
                .header("Referer", "https://y.qq.com/")
                .json(&body)
                .send()
                .await?
                .json()
                .await?;
            let purl = resp
                .pointer("/req_0/data/midurlinfo/0/purl")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !purl.is_empty() {
                let sip = resp
                    .pointer("/req_0/data/sip/0")
                    .and_then(|v| v.as_str())
                    .unwrap_or("https://ws.stream.qqmusic.qq.com/");
                return Ok((format!("{sip}{purl}"), AudioQuality::High, "m4a".to_string()));
            }
            Err(CoreError::StreamNotFound(format!("qq:{source_id}")))
        })
    }

    fn fetch_lyric<'a>(
        &'a self,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<(String, Option<String>), CoreError>> {
        Box::pin(async move {
            use base64::Engine;
            let url = format!(
                "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={}&format=json&nobase64=0",
                source_id
            );
            let resp: Value = self
                .client
                .get(&url)
                .header("Referer", "https://y.qq.com/")
                .send()
                .await?
                .json()
                .await?;
            let decode = |key: &str| -> Option<String> {
                let b64 = resp.get(key).and_then(|v| v.as_str())?;
                if b64.is_empty() {
                    return None;
                }
                let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
                String::from_utf8(bytes).ok()
            };
            let lrc = decode("lyric").unwrap_or_default();
            let trans = decode("trans").filter(|s| !s.trim().is_empty());
            Ok((lrc, trans))
        })
    }
}
