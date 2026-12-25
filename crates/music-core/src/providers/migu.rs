use std::time::Duration;

use musicfree_types::{AudioQuality, MusicSource, Track};
use reqwest::Client;
use serde_json::Value;

use crate::error::CoreError;
use crate::providers::{
    clean_text, infer_quality_and_ext, probe_audio_url, BoxFuture, MusicProvider,
};

const MIGU_MAGIC: [u8; 3] = [0xab, 0xcd, 0x01];
const MIGU_KEY: &[u8] = b"Jk8qzuePiJ1qE3mDYhLQ3T73DtDoAhLP";

pub struct MiguProvider {
    client: Client,
}

impl MiguProvider {
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    fn decrypt_migu_bytes(raw: &[u8]) -> Option<Value> {
        if raw.len() > 4 && raw[..3] == MIGU_MAGIC {
            let seed = raw[3];
            let plain: Vec<u8> = raw[4..]
                .iter()
                .enumerate()
                .map(|(i, &b)| {
                    b.wrapping_add(seed)
                        .wrapping_sub(MIGU_KEY[i % MIGU_KEY.len()])
                })
                .collect();
            serde_json::from_slice(&plain).ok()
        } else {
            serde_json::from_slice(raw).ok()
        }
    }
}

impl MusicProvider for MiguProvider {
    fn source(&self) -> MusicSource {
        MusicSource::Migu
    }

    fn search<'a>(
        &'a self,
        keyword: &'a str,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<Track>, CoreError>> {
        Box::pin(async move {
            let switch = urlencoding::encode(
                r#"{"song":1,"album":0,"singer":0,"tagSong":1,"mvSong":0,"bestShow":1}"#,
            );
            let url = format!(
                "https://c.musicapp.migu.cn/v1.0/content/search_all.do?text={}&pageNo=1&pageSize={}&isCopyright=1&sort=1&searchSwitch={}",
                urlencoding::encode(keyword),
                limit,
                switch
            );
            let resp: Value = self
                .client
                .get(&url)
                .header("Origin", "https://h5.nf.migu.cn")
                .header("Referer", "https://h5.nf.migu.cn/")
                .header("ua", "Android_migu")
                .header("version", "6.8.8")
                .header("channel", "014021I")
                .header("subchannel", "014021I")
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
                let cid = s.get("copyrightId").and_then(|v| v.as_str()).unwrap_or("");
                let content_id = s.get("contentId").and_then(|v| v.as_str()).unwrap_or("");
                if cid.is_empty() || content_id.is_empty() {
                    continue;
                }
                let composite_id = format!("{cid}_{content_id}");
                let title =
                    clean_text(s.get("name").and_then(|v| v.as_str()).unwrap_or("未知曲目"));
                let artists = clean_text(
                    &s.get("singers")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                                .collect::<Vec<_>>()
                                .join(" / ")
                        })
                        .unwrap_or_else(|| "未知歌手".to_string()),
                );
                let album = clean_text(
                    s.pointer("/albums/0/name")
                        .or_else(|| s.get("album"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                );
                let cover_url = s
                    .get("imgItems")
                    .and_then(|v| v.as_array())
                    .and_then(|arr| arr.last())
                    .and_then(|item| item.get("img"))
                    .and_then(|v| v.as_str())
                    .map(|u| {
                        if u.starts_with("http") {
                            u.replace("http://", "https://")
                        } else {
                            format!("https://d.musicapp.migu.cn/{}", u.trim_start_matches('/'))
                        }
                    });

                let has_sq = s
                    .get("newRateFormats")
                    .or_else(|| s.get("rateFormats"))
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter().any(|f| {
                            matches!(
                                f.get("formatType").and_then(|x| x.as_str()),
                                Some("SQ" | "ZQ" | "ZQ24")
                            )
                        })
                    })
                    .unwrap_or(false);
                let (quality, br, ext) = if has_sq {
                    (AudioQuality::Lossless, Some(960), "flac")
                } else {
                    (AudioQuality::High, Some(320), "mp3")
                };

