// =============================================================================
// MusicFree Tauri 2 桌面端原生外壳入口
// 职责：
//   - 启动本机 127.0.0.1 音频热缓存代理服务（边播边缓、单曲循环 0 流量、Range 瞬拖）；
//   - 暴露下一首静默预加载、无损歌曲一键下载、打开下载目录、缓存统计与清理原生命令；
//   - 提供自托管客户端版本读取与 SHA-256 校验一键覆盖安装更新命令。
// =============================================================================

mod audio_cache;

use std::fs;
use std::io::Write;
use std::process::Command;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;
use std::time::Duration;

use audio_cache::{
    AudioCacheManager, AudioCacheStats, DownloadTrackInput, DownloadTrackResult,
    DownloadedTrackRecord,
};
use futures::StreamExt;
use reqwest::Client;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, State};

/// 桌面端原生运行时共享状态（由 Tauri 托管生命周期）
struct DesktopNativeState {
    cache: AudioCacheManager,
    proxy_port: Arc<AtomicU16>,
}

/// 推送给前端的实时更新包下载进度载体
#[derive(Debug, Clone, Serialize)]
struct UpdateProgressPayload {
    downloaded: u64,
    total: u64,
    percent: u8,
}

/// 暴露给前端调用的运行环境信息命令
#[tauri::command]
fn get_runtime_info() -> serde_json::Value {
    serde_json::json!({
        "app": "MusicFree",
        "shell": "Tauri 2 + Rust",
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH
    })
}

/// 返回当前客户端内置语义化版本号（与 Cargo.toml / tauri.conf.json 严格一致）
#[tauri::command]
fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// 返回本机回环音频热缓存代理端口（未就绪时返回 0，前端平滑回退直连云端）
#[tauri::command]
fn get_local_audio_proxy_port(state: State<'_, DesktopNativeState>) -> u16 {
    state.proxy_port.load(Ordering::Relaxed)
}

/// 后台静默预加载下一首曲目到本地磁盘热缓存（实现 0ms 切歌与零重复云端流量）
#[tauri::command]
async fn preload_audio_track(
    state: State<'_, DesktopNativeState>,
    url: String,
    track_id: String,
    ext: String,
) -> Result<String, String> {
    let status = state.cache.preload_track(&url, &track_id, &ext).await?;
    Ok(status.to_string())
}

/// 下载单曲到用户本机「我的音乐\MusicFree」目录（实时向前端推送下载百分比与网速，命中热缓存则 2ms 秒拷）
#[tauri::command]
async fn download_track_to_disk(
    app: AppHandle,
    state: State<'_, DesktopNativeState>,
    input: DownloadTrackInput,
) -> Result<DownloadTrackResult, String> {
    state
        .cache
        .download_track(&input, |progress| {
            let _ = app.emit("track-download-progress", progress);
        })
        .await
}

/// 列出所有已下载到本地的歌曲清单（自动核验文件仍存在并兼容扫描目录存量音频）
#[tauri::command]
async fn list_downloaded_tracks(
    state: State<'_, DesktopNativeState>,
) -> Result<Vec<DownloadedTrackRecord>, String> {
    Ok(state.cache.list_downloaded_tracks().await)
}

/// 删除单首本地已下载歌曲文件并清理索引
#[tauri::command]
async fn delete_downloaded_track(
    state: State<'_, DesktopNativeState>,
    saved_path: String,
    track_id: Option<String>,
) -> Result<bool, String> {
    state
        .cache
        .delete_downloaded_track(&saved_path, track_id.as_deref())
        .await
}

/// 在系统资源管理器中打开并高亮选中某首已下载歌曲文件
#[tauri::command]
fn reveal_downloaded_file(
    state: State<'_, DesktopNativeState>,
    saved_path: String,
) -> Result<(), String> {
    let safe = state.cache.validate_reveal_path(&saved_path)?;
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(format!("/select,{}", safe.to_string_lossy()))
            .spawn()
            .map_err(|e| format!("打开资源管理器失败：{e}"))?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(parent) = safe.parent() {
            let _ = Command::new("open").arg(parent).spawn();
        }
    }
    Ok(())
}

/// 查询当前本地音频热缓存文件数量与磁盘占用
#[tauri::command]
async fn get_audio_cache_stats(
    state: State<'_, DesktopNativeState>,
) -> Result<AudioCacheStats, String> {
    Ok(state.cache.get_stats().await)
}

/// 一键清理本地音频热缓存（不影响已下载到「我的音乐\MusicFree」的歌曲）
#[tauri::command]
async fn clear_audio_cache(state: State<'_, DesktopNativeState>) -> Result<u64, String> {
    Ok(state.cache.clear_cache().await)
}

