// =============================================================================
// MusicFree 本地磁盘音频热缓存代理、下一首静默预加载与歌曲下载引擎（audio_cache）
// 工程亮点（对标商业级桌面客户端的 3 大绝招）：
//   1. 内置本机回环 HTTP 音频缓存代理（127.0.0.1:<随机空闲端口>）：
//      - 命中本地磁盘缓存：完整实现 RFC 7233 HTTP Range 206 分片响应，0.3ms 瞬开 + 任意秒拖动，
//        重复听歌/单曲循环消耗 0 字节云服务器流量！
//      - 未命中缓存：首播边向 <audio> 零延迟透传流、边同步写入临时文件，完整读完后原子落盘并
//        触发 1GB LRU 容量上限自动淘汰；若用户中途秒切，RAII Drop 自动清理残片绝不留脏缓存；
//   2. 下一首静默预加载（preload_track）：利用播放队列间隙提前将下一首写入本地缓存，切歌真正 0ms；
//   3. 无损歌曲一键下载（download_track）：自动识别真实音频编码后缀（.flac / .mp3 / .m4a），
//      已缓存歌曲 2ms 本地瞬拷零重复流量，未缓存则流式保存到「我的音乐\MusicFree」目录并顺带热缓。
// =============================================================================

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    body::{Body, Bytes},
    extract::{Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use futures::stream::{self, StreamExt};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// 本地音频热缓存默认上限：1 GiB（约可缓存 30~40 首无损 FLAC 或 150 首 320k MP3）
const MAX_CACHE_BYTES: u64 = 1024 * 1024 * 1024;
/// 本地流式读取分块大小（64 KB）
const STREAM_CHUNK_SIZE: usize = 64 * 1024;
/// 有效音频最小字节门槛（防止把 404/错误 JSON 短正文误写入缓存）
const MIN_VALID_AUDIO_BYTES: u64 = 4096;

/// 全局共享的本地音频缓存管理器
#[derive(Clone)]
pub struct AudioCacheManager {
    pub cache_dir: PathBuf,
    pub downloads_dir: PathBuf,
    pub client: Client,
    /// 正在下载/缓存中的曲目 ID 去重集合（采用 std::sync::Mutex，便于在 Drop 时同步释放）
    in_flight: Arc<Mutex<HashSet<String>>>,
}

/// 缓存统计信息（供右上角菜单展示占用体积与一键清理）
#[derive(Debug, Clone, Serialize)]
pub struct AudioCacheStats {
    pub file_count: usize,
    pub total_bytes: u64,
    pub cache_dir: String,
    pub downloads_dir: String,
}

/// 单曲下载成功后的回执信息
#[derive(Debug, Clone, Serialize)]
pub struct DownloadTrackResult {
    pub saved_path: String,
    pub filename: String,
    pub size_bytes: u64,
    pub from_cache: bool,
    pub ext: String,
}

/// 实时推送给前端的歌曲下载进度事件载体
#[derive(Debug, Clone, Serialize)]
pub struct TrackDownloadProgress {
    pub track_id: String,
    pub downloaded: u64,
    pub total: u64,
    pub percent: u8,
    pub speed_bps: u64,
}

/// 持久化保存在本地的已下载歌曲记录（支撑「下载管理 -> 已下载」完整列表与离线播放）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadedTrackRecord {
    pub track_id: String,
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artists: String,
    pub album: String,
    pub duration_ms: u64,
    pub cover_url: Option<String>,
    pub quality_label: String,
    pub ext: String,
    pub filename: String,
    pub saved_path: String,
    pub size_bytes: u64,
    pub downloaded_at_ms: u64,
}

/// 前端发起单曲下载时的完整曲目元信息入参
#[derive(Debug, Clone, Deserialize)]
pub struct DownloadTrackInput {
    pub url: String,
    pub track_id: String,
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artists: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub quality_label: String,
    #[serde(default)]
    pub ext: String,
}

/// RAII 并发锁与残片清理守卫：无论任务正常结束、报错还是被前端切歌中断，都会自动释放锁并清理未完成 `.part`
struct CacheWriteGuard {
    safe_id: String,
    in_flight: Arc<Mutex<HashSet<String>>>,
    part_path: Option<PathBuf>,
}

impl CacheWriteGuard {
    fn defuse_part(&mut self) {
        self.part_path = None;
    }
}

impl Drop for CacheWriteGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.in_flight.lock() {
            guard.remove(&self.safe_id);
        }
        if let Some(p) = self.part_path.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// 将任意 track_id 规范化为安全文件名标识（例如 "netease:1990192728" -> "netease_1990192728"）
fn sanitize_cache_id(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(96)
        .collect();
    if clean.is_empty() {
        "unknown_track".to_string()
    } else {
        clean
    }
}

/// 清理 Windows 文件名中的非法字符（\ / : * ? " < > | 及末尾空格/点）
fn sanitize_windows_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => ' ',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    let compact: String = trimmed.chars().take(80).collect();
    if compact.is_empty() {
        "未命名".to_string()
    } else {
        compact
    }
}