                tracks.push(Track {
                    id: format!("migu:{composite_id}"),
                    source: MusicSource::Migu,
                    source_id: composite_id,
                    title,
                    artists,
                    album,
                    duration_ms: 0,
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
            let (cid, content_id) = source_id.split_once('_').unwrap_or((source_id, source_id));

            // 1. 优先调用 h5/v2.4 加密直链接口（支持无损 SQ 与 320k HQ）
            for (tone, res_type) in [("SQ", "E"), ("HQ", "2"), ("PQ", "2")] {
                let url = format!(
                    "https://c.musicapp.migu.cn/strategy/listen-url/h5/v2.4?contentId={content_id}&copyrightId={cid}&resourceType={res_type}&netType=01&toneFlag={tone}&scene=&lowerQualityContentId={content_id}"
                );
                if let Ok(resp) = self
                    .client
                    .get(&url)
                    .timeout(Duration::from_secs(6))
                    .header("Origin", "https://h5.nf.migu.cn")
                    .header("Referer", "https://h5.nf.migu.cn/")
                    .header("ua", "Android_migu")
                    .header("version", "6.8.8")
                    .header("channel", "014021I")
                    .header("birth", "h5page")
                    .header("signature", "1")
                    .send()
                    .await
                {
                    if let Ok(bytes) = resp.bytes().await {
                        if let Some(json) = Self::decrypt_migu_bytes(&bytes) {
                            if let Some(raw_u) = json.pointer("/data/url").and_then(|v| v.as_str())
                            {
                                let upgraded = raw_u
                                    .replace("http://", "https://")
                                    .replace("/MP3_128_16_Stero/", "/MP3_320_16_Stero/");
                                if let Some((final_url, sz)) = probe_audio_url(
                                    &self.client,
                                    &upgraded,
                                    Some("https://h5.nf.migu.cn/"),
                                )
                                .await
                                {
                                    let (q, ext) = infer_quality_and_ext(&final_url, sz);
                                    return Ok((final_url, q, ext));
                                }
                            }
                        }
                    }
                }
            }

            // 2. 兜底 listenSong.do 直链
            for (tone, res_type) in [("HQ", "2"), ("PQ", "2")] {
                let fallback = format!(
                    "https://app.pd.nf.migu.cn/MIGUM3.0/v1.0/content/sub/listenSong.do?channel=mx&copyrightId={cid}&contentId={content_id}&toneFlag={tone}&resourceType={res_type}&userId=15548614588710179085069&netType=00"
                );
                if let Some((final_url, sz)) =
                    probe_audio_url(&self.client, &fallback, Some("https://h5.nf.migu.cn/")).await
                {
                    let (q, ext) = infer_quality_and_ext(&final_url, sz);
                    return Ok((final_url, q, ext));
                }
            }

            Err(CoreError::StreamNotFound(format!("migu:{source_id}")))
        })
    }

    fn fetch_lyric<'a>(
        &'a self,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<(String, Option<String>), CoreError>> {
        Box::pin(async move {
            let (cid, content_id) = source_id.split_once('_').unwrap_or((source_id, source_id));
            let url = format!(
                "https://app.c.nf.migu.cn/MIGUM3.0/strategy/pc/listen/v1.0?scene=&netType=01&resourceType=2&copyrightId={cid}&contentId={content_id}&toneFlag=PQ"
            );
            if let Ok(resp) = self
                .client
                .get(&url)
                .header("Referer", "https://music.migu.cn/")
                .send()
                .await
            {
                if let Ok(v) = resp.json::<Value>().await {
                    if let Some(lrc_url) = v.pointer("/data/lrcUrl").and_then(|x| x.as_str()) {
                        if let Ok(lrc_resp) = self
                            .client
                            .get(lrc_url)
                            .header("Referer", "https://y.migu.cn/")
                            .send()
                            .await
                        {
                            if let Ok(txt) = lrc_resp.text().await {
                                return Ok((txt, None));
                            }
                        }
                    }
                }
            }
            Ok((String::new(), None))
        })
    }
}
