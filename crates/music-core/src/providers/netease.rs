use std::time::Duration;

use musicfree_types::{AudioQuality, MusicSource, Track};
use reqwest::Client;
use serde_json::{json, Value};

use crate::error::CoreError;
use crate::providers::{
    clean_text, infer_quality_and_ext, probe_audio_url, race_first_ok, BoxFuture, MusicProvider,
};

pub struct NeteaseProvider {
    client: Client,
}

impl NeteaseProvider {
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    async fn try_url(&self, raw_url: &str) -> Option<(String, AudioQuality, String)> {
        if raw_url.is_empty()
            || !raw_url.starts_with("http")
            || raw_url.starts_with("https://music.163.com/song/media/outer/url")
        {
            return None;
        }
        let (final_url, bytes) =
            probe_audio_url(&self.client, raw_url, Some("https://music.163.com/")).await?;
        // 排除 30 秒试听碎片（约 480KB~600KB），至少 1.2MB 视为完整歌曲
        if let Some(sz) = bytes {
            if sz < 1_200_000 {
                return None;
            }
        }
        let (q, ext) = infer_quality_and_ext(&final_url, bytes);
        Some((final_url, q, ext))
    }

    async fn parse_jfjt(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for level in ["lossless", "exhigh", "standard"] {
            let Ok(resp) = self
                .client
                .post("https://dm.jfjt.cc/Song_V1")
                .timeout(Duration::from_secs(6))
                .header("Referer", "https://dm.jfjt.cc/")
                .form(&[("url", id), ("level", level), ("type", "json")])
                .send()
                .await
            else {
                return None;
            };
            let Ok(v) = resp.json::<Value>().await else {
                continue;
            };
            if let Some(u) = v.pointer("/data/url").and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }

    async fn parse_xcvts(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        let url = format!(
            "https://api.xcvts.cn/api/music/163music?apiKey=e09487f5eb3bf2fb2384204e6279621b&id={id}&br=999000"
        );
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?;
        let v: Value = resp.json().await.ok()?;
        let u = v.pointer("/data/music").and_then(|x| x.as_str())?;
        self.try_url(u).await
    }

    async fn parse_bileizhen(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for level in ["lossless", "exhigh", "standard"] {
            let url = format!("https://api.bileizhen.top/api/netease?id={id}&level={level}");
            let Ok(resp) = self
                .client
                .get(&url)
                .timeout(Duration::from_secs(6))
                .header(
                    "X-Api-Key",
                    "lz_3cefa0a1bda75086185c75d156f1cb044dc7467013631a45",
                )
                .send()
                .await
            else {
                return None;
            };
            let Ok(v) = resp.json::<Value>().await else {
                continue;
            };
            if let Some(u) = v.pointer("/data/url").and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }

    async fn parse_tmetu(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for level in ["lossless", "exhigh", "standard"] {
            let url = format!(
                "https://music.tmetu.cn/api/?miss=songAll&id={id}&level={level}&withLyric=false"
            );
            let Ok(resp) = self
                .client
                .get(&url)
                .timeout(Duration::from_secs(6))
                .header("Referer", "https://music.tmetu.cn/")
                .send()
                .await
            else {
                return None;
            };
            let Ok(v) = resp.json::<Value>().await else {
                continue;
            };
            if let Some(u) = v.pointer("/data/audioUrl").and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }

    async fn parse_haitangw(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for level in ["lossless", "exhigh", "standard"] {
            let url = format!(
                "https://musicapi.haitangw.net/music/wy.php?id={id}&level={level}&type=json"
            );
            let Ok(resp) = self
                .client
                .get(&url)
                .timeout(Duration::from_secs(6))
                .send()
                .await
            else {
                return None;
            };
            let Ok(v) = resp.json::<Value>().await else {
                continue;
            };
            if let Some(u) = v.pointer("/data/url").and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }

    async fn parse_chksz(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for level in ["lossless", "exhigh", "standard"] {
            let url = format!("https://api.chksz.com/api/163_music?id={id}&level={level}");
            let Ok(resp) = self
                .client
                .get(&url)
                .timeout(Duration::from_secs(6))
                .header("Referer", "https://cp.chksz.top/")
                .header("Origin", "https://cp.chksz.top")
                .send()
                .await
            else {
                return None;
            };
            let Ok(v) = resp.json::<Value>().await else {
                continue;
            };
            if let Some(u) = v.pointer("/data/url").and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }

    async fn parse_bugpk(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for level in ["lossless", "exhigh", "standard"] {
            let url =
                format!("https://api.bugpk.com/api/163_music?ids={id}&level={level}&type=json");
            let Ok(resp) = self
                .client
                .get(&url)
                .timeout(Duration::from_secs(6))
                .send()
                .await
            else {
                return None;
            };
            let Ok(v) = resp.json::<Value>().await else {
                continue;
            };
            if let Some(u) = v.get("url").and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }

    async fn parse_rrvenn(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for level in ["lossless", "exhigh", "standard"] {
            let Ok(resp) = self
                .client
                .post("https://music.rrvenn.cn/Song_V1")
                .timeout(Duration::from_secs(6))
                .header("Referer", "https://music.rrvenn.cn/")
                .json(&json!({ "url": id, "level": level, "type": "json" }))
                .send()
                .await
            else {
                return None;
            };
            let Ok(v) = resp.json::<Value>().await else {
                continue;
            };
            if let Some(u) = v.pointer("/data/url").and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }

    async fn parse_xuanluoge(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for level in ["lossless", "exhigh", "standard"] {
            let url = format!(
                "https://music.qinglvai.top/api/index.php?route=/music/url&id={id}&level={level}&use=play&source=netease"
            );
            let Ok(resp) = self
                .client
                .get(&url)
                .timeout(Duration::from_secs(6))
                .send()
                .await
            else {
                return None;
            };
            let Ok(v) = resp.json::<Value>().await else {
                continue;
            };
            if let Some(u) = v.pointer("/data/song/url").and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }

    async fn parse_gdstudio(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for br in ["999", "320"] {
            let url = format!(
                "https://music-api.gdstudio.xyz/api.php?types=url&id={id}&source=netease&br={br}"
            );
            let Ok(resp) = self
                .client
                .get(&url)
                .timeout(Duration::from_secs(6))
                .send()
                .await
            else {
                return None;
            };
            let Ok(v) = resp.json::<Value>().await else {
                continue;
            };
            if let Some(u) = v.get("url").and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }

    async fn parse_ffapi(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for level in ["lossless", "exhigh", "standard"] {
            let url = format!("https://ffapi.cn/int/v1/netease_url?id={id}&quality={level}");
            let Ok(resp) = self
                .client
                .get(&url)
                .timeout(Duration::from_secs(6))
                .send()
                .await
            else {
                return None;
            };
            let Ok(v) = resp.json::<Value>().await else {
                continue;
            };
            if let Some(u) = v.get("url").and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }
}

impl MusicProvider for NeteaseProvider {
    fn source(&self) -> MusicSource {
        MusicSource::Netease
    }

    fn search<'a>(
        &'a self,
        keyword: &'a str,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<Track>, CoreError>> {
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
                let title =
                    clean_text(s.get("name").and_then(|v| v.as_str()).unwrap_or("未知曲目"));
                let artists = clean_text(
                    &s.get("ar")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                                .collect::<Vec<_>>()
                                .join(" / ")
                        })
                        .unwrap_or_else(|| "未知歌手".to_string()),
                );
                let album =
                    clean_text(s.pointer("/al/name").and_then(|v| v.as_str()).unwrap_or(""));
                let cover_url = s
                    .pointer("/al/picUrl")
                    .and_then(|v| v.as_str())
                    .map(|u| format!("{}?param=500y500", u.replace("http://", "https://")));
                let duration_ms = s.get("dt").and_then(|v| v.as_u64()).unwrap_or(0);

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
            // 第一梯队实测秒开无损节点：select_ok 真正竞速，首个命中即刻返回！
            if let Some(hit) = race_first_ok(vec![
                Box::pin(self.parse_jfjt(source_id)),
                Box::pin(self.parse_xcvts(source_id)),
                Box::pin(self.parse_bileizhen(source_id)),
                Box::pin(self.parse_tmetu(source_id)),
                Box::pin(self.parse_haitangw(source_id)),
                Box::pin(self.parse_chksz(source_id)),
            ])
            .await
            {
                return Ok(hit);
            }

            // 第二梯队容灾竞速
            if let Some(hit) = race_first_ok(vec![
                Box::pin(self.parse_bugpk(source_id)),
                Box::pin(self.parse_rrvenn(source_id)),
                Box::pin(self.parse_xuanluoge(source_id)),
                Box::pin(self.parse_ffapi(source_id)),
                Box::pin(self.parse_gdstudio(source_id)),
            ])
            .await
            {
                return Ok(hit);
            }

            // 官方公开直链最后兜底
            let api_url = format!(
                "https://music.163.com/api/song/enhance/player/url?ids=[{source_id}]&br=320000"
            );
            if let Ok(resp) = self
                .client
                .get(&api_url)
                .header("Referer", "https://music.163.com/")
                .send()
                .await
            {
                if let Ok(json) = resp.json::<Value>().await {
                    if let Some(u) = json.pointer("/data/0/url").and_then(|v| v.as_str()) {
                        if let Some((final_url, bytes)) =
                            probe_audio_url(&self.client, u, Some("https://music.163.com/")).await
                        {
                            let (q, ext) = infer_quality_and_ext(&final_url, bytes);
                            return Ok((final_url, q, ext));
                        }
                    }
                }
            }

            Err(CoreError::StreamNotFound(format!("netease:{source_id}")))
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