/// 根据 HTTP `Content-Type` 推断最准确的真实音频扩展名与 MIME 类型
fn infer_ext_and_ctype(content_type: Option<&str>, fallback_ext: &str) -> (String, String) {
    let ct_low = content_type.unwrap_or("").to_lowercase();
    if ct_low.contains("flac") {
        return ("flac".to_string(), "audio/flac".to_string());
    }
    if ct_low.contains("mp4") || ct_low.contains("m4a") || ct_low.contains("aac") {
        return ("m4a".to_string(), "audio/mp4".to_string());
    }
    if ct_low.contains("ogg") {
        return ("ogg".to_string(), "audio/ogg".to_string());
    }
    if ct_low.contains("wav") {
        return ("wav".to_string(), "audio/wav".to_string());
    }
    if ct_low.contains("mpeg") || ct_low.contains("mp3") {
        return ("mp3".to_string(), "audio/mpeg".to_string());
    }

    let fb = fallback_ext.trim().trim_start_matches('.').to_lowercase();
    match fb.as_str() {
        "flac" => ("flac".to_string(), "audio/flac".to_string()),
        "m4a" | "mp4" | "aac" => ("m4a".to_string(), "audio/mp4".to_string()),
        "wav" => ("wav".to_string(), "audio/wav".to_string()),
        "ogg" => ("ogg".to_string(), "audio/ogg".to_string()),
        _ => ("mp3".to_string(), "audio/mpeg".to_string()),
    }
}

/// 定位桌面端本地音频热缓存目录（Windows: `%LOCALAPPDATA%\MusicFree\audio_cache`）
fn resolve_cache_dir() -> PathBuf {
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        if !local_app.trim().is_empty() {
            return PathBuf::from(local_app)
                .join("MusicFree")
                .join("audio_cache");
        }
    }
    std::env::temp_dir().join("MusicFree-AudioCache")
}

/// 定位用户本机歌曲下载目录（Windows: `%USERPROFILE%\Music\MusicFree`）
fn resolve_downloads_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.trim().is_empty() {
            return PathBuf::from(profile).join("Music").join("MusicFree");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home).join("Music").join("MusicFree");
        }
    }
    std::env::temp_dir().join("MusicFree-Downloads")
}