/// 在系统文件资源管理器中打开歌曲下载目录（`%USERPROFILE%\Music\MusicFree`）
#[tauri::command]
fn open_downloads_folder(state: State<'_, DesktopNativeState>) -> Result<String, String> {
    let dir = &state.cache.downloads_dir;
    fs::create_dir_all(dir).map_err(|e| format!("创建下载目录失败：{e}"))?;

    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("打开资源管理器失败：{e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("打开目录失败：{e}"))?;
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("打开目录失败：{e}"))?;
    }

    Ok(dir.to_string_lossy().to_string())
}

/// 严格校验更新安装包文件名，防止目录穿越或非法可执行文件名
fn is_safe_installer_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 120 || name.contains("..") {
        return false;
    }
    let valid_chars = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    let lower = name.to_lowercase();
    valid_chars && (lower.ends_with(".exe") || lower.ends_with(".msi"))
}

/// 原生流式下载云端新版安装包 -> SHA-256 校验 -> 自动拉起安装程序并优雅退出旧版进程
#[tauri::command]
async fn download_and_install_update(
    app: AppHandle,
    url: String,
    filename: String,
    expected_sha256: Option<String>,
) -> Result<(), String> {
    let clean_url = url.trim();
    if !clean_url.starts_with("http://") && !clean_url.starts_with("https://") {
        return Err("更新下载地址不合法".to_string());
    }
    let clean_name = filename.trim();
    if !is_safe_installer_name(clean_name) {
        return Err("安装包文件名不合法".to_string());
    }

    let client = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(300))
        .no_gzip()
        .no_brotli()
        .user_agent(format!("MusicFree-Desktop/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("初始化下载器失败：{e}"))?;

    let resp = client
        .get(clean_url)
        .send()
        .await
        .map_err(|e| format!("无法连接更新服务器：{e}"))?;

    if !resp.status().is_success() {
        return Err(format!("下载安装包失败（HTTP {}）", resp.status().as_u16()));
    }

    let total = resp.content_length().unwrap_or(0);
    let update_dir = std::env::temp_dir().join("MusicFree-Updates");
    fs::create_dir_all(&update_dir).map_err(|e| format!("创建临时更新目录失败：{e}"))?;
    let dest_path = update_dir.join(clean_name);

    let mut out_file =
        fs::File::create(&dest_path).map_err(|e| format!("创建本地安装包文件失败：{e}"))?;

    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_percent: u8 = 0;
    let mut byte_stream = resp.bytes_stream();

    while let Some(chunk_res) = byte_stream.next().await {
        let chunk = chunk_res.map_err(|e| {
            let _ = fs::remove_file(&dest_path);
            format!("下载安装包中途中断：{e}")
        })?;
        hasher.update(&chunk);
        out_file.write_all(&chunk).map_err(|e| {
            let _ = fs::remove_file(&dest_path);
            format!("写入本地安装包失败：{e}")
        })?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);

        let percent = downloaded
            .saturating_mul(100)
            .checked_div(total)
            .unwrap_or(0)
            .min(100) as u8;
        if percent != last_percent || downloaded == total {
            last_percent = percent;
            let _ = app.emit(
                "update-progress",
                UpdateProgressPayload {
                    downloaded,
                    total,
                    percent,
                },
            );
        }
    }

    out_file
        .flush()
        .map_err(|e| format!("刷新安装包文件失败：{e}"))?;
    drop(out_file);

    if let Some(expected) = expected_sha256
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let actual = hex::encode(hasher.finalize());
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = fs::remove_file(&dest_path);
            return Err("安装包 SHA-256 完整性校验未通过，请重试下载".to_string());
        }
    }

    let _ = app.emit(
        "update-progress",
        UpdateProgressPayload {
            downloaded,
            total: total.max(downloaded),
            percent: 100,
        },
    );

    Command::new(&dest_path)
        .spawn()
        .map_err(|e| format!("启动安装程序失败：{e}"))?;

    let app_handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(450));
        app_handle.exit(0);
    });

    Ok(())
}

/// 启动 Tauri 2 桌面应用、挂载本机音频热缓存代理并注册全部原生命令处理器
#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[allow(clippy::expect_used)] // 桌面主循环启动失败属于不可恢复错误
pub fn run() {
    let cache = AudioCacheManager::new();
    let proxy_port = Arc::new(AtomicU16::new(0));
    let cache_for_setup = cache.clone();
    let port_for_setup = proxy_port.clone();

    tauri::Builder::default()
        .manage(DesktopNativeState { cache, proxy_port })
        .setup(move |_app| {
            // 在 Tauri 内置 Tokio 运行时上异步拉起 127.0.0.1 音频热缓存代理
            tauri::async_runtime::spawn(async move {
                if let Ok(port) = audio_cache::spawn_local_audio_proxy(cache_for_setup).await {
                    port_for_setup.store(port, Ordering::Relaxed);
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_runtime_info,
            get_app_version,
            get_local_audio_proxy_port,
            preload_audio_track,
            download_track_to_disk,
            list_downloaded_tracks,
            delete_downloaded_track,
            reveal_downloaded_file,
            get_audio_cache_stats,
            clear_audio_cache,
            open_downloads_folder,
            download_and_install_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running MusicFree desktop");
}
