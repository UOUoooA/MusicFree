// =============================================================================
// 桌面端自托管版本分发与检查更新路由（/api/v1/app）
// 路由清单：
//   - GET  /api/v1/app/version              查询当前云端最新发布的客户端版本元信息
//   - GET  /api/v1/app/download/{filename}  64KB 流式高速下载新版安装包（严格防路径穿越）
//   - POST /api/v1/app/releases             管理员专属：流式上传新安装包、自动算 SHA-256 并发布
// 安全与资源亮点：
//   1. 发版接口实时回查数据库校验 role === 'admin'，普通用户绝对无法上传或篡改安装包；
//   2. 上传与下载全程采用 64KB 异步流式读写，2G 内存云主机毫无内存峰值压力；
//   3. 发布采用「临时文件写入 -> 校验 -> 原子重命名 latest.json」策略，避免半截文件污染线上，
//      并自动保留最近 3 个版本安装包清理旧文件，永不撑爆磁盘。
// =============================================================================

use std::path::{Path, PathBuf};
use std::time::Instant;

use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Extension, Path as AxumPath, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use futures::stream::{self, StreamExt};
use musicfree_types::{ApiResponse, AppReleaseInfo, AppVersionPayload};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::{AppError, AppResult};
use crate::middleware::auth::AuthUser;
use crate::middleware::request_id::RequestId;
use crate::repositories::user_repo;
use crate::state::AppState;

/// 允许上传的单安装包最大体积（80 MB，Tauri 安装包通常仅 4~10 MB）
const MAX_RELEASE_UPLOAD_BYTES: usize = 80 * 1024 * 1024;
/// 流式下载块大小（64 KB）
const DOWNLOAD_CHUNK_SIZE: usize = 64 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/version", get(get_latest_version))
        .route("/download/{filename}", get(download_release))
        .route(
            "/releases",
            post(upload_release).layer(DefaultBodyLimit::max(MAX_RELEASE_UPLOAD_BYTES)),
        )
}

#[derive(Debug, Deserialize)]
struct UploadReleaseParams {
    version: String,
    filename: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    force_update: bool,
}

/// 校验版本号是否为规范的语义化版本（如 `1.0.1` / `1.2.0`）
fn is_valid_semver(raw: &str) -> bool {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let parts: Vec<&str> = clean.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()))
}

/// 严格校验安装包文件名，彻底阻断 `../` 路径穿越与非法扩展名
fn is_safe_release_filename(name: &str) -> bool {
    if name.is_empty() || name.len() > 120 || name.contains("..") {
        return false;
    }
    let valid_chars = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    let lower = name.to_lowercase();
    let valid_ext = lower.ends_with(".exe") || lower.ends_with(".msi");
    valid_chars && valid_ext
}

/// 获取版本发布存储目录与 `latest.json` 路径
fn latest_manifest_path(releases_dir: &str) -> PathBuf {
    Path::new(releases_dir).join("latest.json")
}

/// 清理多余旧版安装包，只保留最新 3 个 `.exe`/`.msi` 文件以节省云盘空间
async fn prune_old_installers(dir: &Path, keep_filename: &str) {
    let Ok(mut rd) = fs::read_dir(dir).await else {
        return;
    };
    let mut files: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();
    while let Ok(Some(entry)) = rd.next_entry().await {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name == keep_filename || name == "latest.json" || name.ends_with(".tmp") {
            continue;
        }
        let lower = name.to_lowercase();
        if !lower.ends_with(".exe") && !lower.ends_with(".msi") {
            continue;
        }
        let mtime = entry
            .metadata()
            .await
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        files.push((path, mtime));
    }

    // 按修改时间倒序排列，保留除当前最新版外最近的 2 个历史包（共 3 个）
    files.sort_by_key(|(_, mtime)| std::cmp::Reverse(*mtime));
    for (old_path, _) in files.into_iter().skip(2) {
        let _ = fs::remove_file(old_path).await;
    }
}

/// GET /api/v1/app/version：公开接口，供所有客户端启动时静默检查更新
async fn get_latest_version(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
) -> AppResult<Json<ApiResponse<AppVersionPayload>>> {
    let start = Instant::now();
    let manifest_path = latest_manifest_path(&state.config.releases_dir);

    let payload = match fs::read_to_string(&manifest_path).await {
        Ok(raw) => match serde_json::from_str::<AppReleaseInfo>(&raw) {
            Ok(info) => {
                // 二次确认安装包文件真实存在于磁盘，避免返回死链
                let bin_path = Path::new(&state.config.releases_dir).join(&info.filename);
                if fs::try_exists(&bin_path).await.unwrap_or(false) {
                    AppVersionPayload {
                        has_release: true,
                        latest: Some(info),
                    }
                } else {
                    AppVersionPayload {
                        has_release: false,
                        latest: None,
                    }
                }
            }
            Err(_) => AppVersionPayload {
                has_release: false,
                latest: None,
            },
        },
        Err(_) => AppVersionPayload {
            has_release: false,
            latest: None,
        },
    };

    Ok(Json(
        ApiResponse::ok(payload, start.elapsed().as_millis() as u64, false)
            .with_request_id(req_id.0),
    ))
}