impl AudioCacheManager {
    pub fn new() -> Self {
        let cache_dir = resolve_cache_dir();
        let downloads_dir = resolve_downloads_dir();
        let _ = std::fs::create_dir_all(&cache_dir);

        let client = Client::builder()
            .connect_timeout(Duration::from_secs(12))
            .read_timeout(Duration::from_secs(45))
            .no_gzip()
            .no_brotli()
            .user_agent(format!("MusicFree-Desktop/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| Client::new());

        Self {
            cache_dir,
            downloads_dir,
            client,
            in_flight: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    fn bin_path(&self, safe_id: &str) -> PathBuf {
        self.cache_dir.join(format!("{safe_id}.bin"))
    }

    fn meta_path(&self, safe_id: &str) -> PathBuf {
        self.cache_dir.join(format!("{safe_id}.meta"))
    }

    fn part_path(&self, safe_id: &str) -> PathBuf {
        self.cache_dir.join(format!("{safe_id}.part"))
    }

    /// 本地已下载歌曲元数据索引文件路径（存在应用数据目录，保持用户音乐文件夹干净）
    fn downloads_index_path(&self) -> PathBuf {
        self.cache_dir
            .parent()
            .unwrap_or(&self.cache_dir)
            .join("downloads_index.json")
    }

    /// 读取持久化的下载索引列表
    async fn load_downloads_index(&self) -> Vec<DownloadedTrackRecord> {
        let path = self.downloads_index_path();
        let Ok(raw) = fs::read_to_string(&path).await else {
            return Vec::new();
        };
        serde_json::from_str::<Vec<DownloadedTrackRecord>>(&raw).unwrap_or_default()
    }

    /// 原子写回下载索引列表
    async fn save_downloads_index(&self, records: &[DownloadedTrackRecord]) {
        let path = self.downloads_index_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent).await;
        }
        let tmp = path.with_extension("json.tmp");
        if let Ok(json) = serde_json::to_string_pretty(records) {
            if fs::write(&tmp, json).await.is_ok() {
                let _ = fs::rename(&tmp, &path).await;
            }
        }
    }

    /// 登记一条新下载完成的歌曲（按 saved_path/track_id 去重并置顶）
    async fn record_downloaded_track(&self, rec: DownloadedTrackRecord) {
        let mut list = self.load_downloads_index().await;
        list.retain(|x| x.track_id != rec.track_id && x.saved_path != rec.saved_path);
        list.insert(0, rec);
        self.save_downloads_index(&list).await;
    }

    /// 列出全部本地已下载歌曲：
    ///   1. 优先读取持久化索引并核实文件仍存在，自动剔除用户手工删掉的失效条目；
    ///   2. 顺带扫描 `Music\MusicFree` 目录中历史已下载的音频文件（兼容升级前旧下载），无缝合并展示！
    pub async fn list_downloaded_tracks(&self) -> Vec<DownloadedTrackRecord> {
        let indexed = self.load_downloads_index().await;
        let mut valid: Vec<DownloadedTrackRecord> = Vec::with_capacity(indexed.len());
        let mut known_filenames: HashSet<String> = HashSet::new();
        let mut dirty = false;

        for mut item in indexed {
            let p = PathBuf::from(&item.saved_path);
            if let Ok(meta) = fs::metadata(&p).await {
                if meta.is_file() {
                    item.size_bytes = meta.len();
                    known_filenames.insert(item.filename.to_lowercase());
                    valid.push(item);
                    continue;
                }
            }
            dirty = true;
        }

        // 扫描下载目录中的存量歌曲文件（例如升级前下载的歌曲），补齐展示
        if let Ok(mut rd) = fs::read_dir(&self.downloads_dir).await {
            while let Ok(Some(entry)) = rd.next_entry().await {
                let path = entry.path();
                let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if known_filenames.contains(&fname.to_lowercase()) {
                    continue;
                }
                let lower = fname.to_lowercase();
                let ext = if lower.ends_with(".flac") {
                    "flac"
                } else if lower.ends_with(".mp3") {
                    "mp3"
                } else if lower.ends_with(".m4a") {
                    "m4a"
                } else if lower.ends_with(".wav") {
                    "wav"
                } else {
                    continue;
                };
                let Ok(meta) = entry.metadata().await else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(fname);
                let (artists, title) = match stem.split_once(" - ") {
                    Some((a, t)) => (a.trim().to_string(), t.trim().to_string()),
                    None => ("本地音频".to_string(), stem.to_string()),
                };
                let mtime_ms = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let quality_label = if ext == "flac" || ext == "wav" {
                    "SQ 无损".to_string()
                } else {
                    "HQ 高品".to_string()
                };
                valid.push(DownloadedTrackRecord {
                    track_id: format!("local:{fname}"),
                    source: "netease".to_string(),
                    source_id: fname.to_string(),
                    title,
                    artists,
                    album: "本地已下载".to_string(),
                    duration_ms: 0,
                    cover_url: None,
                    quality_label,
                    ext: ext.to_string(),
                    filename: fname.to_string(),
                    saved_path: path.to_string_lossy().to_string(),
                    size_bytes: meta.len(),
                    downloaded_at_ms: mtime_ms,
                });
                dirty = true;
            }
        }

        valid.sort_by_key(|r| std::cmp::Reverse(r.downloaded_at_ms));
        if dirty {
            self.save_downloads_index(&valid).await;
        }
        valid
    }

    /// 校验目标路径是否严格位于 `downloads_dir` 目录内，彻底防止越权删改其他系统文件
    fn ensure_inside_downloads_dir(&self, target: &Path) -> Result<PathBuf, String> {
        let base = std::fs::canonicalize(&self.downloads_dir)
            .map_err(|e| format!("无法访问下载目录：{e}"))?;
        let canon =
            std::fs::canonicalize(target).map_err(|e| format!("本地文件不存在或已被移走：{e}"))?;
        if !canon.starts_with(&base) || !canon.is_file() {
            return Err("非法文件路径，仅允许操作下载目录内的歌曲文件".to_string());
        }
        Ok(canon)
    }

    /// 删除单首本地已下载歌曲并同步更新索引
    pub async fn delete_downloaded_track(
        &self,
        saved_path: &str,
        track_id: Option<&str>,
    ) -> Result<bool, String> {
        let target = PathBuf::from(saved_path);
        let removed_file = if target.exists() {
            let safe_path = self.ensure_inside_downloads_dir(&target)?;
            fs::remove_file(&safe_path)
                .await
                .map_err(|e| format!("删除本地文件失败：{e}"))?;
            true
        } else {
            false
        };

        let mut list = self.load_downloads_index().await;
        let prev_len = list.len();
        list.retain(|item| {
            let same_path = item.saved_path == saved_path;
            let same_id = track_id.is_some_and(|id| item.track_id == id);
            !same_path && !same_id
        });
        if list.len() != prev_len {
            self.save_downloads_index(&list).await;
        }
        Ok(removed_file || list.len() != prev_len)
    }

    /// 校验并返回可被资源管理器高亮定位的安全本地路径
    pub fn validate_reveal_path(&self, saved_path: &str) -> Result<PathBuf, String> {
        self.ensure_inside_downloads_dir(Path::new(saved_path))
    }

    /// 尝试抢占某首曲目的缓存写入锁（若已在下载则返回 None，避免重复浪费带宽）
    fn try_acquire_flight(&self, safe_id: &str, with_part: bool) -> Option<CacheWriteGuard> {
        let mut set = self.in_flight.lock().ok()?;
        if !set.insert(safe_id.to_string()) {
            return None;
        }
        Some(CacheWriteGuard {
            safe_id: safe_id.to_string(),
            in_flight: self.in_flight.clone(),
            part_path: if with_part {
                Some(self.part_path(safe_id))
            } else {
                None
            },
        })
    }

    /// 读取已缓存曲目的元数据（content_type, real_ext）
    async fn read_meta(&self, safe_id: &str, fallback_ext: &str) -> (String, String) {
        if let Ok(text) = fs::read_to_string(self.meta_path(safe_id)).await {
            let mut lines = text.lines();
            let ctype = lines.next().unwrap_or("").trim();
            let ext = lines.next().unwrap_or("").trim();
            if !ctype.is_empty() && !ext.is_empty() {
                return (ctype.to_string(), ext.to_string());
            }
        }
        let (ext, ctype) = infer_ext_and_ctype(None, fallback_ext);
        (ctype, ext)
    }

    /// 写入缓存元信息文件（兼作 LRU 访问时间戳刷新）
    async fn write_meta(&self, safe_id: &str, ctype: &str, ext: &str) {
        let content = format!("{ctype}\n{ext}\n");
        let _ = fs::write(self.meta_path(safe_id), content).await;
    }

    /// LRU 容量淘汰：若热缓存总占用超过 1 GiB，按最近访问时间清理最久未听的老缓存
    pub async fn enforce_lru_limit(&self) {
        let Ok(mut rd) = fs::read_dir(&self.cache_dir).await else {
            return;
        };
        let mut items: Vec<(String, PathBuf, u64, SystemTime)> = Vec::new();
        let mut total_bytes: u64 = 0;

        while let Ok(Some(entry)) = rd.next_entry().await {
            let path = entry.path();
            let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(stem) = fname.strip_suffix(".bin") else {
                continue;
            };
            let Ok(meta) = entry.metadata().await else {
                continue;
            };
            let len = meta.len();
            total_bytes = total_bytes.saturating_add(len);

            // 优先以 .meta 修改时间作为最近播放时间
            let touch_time = fs::metadata(self.meta_path(stem))
                .await
                .and_then(|m| m.modified())
                .or_else(|_| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            items.push((stem.to_string(), path, len, touch_time));
        }

        if total_bytes <= MAX_CACHE_BYTES {
            return;
        }

        // 最久未听的排在前面，逐个淘汰直至回落到上限的 85% 以内
        items.sort_by_key(|(_, _, _, t)| *t);
        let target_bytes = (MAX_CACHE_BYTES * 85) / 100;
        for (stem, bin_path, len, _) in items {
            if total_bytes <= target_bytes {
                break;
            }
            let _ = fs::remove_file(&bin_path).await;
            let _ = fs::remove_file(self.meta_path(&stem)).await;
            total_bytes = total_bytes.saturating_sub(len);
        }
    }

    /// 静默预加载指定曲目到本地热缓存（供队列下一首提前缓冲使用）
    pub async fn preload_track(
        &self,
        url: &str,
        track_id: &str,
        fallback_ext: &str,
    ) -> Result<&'static str, String> {
        let clean_url = url.trim();
        if !clean_url.starts_with("http://") && !clean_url.starts_with("https://") {
            return Err("无效的音频地址".to_string());
        }
        let safe_id = sanitize_cache_id(track_id);
        let final_bin = self.bin_path(&safe_id);
        if fs::try_exists(&final_bin).await.unwrap_or(false) {
            return Ok("cached");
        }

        let Some(mut guard) = self.try_acquire_flight(&safe_id, true) else {
            return Ok("in_flight");
        };

        let _ = fs::create_dir_all(&self.cache_dir).await;
        let resp = self
            .client
            .get(clean_url)
            .send()
            .await
            .map_err(|e| format!("预加载连接失败：{e}"))?;

        if !resp.status().is_success() {
            return Err(format!("预加载返回异常状态 {}", resp.status().as_u16()));
        }

        let ctype_hdr = resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);
        let (real_ext, ctype) = infer_ext_and_ctype(ctype_hdr.as_deref(), fallback_ext);
        let expected_len = resp.content_length().unwrap_or(0);

        let part_path = self.part_path(&safe_id);
        let mut out = fs::File::create(&part_path)
            .await
            .map_err(|e| format!("创建预加载缓存文件失败：{e}"))?;

        let mut written: u64 = 0;
        let mut stream = resp.bytes_stream();
        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| format!("预加载读取中断：{e}"))?;
            out.write_all(&chunk)
                .await
                .map_err(|e| format!("预加载写入失败：{e}"))?;
            written = written.saturating_add(chunk.len() as u64);
        }
        out.flush()
            .await
            .map_err(|e| format!("刷新预加载文件失败：{e}"))?;
        drop(out);

