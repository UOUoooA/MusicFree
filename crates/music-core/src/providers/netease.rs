use std::time::Duration;

use chrono::{DateTime, Utc};
use musicfree_types::{
    AlbumDetail, AlbumSummary, ArtistCard, ArtistDetail, AudioQuality, LyricSearchHit, MusicSource,
    Track,
};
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

    /// 规范化网易云图片地址为 HTTPS 并附带高清尺寸参数，防止出现 http 混合加载或原图过大
    fn normalize_pic(raw: Option<&str>, size_param: &str) -> Option<String> {
        raw.map(str::trim)
            .filter(|u| !u.is_empty() && (u.starts_with("http://") || u.starts_with("https://")))
            .map(|u| {
                let https = u.replace("http://", "https://");
                if https.contains("?param=") {
                    https
                } else {
                    format!("{https}?param={size_param}")
                }
            })
    }

    /// 将毫秒级发行时间戳转为 (年份, 完整日期 YYYY-MM-DD)
    fn format_publish_time(ts_ms: i64) -> (String, String) {
        if ts_ms <= 0 {
            return (String::new(), String::new());
        }
        DateTime::<Utc>::from_timestamp_millis(ts_ms)
            .map(|dt| {
                (
                    dt.format("%Y").to_string(),
                    dt.format("%Y-%m-%d").to_string(),
                )
            })
            .unwrap_or_default()
    }

    /// 统一解析网易云单曲 JSON（兼容搜索结果、歌手 hotSongs 与专辑 songs 三种响应结构）
    fn parse_song_node(
        s: &Value,
        fallback_album_name: Option<&str>,
        fallback_cover: Option<&str>,
    ) -> Option<Track> {
        let id_num = s.get("id").and_then(|v| v.as_u64())?;
        let source_id = id_num.to_string();
        let title = clean_text(s.get("name").and_then(|v| v.as_str()).unwrap_or("未知曲目"));

        let artists_arr = s
            .get("ar")
            .or_else(|| s.get("artists"))
            .and_then(|v| v.as_array());
        let artists = clean_text(
            &artists_arr
                .map(|arr| {
                    arr.iter()
                        .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                        .collect::<Vec<_>>()
                        .join(" / ")
                })
                .filter(|x| !x.is_empty())
                .unwrap_or_else(|| "未知歌手".to_string()),
        );

        let album_raw = s
            .pointer("/al/name")
            .or_else(|| s.pointer("/album/name"))
            .and_then(|v| v.as_str())
            .or(fallback_album_name)
            .unwrap_or("");
        let album = clean_text(album_raw);

        let cover_raw = s
            .pointer("/al/picUrl")
            .or_else(|| s.pointer("/album/picUrl"))
            .and_then(|v| v.as_str())
            .or(fallback_cover);
        let cover_url = Self::normalize_pic(cover_raw, "500y500");

        let duration_ms = s
            .get("dt")
            .or_else(|| s.get("duration"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        let (quality, br, ext) = if s.get("hr").map(|v| !v.is_null()).unwrap_or(false) {
            (AudioQuality::HiRes, Some(1800), "flac")
        } else if s.get("sq").map(|v| !v.is_null()).unwrap_or(false) {
            (AudioQuality::Lossless, Some(960), "flac")
        } else if s.get("h").map(|v| !v.is_null()).unwrap_or(false) {
            (AudioQuality::High, Some(320), "mp3")
        } else {
            (AudioQuality::Standard, Some(128), "mp3")
        };

        Some(Track {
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
        })
    }

    /// 搜索真实歌手列表（返回头像、英文别名、单曲数与专辑数）
    pub async fn search_artists(
        &self,
        keyword: &str,
        limit: usize,
    ) -> Result<Vec<ArtistCard>, CoreError> {
        let kw = keyword.trim();
        if kw.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!(
            "https://music.163.com/api/search/get/web?s={}&type=100&limit={}",
            urlencoding::encode(kw),
            limit.clamp(1, 20)
        );
        let resp: Value = self
            .client
            .get(&url)
            .header("Referer", "https://music.163.com/")
            .send()
            .await?
            .json()
            .await?;

        let Some(arr) = resp.pointer("/result/artists").and_then(|v| v.as_array()) else {
            return Ok(Vec::new());
        };

        let mut list = Vec::with_capacity(arr.len());
        for a in arr {
            let Some(id_num) = a.get("id").and_then(|v| v.as_u64()) else {
                continue;
            };
            let name = clean_text(a.get("name").and_then(|v| v.as_str()).unwrap_or("未知歌手"));
            let alias = a
                .get("alias")
                .and_then(|v| v.as_array())
                .map(|xs| {
                    xs.iter()
                        .filter_map(|x| x.as_str())
                        .take(2)
                        .collect::<Vec<_>>()
                        .join(" / ")
                })
                .unwrap_or_default();
            let avatar_raw = a
                .get("img1v1Url")
                .or_else(|| a.get("picUrl"))
                .and_then(|v| v.as_str());
            let avatar_url = Self::normalize_pic(avatar_raw, "360y360");
            let music_count = a.get("musicSize").and_then(|v| v.as_u64()).unwrap_or(0);
            let album_count = a.get("albumSize").and_then(|v| v.as_u64()).unwrap_or(0);

            list.push(ArtistCard {
                id: id_num.to_string(),
                name,
                alias: clean_text(&alias),
                avatar_url,
                music_count,
                album_count,
            });
        }
        Ok(list)
    }

    /// 并发拉取真实歌手主页（高清写真 + 官方简介 + 50 首热度单曲 + 真实发行专辑墙）
    pub async fn fetch_artist_detail(&self, artist_id: &str) -> Result<ArtistDetail, CoreError> {
        let clean_id = artist_id.trim();
        let detail_url = format!("https://music.163.com/api/v1/artist/{clean_id}");
        let albums_url = format!("https://music.163.com/api/artist/albums/{clean_id}?limit=18");

        let detail_fut = async {
            self.client
                .get(&detail_url)
                .header("Referer", "https://music.163.com/")
                .send()
                .await?
                .json::<Value>()
                .await
        };
        let albums_fut = async {
            self.client
                .get(&albums_url)
                .header("Referer", "https://music.163.com/")
                .send()
                .await?
                .json::<Value>()
                .await
        };

        let (detail_res, albums_res) = tokio::join!(detail_fut, albums_fut);
        let detail_json = detail_res?;
        let Some(artist) = detail_json.get("artist").filter(|v| !v.is_null()) else {
            return Err(CoreError::Parse(format!("未找到歌手档案: {clean_id}")));
        };

        let id = artist
            .get("id")
            .and_then(|v| v.as_u64())
            .map(|n| n.to_string())
            .unwrap_or_else(|| clean_id.to_string());
        let name = clean_text(
            artist
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("未知歌手"),
        );
        let alias = artist
            .get("alias")
            .and_then(|v| v.as_array())
            .map(|xs| {
                xs.iter()
                    .filter_map(|x| x.as_str())
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_default();
        let avatar_url = Self::normalize_pic(
            artist
                .get("img1v1Url")
                .or_else(|| artist.get("picUrl"))
                .and_then(|v| v.as_str()),
            "500y500",
        );
        let cover_url = Self::normalize_pic(
            artist
                .get("picUrl")
                .or_else(|| artist.get("img1v1Url"))
                .and_then(|v| v.as_str()),
            "960y640",
        );
        let brief_desc = artist
            .get("briefDesc")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let music_count = artist
            .get("musicSize")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let album_count = artist
            .get("albumSize")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        let hot_tracks: Vec<Track> = detail_json
            .get("hotSongs")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| Self::parse_song_node(s, None, None))
                    .collect()
            })
            .unwrap_or_default();

        let albums: Vec<AlbumSummary> = albums_res
            .ok()
            .and_then(|v| v.get("hotAlbums").and_then(|a| a.as_array()).cloned())
            .map(|arr| {
                arr.iter()
                    .filter_map(|al| {
                        let aid = al.get("id").and_then(|v| v.as_u64())?.to_string();
                        let aname = clean_text(
                            al.get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("未知专辑"),
                        );
                        let artist_name = clean_text(
                            al.pointer("/artist/name")
                                .and_then(|v| v.as_str())
                                .unwrap_or(&name),
                        );
                        let cover = Self::normalize_pic(
                            al.get("picUrl").and_then(|v| v.as_str()),
                            "500y500",
                        );
                        let ts = al.get("publishTime").and_then(|v| v.as_i64()).unwrap_or(0);
                        let (publish_year, publish_date) = Self::format_publish_time(ts);
                        let track_count = al.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                        let company =
                            clean_text(al.get("company").and_then(|v| v.as_str()).unwrap_or(""));
                        Some(AlbumSummary {
                            id: aid,
                            name: aname,
                            artist_name,
                            cover_url: cover,
                            publish_year,
                            publish_date,
                            track_count,
                            company,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(ArtistDetail {
            id,
            name,
            alias: clean_text(&alias),
            avatar_url,
            cover_url,
            brief_desc,
            music_count,
            album_count,
            hot_tracks,
            albums,
        })
    }

    /// 按歌手名称智能匹配最准确的真实歌手 ID 并拉取完整主页
    pub async fn fetch_artist_by_name(&self, raw_name: &str) -> Result<ArtistDetail, CoreError> {
        // 清理合作歌手后缀，只提取用户点击的目标艺人名
        let clean_name = raw_name.trim();
        let candidates = self.search_artists(clean_name, 8).await?;
        let target_lower = clean_name.to_lowercase();

        let best = candidates
            .iter()
            .find(|c| c.name.to_lowercase() == target_lower)
            .or_else(|| {
                candidates
                    .iter()
                    .find(|c| c.alias.to_lowercase().contains(&target_lower))
            })
            .or_else(|| candidates.first())
            .ok_or_else(|| CoreError::Parse(format!("未找到歌手「{clean_name}」的档案")))?;

        self.fetch_artist_detail(&best.id).await
    }

    /// 拉取单张真实专辑的完整详情与全部可播曲目
    pub async fn fetch_album_detail(&self, album_id: &str) -> Result<AlbumDetail, CoreError> {
        let clean_id = album_id.trim();
        let url = format!("https://music.163.com/api/v1/album/{clean_id}");
        let json: Value = self
            .client
            .get(&url)
            .header("Referer", "https://music.163.com/")
            .send()
            .await?
            .json()
            .await?;

        let Some(album) = json.get("album").filter(|v| !v.is_null()) else {
            return Err(CoreError::Parse(format!("未找到专辑详情: {clean_id}")));
        };

        let id = album
            .get("id")
            .and_then(|v| v.as_u64())
            .map(|n| n.to_string())
            .unwrap_or_else(|| clean_id.to_string());
        let name = clean_text(
            album
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("未知专辑"),
        );
        let artist_name = clean_text(
            album
                .pointer("/artist/name")
                .and_then(|v| v.as_str())
                .unwrap_or("未知歌手"),
        );
        let raw_cover = album.get("picUrl").and_then(|v| v.as_str());
        let cover_url = Self::normalize_pic(raw_cover, "600y600");
        let ts = album
            .get("publishTime")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let (_, publish_date) = Self::format_publish_time(ts);
        let description = album
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();

        let tracks: Vec<Track> = json
            .get("songs")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| Self::parse_song_node(s, Some(&name), raw_cover))
                    .collect()
            })
            .unwrap_or_default();

        Ok(AlbumDetail {
            id,
            name,
            artist_name,
            cover_url,
            publish_date,
            description,
            tracks,
        })
    }

    /// 按歌词片段全文检索原曲（网易云 `type=1006` 歌词索引接口，返回曲目及命中的歌词片段）
    pub async fn search_by_lyrics(
        &self,
        lyric_query: &str,
        limit: usize,
    ) -> Result<Vec<LyricSearchHit>, CoreError> {
        let kw = lyric_query.trim();
        if kw.is_empty() {
            return Ok(Vec::new());
        }
        let body = format!(
            "s={}&type=1006&limit={}&offset=0",
            urlencoding::encode(kw),
            limit.clamp(1, 10)
        );
        let resp: Value = self
            .client
            .post("https://music.163.com/api/cloudsearch/pc")
            .header("Referer", "https://music.163.com/")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await?
            .json()
            .await?;

        let Some(songs) = resp.pointer("/result/songs").and_then(|v| v.as_array()) else {
            return Ok(Vec::new());
        };

        let mut hits = Vec::with_capacity(songs.len());
        for s in songs {
            let Some(track) = Self::parse_song_node(s, None, None) else {
                continue;
            };
            // 清理网易云高亮标签 <b>...</b>，保留前 4 条最贴合的原词片段供大模型核验
            let matched_lyrics: Vec<String> = s
                .get("lyrics")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str())
                        .map(|line| clean_text(&line.replace("<b>", "").replace("</b>", "")))
                        .filter(|line| !line.is_empty())
                        .take(4)
                        .collect()
                })
                .unwrap_or_default();
            hits.push(LyricSearchHit {
                track,
                matched_lyrics,
            });
        }

        Ok(hits)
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
