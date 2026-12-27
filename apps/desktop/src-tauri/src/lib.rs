// =============================================================================
// MusicFree Tauri 2 桌面端原生外壳入口
// 职责：
//   - 提供窗口基础能力与版本号读取（get_app_version）；
//   - 提供原生一键高速下载、SHA-256 完整性校验与自动拉起 NSIS 覆盖安装命令
//     （download_and_install_update），实时向前端推送下载进度百分比；
//   - 所有音乐检索、数据库、AI 与版本分发均解耦在独立云端后端服务中。
// =============================================================================

use std::fs;
use std::io::Write;
use std::process::Command;
use std::time::Duration;

use futures::StreamExt;
use reqwest::Client;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

/// 推送给前端的实时下载进度事件载体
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
    // 显式释放 Windows 文件句柄，避免拉起安装程序时发生文件占用锁
    drop(out_file);

    // 校验 SHA-256 摘要，彻底防止网络截断或损坏的安装包被运行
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

    // 拉起新版 Windows 安装程序
    Command::new(&dest_path)
        .spawn()
        .map_err(|e| format!("启动安装程序失败：{e}"))?;

    // 短暂延迟后优雅退出当前旧版本，确保安装程序顺畅覆盖程序文件
    let app_handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(450));
        app_handle.exit(0);
    });

    Ok(())
}

/// 启动 Tauri 2 桌面应用并注册全部原生命令处理器
#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[allow(clippy::expect_used)] // 桌面主循环启动失败属于不可恢复错误
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_runtime_info,
            get_app_version,
            download_and_install_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running MusicFree desktop");
}