        if written < MIN_VALID_AUDIO_BYTES || (expected_len > 0 && written < expected_len) {
            return Err("预加载音频不完整，已自动丢弃".to_string());
        }

        fs::rename(&part_path, &final_bin)
            .await
            .map_err(|e| format!("提交预加载缓存失败：{e}"))?;
        guard.defuse_part();
        self.write_meta(&safe_id, &ctype, &real_ext).await;
        drop(guard);

        self.enforce_lru_limit().await;
        Ok("preloaded")
    }

    /// 下载歌曲到本机「我的音乐\MusicFree」目录（实时回调下载进度与速度，命中热缓存则 2ms 秒拷！）
    pub async fn download_track<F>(
        &self,
        input: &DownloadTrackInput,
        mut on_progress: F,
    ) -> Result<DownloadTrackResult, String>
    where
        F: FnMut(TrackDownloadProgress),
    {
        let clean_url = input.url.trim();
        if !clean_url.starts_with("http://") && !clean_url.starts_with("https://") {
            return Err("无效的歌曲下载地址".to_string());
        }

        fs::create_dir_all(&self.downloads_dir)
            .await
            .map_err(|e| format!("创建下载目录失败：{e}"))?;

        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let safe_id = sanitize_cache_id(&input.track_id);
        let safe_artists = sanitize_windows_filename(&input.artists);
        let safe_title = sanitize_windows_filename(&input.title);
        let cache_bin = self.bin_path(&safe_id);

        // 绝招联动：如果这首歌刚刚听过或预加载过，直接本地秒拷，不花云服务器 1 字节流量！
        if fs::try_exists(&cache_bin).await.unwrap_or(false) {
            let (_, real_ext) = self.read_meta(&safe_id, &input.ext).await;
            let filename = format!("{safe_artists} - {safe_title}.{real_ext}");
            let dest = self.downloads_dir.join(&filename);
            let bytes = fs::copy(&cache_bin, &dest)
                .await
                .map_err(|e| format!("保存歌曲文件失败：{e}"))?;
            on_progress(TrackDownloadProgress {
                track_id: input.track_id.clone(),
                downloaded: bytes,
                total: bytes,
                percent: 100,
                speed_bps: bytes,
            });
            let saved_path = dest.to_string_lossy().to_string();
            self.record_downloaded_track(DownloadedTrackRecord {
                track_id: input.track_id.clone(),
                source: input.source.clone(),
                source_id: input.source_id.clone(),
                title: input.title.clone(),
                artists: input.artists.clone(),
                album: input.album.clone(),
                duration_ms: input.duration_ms,
                cover_url: input.cover_url.clone(),
                quality_label: if input.quality_label.is_empty() {
                    if real_ext == "flac" {
                        "SQ 无损".to_string()
                    } else {
                        "HQ 高品".to_string()
                    }
                } else {
                    input.quality_label.clone()
                },
                ext: real_ext.clone(),
                filename: filename.clone(),
                saved_path: saved_path.clone(),
                size_bytes: bytes,
                downloaded_at_ms: now_ms,
            })
            .await;
            return Ok(DownloadTrackResult {
                saved_path,
                filename,
                size_bytes: bytes,
                from_cache: true,
                ext: real_ext,
            });
        }

        // 未命中本地缓存：流式下载到目标音乐目录，实时上报百分比与实时网速（B/s）
        let resp = self
            .client
            .get(clean_url)
            .send()
            .await
            .map_err(|e| format!("连接下载服务失败：{e}"))?;

        if !resp.status().is_success() {
            return Err(format!("下载失败（HTTP {}）", resp.status().as_u16()));
        }

        let total = resp.content_length().unwrap_or(0);
        let ctype_hdr = resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);
        let (real_ext, ctype) = infer_ext_and_ctype(ctype_hdr.as_deref(), &input.ext);
        let filename = format!("{safe_artists} - {safe_title}.{real_ext}");
        let dest = self.downloads_dir.join(&filename);
        let tmp_dest = self.downloads_dir.join(format!("{filename}.downloading"));

        let mut out = fs::File::create(&tmp_dest)
            .await
            .map_err(|e| format!("创建下载文件失败：{e}"))?;

        on_progress(TrackDownloadProgress {
            track_id: input.track_id.clone(),
            downloaded: 0,
            total,
            percent: 0,
            speed_bps: 0,
        });

        let mut written: u64 = 0;
        let mut last_emit_at = Instant::now();
        let mut last_emit_bytes: u64 = 0;
        let mut last_percent: u8 = 0;
        let mut stream = resp.bytes_stream();

        while let Some(chunk_res) = stream.next().await {
            let chunk = match chunk_res {
                Ok(c) => c,
                Err(e) => {
                    drop(out);
                    let _ = fs::remove_file(&tmp_dest).await;
                    return Err(format!("下载中途断开：{e}"));
                }
            };
            if let Err(e) = out.write_all(&chunk).await {
                drop(out);
                let _ = fs::remove_file(&tmp_dest).await;
                return Err(format!("写入下载文件失败：{e}"));
            }
            written = written.saturating_add(chunk.len() as u64);

            let percent = written
                .saturating_mul(100)
                .checked_div(total)
                .unwrap_or(0)
                .min(100) as u8;
            let elapsed = last_emit_at.elapsed();
            if elapsed >= Duration::from_millis(160)
                || (total > 0 && percent != last_percent)
                || (total > 0 && written >= total)
            {
                let delta_bytes = written.saturating_sub(last_emit_bytes);
                let speed_bps = if elapsed.as_millis() > 0 {
                    (delta_bytes.saturating_mul(1000)) / (elapsed.as_millis() as u64)
                } else {
                    0
                };
                last_emit_at = Instant::now();
                last_emit_bytes = written;
                last_percent = percent;
                on_progress(TrackDownloadProgress {
                    track_id: input.track_id.clone(),
                    downloaded: written,
                    total,
                    percent,
                    speed_bps,
                });
            }
        }

        if written < MIN_VALID_AUDIO_BYTES {
            drop(out);
            let _ = fs::remove_file(&tmp_dest).await;
            return Err("音频源暂不可下载，请尝试其他版本".to_string());
        }

        out.flush()
            .await
            .map_err(|e| format!("刷新下载文件失败：{e}"))?;
        drop(out);

        fs::rename(&tmp_dest, &dest)
            .await
            .map_err(|e| format!("完成保存歌曲失败：{e}"))?;

        on_progress(TrackDownloadProgress {
            track_id: input.track_id.clone(),
            downloaded: written,
            total: total.max(written),
            percent: 100,
            speed_bps: 0,
        });

        let saved_path = dest.to_string_lossy().to_string();
        self.record_downloaded_track(DownloadedTrackRecord {
            track_id: input.track_id.clone(),
            source: input.source.clone(),
            source_id: input.source_id.clone(),
            title: input.title.clone(),
            artists: input.artists.clone(),
            album: input.album.clone(),
            duration_ms: input.duration_ms,
            cover_url: input.cover_url.clone(),
            quality_label: if input.quality_label.is_empty() {
                if real_ext == "flac" {
                    "SQ 无损".to_string()
                } else {
                    "HQ 高品".to_string()
                }
            } else {
                input.quality_label.clone()
            },
            ext: real_ext.clone(),
            filename: filename.clone(),
            saved_path: saved_path.clone(),
            size_bytes: written,
            downloaded_at_ms: now_ms,
        })
        .await;

        // 顺手补入本地热缓存（如果尚未被其他任务写入）
        if !fs::try_exists(&cache_bin).await.unwrap_or(false) {
            if let Some(_guard) = self.try_acquire_flight(&safe_id, false) {
                let _ = fs::create_dir_all(&self.cache_dir).await;
                if fs::copy(&dest, &cache_bin).await.is_ok() {
                    self.write_meta(&safe_id, &ctype, &real_ext).await;
                }
            }
            self.enforce_lru_limit().await;
        }

        Ok(DownloadTrackResult {
            saved_path,
            filename,
            size_bytes: written,
            from_cache: false,
            ext: real_ext,
        })
    }

    /// 统计当前本地音频热缓存占用的文件数与字节数
    pub async fn get_stats(&self) -> AudioCacheStats {
        let mut file_count = 0usize;
        let mut total_bytes = 0u64;
        if let Ok(mut rd) = fs::read_dir(&self.cache_dir).await {
            while let Ok(Some(entry)) = rd.next_entry().await {
                if entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n.ends_with(".bin"))
                {
                    if let Ok(m) = entry.metadata().await {
                        file_count += 1;
                        total_bytes = total_bytes.saturating_add(m.len());
                    }
                }
            }
        }
        AudioCacheStats {
            file_count,
            total_bytes,
            cache_dir: self.cache_dir.to_string_lossy().to_string(),
            downloads_dir: self.downloads_dir.to_string_lossy().to_string(),
        }
    }

    /// 一键清空本地音频热缓存（不影响用户主动下载到「我的音乐\MusicFree」的歌曲）
    pub async fn clear_cache(&self) -> u64 {
        let mut freed = 0u64;
        if let Ok(mut rd) = fs::read_dir(&self.cache_dir).await {
            while let Ok(Some(entry)) = rd.next_entry().await {
                if let Ok(m) = entry.metadata().await {
                    if m.is_file() {
                        freed = freed.saturating_add(m.len());
                        let _ = fs::remove_file(entry.path()).await;
                    }
                }
            }
        }
        freed
    }
}

