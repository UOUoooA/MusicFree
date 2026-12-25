use std::time::{Duration, SystemTime, UNIX_EPOCH};

use musicfree_types::{AudioQuality, MusicSource, Track};
use reqwest::Client;
use serde_json::{json, Value};

use crate::error::CoreError;
use crate::providers::{
    clean_text, infer_quality_and_ext, probe_audio_url, race_first_ok, BoxFuture, MusicProvider,
};

pub struct QqProvider {
    client: Client,
}

impl QqProvider {
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    async fn try_url(&self, raw_url: &str) -> Option<(String, AudioQuality, String)> {
        if raw_url.is_empty() || !raw_url.starts_with("http") {
            return None;
        }
        let (final_url, bytes) =
            probe_audio_url(&self.client, raw_url, Some("https://y.qq.com/")).await?;
        if let Some(sz) = bytes {
            if sz < 1_000_000 {
                return None;
            }
        }
        let (q, ext) = infer_quality_and_ext(&final_url, bytes);
        Some((final_url, q, ext))
    }

    async fn parse_vkeys(&self, mid: &str) -> Option<(String, AudioQuality, String)> {
        for q in [10, 8, 6, 4] {
            let url = format!("https://api.vkeys.cn/music/tencent/song/link?mid={mid}&quality={q}");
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

    async fn parse_tang(&self, mid: &str) -> Option<(String, AudioQuality, String)> {
        let url = format!("https://tang.api.s01s.cn/music_open_api.php?mid={mid}");
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?;
        let v: Value = resp.json().await.ok()?;
        for key in [
            "song_play_url_sq",
            "song_play_url_hq",
            "song_play_url",
            "song_play_url_standard",
        ] {
            if let Some(u) = v.get(key).and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }

    async fn parse_hk0(&self, mid: &str) -> Option<(String, AudioQuality, String)> {
        let url = format!("https://api.hk0.cc/api/qqmusic?mid={mid}");
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?;
        let v: Value = resp.json().await.ok()?;
        for key in [
            "song_play_url_sq",
            "song_play_url_hq",
            "song_play_url",
            "song_play_url_standard",
        ] {
            if let Some(u) = v.get(key).and_then(|x| x.as_str()) {
                if let Some(ok) = self.try_url(u).await {
                    return Some(ok);
                }
            }
        }
        None
    }

    async fn parse_xunhuisi(&self, mid: &str) -> Option<(String, AudioQuality, String)> {
        let url = format!("https://api.xunhuisi.store/API/QQMusic/Song.php?mid={mid}&type=json");
        let resp = self
            .client
            .get(&url)
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?;
        let v: Value = resp.json().await.ok()?;
        let u = v.get("music_url").and_then(|x| x.as_str())?;
        self.try_url(u).await
    }

    async fn parse_yutang(&self, mid: &str) -> Option<(String, AudioQuality, String)> {
        let url = format!("https://api.yutangxiaowu.cn/api/v1/qqmusic/music?songmid={mid}");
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
}

impl MusicProvider for QqProvider {
    fn source(&self) -> MusicSource {
        MusicSource::Qq
    }

    fn search<'a>(
        &'a self,
        keyword: &'a str,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<Track>, CoreError>> {
        Box::pin(async move {
            let ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(100000);
            let search_id = format!("{}", 18014398509481984u128 * 7 + (ms % 86_400_000));

            let body = json!({
                "comm": {
                    "cv": 13020508,
                    "v": 13020508,
                    "QIMEI36": "6c9d3cd110abca9b16311cee10001e717614",
                    "ct": "11",
                    "tmeAppID": "qqmusic",
                    "format": "json",
                    "inCharset": "utf-8",
                    "outCharset": "utf-8",
                    "uid": "3931641530"
                },
                "music.search.SearchCgiService.DoSearchForQQMusicMobile": {
                    "module": "music.search.SearchCgiService",
                    "method": "DoSearchForQQMusicMobile",
                    "param": {
                        "searchid": search_id,
                        "query": keyword,
                        "search_type": 0,
                        "num_per_page": limit,
                        "page_num": 1,
                        "highlight": 0,
                        "grp": 1
                    }
                }
            });

            let resp: Value = self
                .client
                .post("https://u.y.qq.com/cgi-bin/musicu.fcg")
                .header("Referer", "https://y.qq.com/")
                .header("Origin", "https://y.qq.com/")
                .json(&body)
                .send()
                .await?
                .json()
                .await?;

            let list = resp
                .pointer("/music.search.SearchCgiService.DoSearchForQQMusicMobile/data/body/item_song")
                .or_else(|| {
                    resp.pointer("/music.search.SearchCgiService.DoSearchForQQMusicMobile/data/body/song/list")
                })
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();

            let mut tracks = Vec::with_capacity(list.len());
            for s in list {
                let mid = s
                    .get("mid")
                    .or_else(|| s.get("songmid"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if mid.is_empty() {
                    continue;
                }
                let title = clean_text(
                    s.get("title")
                        .or_else(|| s.get("name"))
                        .or_else(|| s.get("songname"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("未知曲目"),
                );
                let artists = clean_text(
                    &s.get("singer")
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
                    s.pointer("/album/title")
                        .or_else(|| s.pointer("/album/name"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                );
                let album_mid = s
                    .pointer("/album/mid")
                    .or_else(|| s.get("albummid"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let cover_url = if !album_mid.is_empty() {
                    Some(format!(
                        "https://y.gtimg.cn/music/photo_new/T002R500x500M000{album_mid}.jpg"
                    ))
                } else {
                    None
                };
                let duration_s = s.get("interval").and_then(|v| v.as_u64()).unwrap_or(0);
                let size_flac = s
                    .pointer("/file/size_flac")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let size_hires = s
                    .pointer("/file/size_hires")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);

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
            // select_ok 真正竞速：最快节点命中立刻返回，绝不等超时节点
            if let Some(hit) = race_first_ok(vec![
                Box::pin(self.parse_vkeys(source_id)),
                Box::pin(self.parse_tang(source_id)),
                Box::pin(self.parse_hk0(source_id)),
                Box::pin(self.parse_xunhuisi(source_id)),
                Box::pin(self.parse_yutang(source_id)),
            ])
            .await
            {
                return Ok(hit);
            }

            // 官方免费直链兜底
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
            if let Ok(resp) = self
                .client
                .post("https://u.y.qq.com/cgi-bin/musicu.fcg")
                .header("Referer", "https://y.qq.com/")
                .json(&body)
                .send()
                .await
            {
                if let Ok(val) = resp.json::<Value>().await {
                    let purl = val
                        .pointer("/req_0/data/midurlinfo/0/purl")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if !purl.is_empty() {
                        let sip = val
                            .pointer("/req_0/data/sip/0")
                            .and_then(|v| v.as_str())
                            .unwrap_or("https://isure.stream.qqmusic.qq.com/");
                        if let Some(ok) = self.try_url(&format!("{sip}{purl}")).await {
                            return Ok(ok);
                        }
                    }
                }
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