/// GET /api/v1/app/download/{filename}：流式高速下载新版安装包（64KB 分块零拷贝内存友好）
async fn download_release(
    State(state): State<AppState>,
    AxumPath(filename): AxumPath<String>,
) -> Response {
    if !is_safe_release_filename(&filename) {
        return (StatusCode::BAD_REQUEST, "非法文件名").into_response();
    }

    let file_path = Path::new(&state.config.releases_dir).join(&filename);
    let Ok(file) = fs::File::open(&file_path).await else {
        return (StatusCode::NOT_FOUND, "安装包不存在或已下架").into_response();
    };
    let size = file.metadata().await.map(|m| m.len()).unwrap_or(0);

    // 64KB 异步分块流，确保 2G 云主机多人并发下载安装包时内存依然平稳
    let byte_stream = stream::unfold(file, |mut f| async move {
        let mut buf = vec![0u8; DOWNLOAD_CHUNK_SIZE];
        match f.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<Bytes, std::io::Error>(Bytes::from(buf)), f))
            }
            Err(e) => Some((Err(e), f)),
        }
    });

    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .header(header::CACHE_CONTROL, "public, max-age=3600");

    if size > 0 {
        builder = builder.header(header::CONTENT_LENGTH, size.to_string());
    }

    builder
        .body(Body::from_stream(byte_stream))
        .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "stream error").into_response())
}

/// POST /api/v1/app/releases：管理员专属流式上传新版安装包并原子发布
async fn upload_release(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    auth_user: AuthUser,
    Query(params): Query<UploadReleaseParams>,
    body: Body,
) -> AppResult<Json<ApiResponse<AppReleaseInfo>>> {
    let start = Instant::now();

    // 1. 严格回查数据库确认当前账号确为管理员（既防越权，又让刚提权的管理员即时生效）
    let db_user = user_repo::find_by_id(&state.db, &auth_user.user_id)
        .await?
        .ok_or_else(|| AppError::Unauthorized("用户不存在或已失效".to_string()))?;
    if db_user.role != "admin" {
        return Err(AppError::Forbidden(
            "仅管理员有权发布客户端新版本".to_string(),
        ));
    }

    // 2. 校验语义化版本号与安装包文件名合法性
    let version = params
        .version
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    if !is_valid_semver(&version) {
        return Err(AppError::BadRequest(
            "版本号格式不正确，请使用三段式语义化版本（例如 1.1.0）".to_string(),
        ));
    }
    let filename = params.filename.trim().to_string();
    if !is_safe_release_filename(&filename) {
        return Err(AppError::BadRequest(
            "安装包文件名仅支持英文字母、数字、点、横杠与下划线，且必须以 .exe 或 .msi 结尾"
                .to_string(),
        ));
    }

    // 3. 确保发布目录存在，采用临时文件流式落盘 + 边写边算 SHA-256（零内存峰值）
    let dir = Path::new(&state.config.releases_dir);
    fs::create_dir_all(dir)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("创建发布目录失败：{e}")))?;

    let tmp_path = dir.join(format!("{filename}.uploading.tmp"));
    let final_path = dir.join(&filename);
    let mut out_file = fs::File::create(&tmp_path)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("创建临时安装包文件失败：{e}")))?;

    let mut hasher = Sha256::new();
    let mut total_bytes: u64 = 0;
    let mut data_stream = body.into_data_stream();

    while let Some(chunk_res) = data_stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                let _ = fs::remove_file(&tmp_path).await;
                return Err(AppError::BadRequest(format!("读取上传安装包流失败：{e}")));
            }
        };
        total_bytes = total_bytes.saturating_add(chunk.len() as u64);
        if total_bytes > MAX_RELEASE_UPLOAD_BYTES as u64 {
            let _ = fs::remove_file(&tmp_path).await;
            return Err(AppError::BadRequest(
                "安装包体积超过 80 MB 上限".to_string(),
            ));
        }
        hasher.update(&chunk);
        if let Err(e) = out_file.write_all(&chunk).await {
            let _ = fs::remove_file(&tmp_path).await;
            return Err(AppError::Internal(anyhow::anyhow!(
                "写入安装包文件失败：{e}"
            )));
        }
    }

    if total_bytes == 0 {
        let _ = fs::remove_file(&tmp_path).await;
        return Err(AppError::BadRequest("上传的安装包内容为空".to_string()));
    }

    out_file
        .flush()
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("刷新磁盘缓存失败：{e}")))?;
    drop(out_file);

    // 4. 原子切换到正式安装包文件名，并原子写入 latest.json 清单
    fs::rename(&tmp_path, &final_path)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("提交安装包文件失败：{e}")))?;

    let sha256 = hex::encode(hasher.finalize());
    let notes = if params.notes.trim().is_empty() {
        format!("MusicFree v{version} 体验优化与问题修复")
    } else {
        params.notes.trim().chars().take(1200).collect()
    };

    let release_info = AppReleaseInfo {
        version: version.clone(),
        notes,
        filename: filename.clone(),
        size_bytes: total_bytes,
        sha256,
        force_update: params.force_update,
        published_at: Utc::now(),
        download_path: format!("/api/v1/app/download/{filename}"),
    };

    let manifest_tmp = dir.join("latest.json.tmp");
    let manifest_final = latest_manifest_path(&state.config.releases_dir);
    let manifest_json = serde_json::to_string_pretty(&release_info)
        .map_err(|e| AppError::Internal(anyhow::anyhow!("序列化版本清单失败：{e}")))?;
    fs::write(&manifest_tmp, manifest_json)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("写入版本清单失败：{e}")))?;
    fs::rename(&manifest_tmp, &manifest_final)
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("更新版本清单失败：{e}")))?;

    // 5. 自动清理多余历史旧包，保持磁盘清爽
    prune_old_installers(dir, &filename).await;

    tracing::info!(
        admin = %db_user.username,
        version = %release_info.version,
        filename = %release_info.filename,
        size_bytes = release_info.size_bytes,
        "管理员已发布新版本客户端"
    );

    Ok(Json(
        ApiResponse::ok(release_info, start.elapsed().as_millis() as u64, false)
            .with_request_id(req_id.0),
    ))
}