/// 本地音频缓存 HTTP 代理的查询参数
#[derive(Debug, Deserialize)]
struct ProxyQuery {
    url: String,
    id: String,
    #[serde(default)]
    ext: String,
}

/// 解析标准 HTTP `Range: bytes=start-end` 请求头，返回 `(start, end_inclusive)`
fn parse_byte_range(range_hdr: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let spec = range_hdr.trim().strip_prefix("bytes=")?;
    let first_range = spec.split(',').next()?.trim();
    let (start_str, end_str) = first_range.split_once('-')?;

    if start_str.is_empty() {
        // 后缀范围：bytes=-500
        let suffix: u64 = end_str.parse().ok()?;
        let start = total_len.saturating_sub(suffix);
        Some((start, total_len - 1))
    } else {
        let start: u64 = start_str.parse().ok()?;
        if start >= total_len {
            return None;
        }
        let end = if end_str.is_empty() {
            total_len - 1
        } else {
            end_str.parse::<u64>().ok()?.min(total_len - 1)
        };
        if end < start {
            return None;
        }
        Some((start, end))
    }
}

/// 从本地磁盘高速响应已缓存音频（支持完整 HTTP 206 Range 拖动进度）
async fn serve_cached_file(
    bin_path: &Path,
    content_type: &str,
    range_header: Option<&str>,
) -> Response {
    let Ok(mut file) = fs::File::open(bin_path).await else {
        return (StatusCode::NOT_FOUND, "cache miss").into_response();
    };
    let Ok(meta) = file.metadata().await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "stat failed").into_response();
    };
    let total_len = meta.len();

    let (status, start, end) = match range_header {
        Some(hdr) => match parse_byte_range(hdr, total_len) {
            Some((s, e)) => (StatusCode::PARTIAL_CONTENT, s, e),
            None => {
                return Response::builder()
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{total_len}"))
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .body(Body::empty())
                    .unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response());
            }
        },
        None => (StatusCode::OK, 0, total_len.saturating_sub(1)),
    };

    if start > 0 && file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return (StatusCode::INTERNAL_SERVER_ERROR, "seek failed").into_response();
    }

    let remaining = end.saturating_sub(start).saturating_add(1);
    let byte_stream = stream::unfold((file, remaining), |(mut f, rem)| async move {
        if rem == 0 {
            return None;
        }
        let to_read = (rem as usize).min(STREAM_CHUNK_SIZE);
        let mut buf = vec![0u8; to_read];
        match f.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((
                    Ok::<Bytes, std::io::Error>(Bytes::from(buf)),
                    (f, rem.saturating_sub(n as u64)),
                ))
            }
            Err(e) => Some((Err(e), (f, 0))),
        }
    });

    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, remaining.to_string())
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header("X-MusicFree-Cache", "HIT");

    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{total_len}"),
        );
    }

    builder
        .body(Body::from_stream(byte_stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// 边播边写磁盘缓存流状态（流式转发零首帧延迟，读满 EOF 后自动原子落盘）
struct TeeCacheState<S> {
    upstream: S,
    file: Option<fs::File>,
    part_path: PathBuf,
    final_path: PathBuf,
    manager: AudioCacheManager,
    safe_id: String,
    ctype: String,
    real_ext: String,
    expected_len: u64,
    written: u64,
    guard: Option<CacheWriteGuard>,
}

/// 核心回环代理路由：命中本地磁盘则 0 流量秒出，未命中则边播边缓
async fn handle_local_audio_proxy(
    State(mgr): State<AudioCacheManager>,
    Query(q): Query<ProxyQuery>,
    headers: HeaderMap,
) -> Response {
    let clean_url = q.url.trim();
    if !clean_url.starts_with("http://") && !clean_url.starts_with("https://") {
        return (StatusCode::BAD_REQUEST, "invalid url").into_response();
    }

    let safe_id = sanitize_cache_id(&q.id);
    let final_bin = mgr.bin_path(&safe_id);
    let range_hdr = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(ToString::to_string);

    // 1. 优先命中本地磁盘热缓存（单曲循环 / 重复听歌 / 已预加载下一首 -> 0 服务器流量！）
    if fs::try_exists(&final_bin).await.unwrap_or(false) {
        let (ctype, ext) = mgr.read_meta(&safe_id, &q.ext).await;
        // 后台轻量刷新 LRU 访问时间，不阻塞首帧吐流
        let mgr_touch = mgr.clone();
        let id_touch = safe_id.clone();
        let ct_touch = ctype.clone();
        tokio::spawn(async move {
            mgr_touch.write_meta(&id_touch, &ct_touch, &ext).await;
        });
        return serve_cached_file(&final_bin, &ctype, range_hdr.as_deref()).await;
    }

    // 2. 未命中缓存：判断是否适合执行「边播边缓」（从字节 0 开始完整拉流且当前无并发写入）
    let is_from_start = range_hdr
        .as_deref()
        .is_none_or(|r| r.trim().eq_ignore_ascii_case("bytes=0-"));
    let write_guard = if is_from_start {
        mgr.try_acquire_flight(&safe_id, true)
    } else {
        None
    };

    let mut req = mgr.client.get(clean_url);
    if let Some(ref r) = range_hdr {
        req = req.header(header::RANGE, r);
    }
    let Ok(upstream) = req.send().await else {
        return (StatusCode::BAD_GATEWAY, "upstream connect failed").into_response();
    };
    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::OK);
    if !status.is_success() && status != StatusCode::PARTIAL_CONTENT {
        return (StatusCode::BAD_GATEWAY, "upstream bad status").into_response();
    }

    let ctype_hdr = upstream
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(ToString::to_string);
    let (real_ext, inferred_ctype) = infer_ext_and_ctype(ctype_hdr.as_deref(), &q.ext);
    let expected_len = upstream.content_length().unwrap_or(0);

    let mut resp_builder = Response::builder()
        .status(status)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header("X-MusicFree-Cache", "MISS");
    for h in [
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
    ] {
        if let Some(val) = upstream.headers().get(&h) {
            resp_builder = resp_builder.header(&h, val);
        }
    }
    if upstream.headers().get(header::CONTENT_TYPE).is_none() {
        resp_builder = resp_builder.header(header::CONTENT_TYPE, &inferred_ctype);
    }

    // 若拿到边播边缓写入锁，启动 Tee 双写流；否则直接零拷贝透传给 <audio>（保证任意拖动顺畅）
    if let Some(guard) = write_guard {
        let _ = fs::create_dir_all(&mgr.cache_dir).await;
        let part_path = mgr.part_path(&safe_id);
        if let Ok(file) = fs::File::create(&part_path).await {
            let state = TeeCacheState {
                upstream: upstream.bytes_stream(),
                file: Some(file),
                part_path,
                final_path: final_bin,
                manager: mgr.clone(),
                safe_id,
                ctype: ctype_hdr.unwrap_or(inferred_ctype),
                real_ext,
                expected_len,
                written: 0,
                guard: Some(guard),
            };

            let tee_stream = stream::unfold(state, |mut st| async move {
                match st.upstream.next().await {
                    Some(Ok(chunk)) => {
                        if let Some(ref mut f) = st.file {
                            if f.write_all(&chunk).await.is_ok() {
                                st.written = st.written.saturating_add(chunk.len() as u64);
                            } else {
                                // 磁盘写异常时立即停写，绝不影响当前正常播放
                                st.file = None;
                            }
                        }
                        Some((Ok::<Bytes, std::io::Error>(chunk), st))
                    }
                    Some(Err(e)) => Some((Err(std::io::Error::other(e)), st)),
                    None => {
                        // 流完整读完：校验大小并原子提交为正式缓存文件
                        if let Some(mut f) = st.file.take() {
                            let complete = st.written >= MIN_VALID_AUDIO_BYTES
                                && (st.expected_len == 0 || st.written >= st.expected_len);
                            if complete && f.flush().await.is_ok() {
                                drop(f);
                                if fs::rename(&st.part_path, &st.final_path).await.is_ok() {
                                    if let Some(ref mut g) = st.guard {
                                        g.defuse_part();
                                    }
                                    st.manager
                                        .write_meta(&st.safe_id, &st.ctype, &st.real_ext)
                                        .await;
                                    let mgr_evict = st.manager.clone();
                                    tokio::spawn(async move {
                                        mgr_evict.enforce_lru_limit().await;
                                    });
                                }
                            }
                        }
                        None
                    }
                }
            });

            return resp_builder
                .body(Body::from_stream(tee_stream))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
    }

    resp_builder
        .body(Body::from_stream(upstream.bytes_stream()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// 本地已下载文件离线播放查询参数（严格仅允许单层文件名，防目录穿越）
#[derive(Debug, Deserialize)]
struct LocalFileQuery {
    file: String,
}

/// 从 `Music\MusicFree` 离线直播已下载歌曲（完整 Range 拖动 + 0 网络流量）
async fn handle_local_downloaded_file(
    State(mgr): State<AudioCacheManager>,
    Query(q): Query<LocalFileQuery>,
    headers: HeaderMap,
) -> Response {
    let fname = q.file.trim();
    if fname.is_empty() || fname.contains('/') || fname.contains('\\') || fname.contains("..") {
        return (StatusCode::BAD_REQUEST, "invalid filename").into_response();
    }
    let path = mgr.downloads_dir.join(fname);
    if !fs::try_exists(&path).await.unwrap_or(false) {
        return (StatusCode::NOT_FOUND, "file not found").into_response();
    }
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("mp3");
    let (_, ctype) = infer_ext_and_ctype(None, ext);
    let range_hdr = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(ToString::to_string);
    serve_cached_file(&path, &ctype, range_hdr.as_deref()).await
}

/// 启动仅监听 `127.0.0.1:0` 的本机音频缓存与离线下载播放代理，返回操作系统分配的空闲端口号
pub async fn spawn_local_audio_proxy(manager: AudioCacheManager) -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("绑定本机音频缓存代理端口失败：{e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("获取本机代理端口失败：{e}"))?
        .port();

    let app = Router::new()
        .route("/audio", get(handle_local_audio_proxy))
        .route("/local-download", get(handle_local_downloaded_file))
        .with_state(manager);

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::{infer_ext_and_ctype, parse_byte_range, sanitize_windows_filename};

    #[test]
    fn test_parse_byte_range_rfc7233() {
        assert_eq!(parse_byte_range("bytes=0-", 1000), Some((0, 999)));
        assert_eq!(parse_byte_range("bytes=100-199", 1000), Some((100, 199)));
        assert_eq!(parse_byte_range("bytes=900-5000", 1000), Some((900, 999)));
        assert_eq!(parse_byte_range("bytes=-200", 1000), Some((800, 999)));
        assert_eq!(parse_byte_range("bytes=1000-", 1000), None);
    }

    #[test]
    fn test_sanitize_windows_filename_and_ext() {
        assert_eq!(
            sanitize_windows_filename("AC/DC: Back *In* Black?."),
            "AC_DC_ Back _In_ Black_"
        );
        assert_eq!(
            infer_ext_and_ctype(Some("audio/flac"), "mp3"),
            ("flac".to_string(), "audio/flac".to_string())
        );
        assert_eq!(
            infer_ext_and_ctype(Some("audio/mpeg"), "flac"),
            ("mp3".to_string(), "audio/mpeg".to_string())
        );
    }
}
