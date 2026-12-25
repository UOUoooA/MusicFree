use std::time::Duration;

use musicfree_types::{AudioQuality, MusicSource, Track};
use reqwest::Client;
use serde_json::Value;

use crate::error::CoreError;
use crate::providers::{
    clean_text, infer_quality_and_ext, probe_audio_url, race_first_ok, BoxFuture, MusicProvider,
};

pub struct KuwoProvider {
    client: Client,
}

impl KuwoProvider {
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    async fn try_url(&self, raw_url: &str) -> Option<(String, AudioQuality, String)> {
        if raw_url.is_empty() || !raw_url.starts_with("http") {
            return None;
        }
        let (final_url, bytes) =
            probe_audio_url(&self.client, raw_url, Some("https://www.kuwo.cn/")).await?;
        let (q, ext) = infer_quality_and_ext(&final_url, bytes);
        Some((final_url, q, ext))
    }

    async fn parse_haitangw(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for level in ["lossless", "exhigh", "standard"] {
            let url = format!(
                "https://musicapi.haitangw.net/music/kw.php?id={id}&level={level}&type=json"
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

    async fn parse_nxinxz(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        for level in ["lossless", "exhigh", "standard"] {
            let url = format!("http://music.nxinxz.com/kw.php?id={id}&level={level}&type=json");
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

    async fn parse_xcloudv(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        let resp = self
            .client
            .post("https://music.xcloudv.top/php/kuwo_backup_source.php")
            .timeout(Duration::from_secs(6))
            .header("Origin", "https://music.xcloudv.top")
            .header("Referer", "https://music.xcloudv.top/")
            .form(&[("action", "url"), ("songid", id), ("yz", "5")])
            .send()
            .await
            .ok()?;
        let v: Value = resp.json().await.ok()?;
        let u = v.get("url").and_then(|x| x.as_str())?;
        self.try_url(u).await
    }

    async fn parse_gdstudio(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        let url =
            format!("https://music-api.gdstudio.xyz/api.php?types=url&id={id}&source=kuwo&br=999");
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?;
        let v: Value = resp.json().await.ok()?;
        let u = v.get("url").and_then(|x| x.as_str())?;
        self.try_url(u).await
    }

    async fn parse_antiserver(&self, id: &str) -> Option<(String, AudioQuality, String)> {
        let url =
            format!("https://antiserver.kuwo.cn/anti.s?type=convert_url3&rid={id}&format=mp3");
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(6))
            .header("Referer", "https://www.kuwo.cn/")
            .send()
            .await
            .ok()?;
        let v: Value = resp.json().await.ok()?;
        let u = v.get("url").and_then(|x| x.as_str())?;
        self.try_url(u).await
    }
}

impl MusicProvider for KuwoProvider {
    fn source(&self) -> MusicSource {
        MusicSource::Kuwo
    }

    fn search<'a>(
        &'a self,
        keyword: &'a str,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<Track>, CoreError>> {
        Box::pin(async move {
            let url = format!(
                "http://www.kuwo.cn/search/searchMusicBykeyWord?vipver=1&client=kt&ft=music&cluster=0&strategy=2012&encoding=utf8&rformat=json&mobi=1&issubtitle=1&show_copyright_off=1&pn=0&rn={}&all={}",
                limit + 6,
                urlencoding::encode(keyword)
            );
            let text = self
                .client
                .get(&url)
                .header("Referer", "https://www.kuwo.cn/")
                .send()
                .await?
                .text()
                .await?;

            let normalized = text.replace('\'', "\"");
            let json: Value = serde_json::from_str(&text)
                .or_else(|_| serde_json::from_str(&normalized))
                .map_err(|e| CoreError::Parse(format!("kuwo json: {e}")))?;

            let list = json
                .get("abslist")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            let mut tracks = Vec::with_capacity(limit);
            for item in list {
                let raw_id = item.get("MUSICRID").and_then(|v| v.as_str()).unwrap_or("");
                let source_id = raw_id.trim_start_matches("MUSIC_").to_string();
                if source_id.is_empty() {
                    continue;
                }
                let duration_s = item
                    .get("DURATION")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                // 过滤掉 30 秒以下的铃声/片段
                if duration_s > 0 && duration_s < 45 {
                    continue;
                }
                let title = clean_text(
                    item.get("SONGNAME")
                        .or_else(|| item.get("NAME"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("未知曲目"),
                );
                let artists = clean_text(
                    &item
                        .get("ARTIST")
                        .and_then(|v| v.as_str())
                        .unwrap_or("未知歌手")
                        .replace('&', " / "),
                );
                let album = clean_text(item.get("ALBUM").and_then(|v| v.as_str()).unwrap_or(""));
                let cover_url = item
                    .get("hts_MVPIC")
                    .or_else(|| item.get("web_albumpic_short"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|p| {
                        if p.starts_with("http") {
                            p.replace("http://", "https://")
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
                if tracks.len() >= limit {
                    break;
                }
            }
            Ok(tracks)
        })
    }

    fn resolve_stream<'a>(
        &'a self,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<(String, AudioQuality, String), CoreError>> {
        Box::pin(async move {
            if let Some(hit) = race_first_ok(vec![
                Box::pin(self.parse_haitangw(source_id)),
                Box::pin(self.parse_nxinxz(source_id)),
                Box::pin(self.parse_xcloudv(source_id)),
                Box::pin(self.parse_gdstudio(source_id)),
                Box::pin(self.parse_antiserver(source_id)),
            ])
            .await
            {
                return Ok(hit);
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
