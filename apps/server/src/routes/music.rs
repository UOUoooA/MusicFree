// =============================================================================
// 音乐业务路由模块（/api/v1/music）
// 涵盖核心音乐接口：
//   - GET /sources             列出可用音源
//   - GET /search              多源并发搜索（接入 Redis / Moka 缓存）
//   - GET /stream/{source}/{id} 仅返回解析出的音频直链 JSON（便于调试与下载）
//   - GET /play/{source}/{id}   音频流反向代理（透传 Range 实现拖动进度 + 补全防盗链 Referer）
//   - GET /lyric/{source}/{id}  获取同步 LRC 歌词（缓存 1 小时）
// =============================================================================

use std::time::Instant;

use axum::{
    body::Body,
    extract::{Extension, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use musicfree_types::{
    AlbumDetail, ApiResponse, ArtistCard, ArtistDetail, DiscoverPayload, LyricPayload, MusicSource,
    SearchResult, SourceInfo,
};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::middleware::auth::OptionalAuthUser;
use crate::middleware::rate_limit::{check_rate_limit, resolve_subject};
use crate::middleware::request_id::RequestId;
use crate::services::{artist_service, discover_service};
use crate::state::AppState;

/// 挂载音乐模块全部子路由
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/sources", get(list_sources))
        .route("/discover", get(discover_feed))
        .route("/search", get(search_tracks))
        .route("/artists/search", get(search_artists))
        .route("/artists/by-name", get(get_artist_by_name))
        .route("/artists/{id}", get(get_artist_detail))
        .route("/albums/{id}", get(get_album_detail))
        .route("/stream/{source}/{id}", get(resolve_stream))
        .route("/play/{source}/{id}", get(proxy_audio_stream))
        .route("/lyric/{source}/{id}", get(fetch_lyric))
}

#[derive(Debug, Deserialize)]
struct ArtistSearchParams {
    q: String,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct ArtistByNameParams {
    name: String,
}

/// GET /api/v1/music/artists/search：搜索真实歌手卡片
async fn search_artists(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    Query(params): Query<ArtistSearchParams>,
) -> AppResult<Json<ApiResponse<Vec<ArtistCard>>>> {
    let start = Instant::now();
    let (list, cache_hit) =
        artist_service::search_artists(&state, &params.q, params.limit.unwrap_or(5)).await?;
    Ok(Json(
        ApiResponse::ok(list, start.elapsed().as_millis() as u64, cache_hit)
            .with_request_id(req_id.0),
    ))
}

/// GET /api/v1/music/artists/by-name?name=陶喆：按歌手名智能匹配并直达真实歌手主页
async fn get_artist_by_name(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    Query(params): Query<ArtistByNameParams>,
) -> AppResult<Json<ApiResponse<ArtistDetail>>> {
    let start = Instant::now();
    let (detail, cache_hit) = artist_service::get_artist_by_name(&state, &params.name).await?;
    Ok(Json(
        ApiResponse::ok(detail, start.elapsed().as_millis() as u64, cache_hit)
            .with_request_id(req_id.0),
    ))
}

/// GET /api/v1/music/artists/{id}：按歌手 ID 获取完整歌手主页
async fn get_artist_detail(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> AppResult<Json<ApiResponse<ArtistDetail>>> {
    let start = Instant::now();
    let (detail, cache_hit) = artist_service::get_artist_detail(&state, &id).await?;
    Ok(Json(
        ApiResponse::ok(detail, start.elapsed().as_millis() as u64, cache_hit)
            .with_request_id(req_id.0),
    ))
}

/// GET /api/v1/music/albums/{id}：获取单张发行专辑的全部真实曲目
async fn get_album_detail(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    Path(id): Path<String>,
) -> AppResult<Json<ApiResponse<AlbumDetail>>> {
    let start = Instant::now();
    let (detail, cache_hit) = artist_service::get_album_detail(&state, &id).await?;
    Ok(Json(
        ApiResponse::ok(detail, start.elapsed().as_millis() as u64, cache_hit)
            .with_request_id(req_id.0),
    ))
}

/// 发现页查询参数：支持「为你推荐」(`hero_batch`) 与「精选唱片」(`batch`) 独立换一批
#[derive(Debug, Deserialize)]
struct DiscoverParams {
    batch: Option<u8>,
    hero_batch: Option<u8>,
}

/// 获取首页三层真实唱片画廊（已登录自动融合听歌画像个性化推荐，毫秒级画像指纹缓存）
async fn discover_feed(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    OptionalAuthUser(user): OptionalAuthUser,
    Query(params): Query<DiscoverParams>,
) -> Json<ApiResponse<DiscoverPayload>> {
    let start = Instant::now();
    let (payload, cache_hit) = discover_service::get_discover_feed(
        &state,
        user.as_ref().map(|u| u.user_id.as_str()),
        params.batch.unwrap_or(0),
        params.hero_batch.unwrap_or(0),
    )
    .await;
    Json(
        ApiResponse::ok(payload, start.elapsed().as_millis() as u64, cache_hit)
            .with_request_id(req_id.0),
    )
}

/// 返回后端支持的所有音源列表
async fn list_sources(State(state): State<AppState>) -> Json<ApiResponse<Vec<SourceInfo>>> {
    Json(ApiResponse::ok(state.engine.list_sources(), 0, false))
}

/// 搜索接口查询参数：例如 `?q=孙燕姿&sources=netease,qq&limit=10`
#[derive(Debug, Deserialize)]
struct SearchParams {
    q: String,
    sources: Option<String>,
    limit: Option<usize>,
}

/// 多源并发搜歌（含 Redis/内存限流 + 二级缓存 + 空结果短缓存防穿透）
async fn search_tracks(
    State(state): State<AppState>,
    Extension(req_id): Extension<RequestId>,
    OptionalAuthUser(user): OptionalAuthUser,
    headers: HeaderMap,
    Query(params): Query<SearchParams>,
) -> AppResult<Json<ApiResponse<SearchResult>>> {
    let start = Instant::now();
    let q = params.q.trim();
    if q.is_empty() {
        return Err(AppError::BadRequest("搜索关键词不能为空".to_string()));
    }

    // 搜歌频率保护：防止脚本高频刷爆上游音源接口
    let subject = resolve_subject(&headers, user.as_ref().map(|u| u.user_id.as_str()));
    check_rate_limit(
        &state,
        "search",
        &subject,
        state.config.rate_limit_search_per_min,
        60,
        "搜歌太快啦，请稍作休息",
    )
    .await?;

    // 解析逗号分隔的音源列表，未传则默认搜索全部 4 个音源
    let sources: Vec<MusicSource> = params
        .sources
        .as_deref()
        .map(|s| {
            s.split(',')
                .filter_map(MusicSource::from_str_loose)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let limit = params.limit.unwrap_or(10).clamp(1, 25);
    let src_key = if sources.is_empty() {
        "all".to_string()
    } else {
        sources
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join(",")
    };
    // 构造规范化缓存 Key（相同条件重复搜索可在 1ms 内直接返回）
    let cache_key = format!("mf:search:v2:{}:{}:{}", src_key, limit, q.to_lowercase());

    // 1. 先查缓存，命中时响应里标记 cache_hit = true
    if let Some(cached) = state.cache.get(&cache_key).await {
        if let Ok(result) = serde_json::from_str::<SearchResult>(&cached) {
            return Ok(Json(
                ApiResponse::ok(result, start.elapsed().as_millis() as u64, true)
                    .with_request_id(req_id.0),
            ));
        }
    }

    // 2. 缓存未命中，触发 Rust 多源异步并发引擎
    let result = state.engine.search(q, &sources, limit).await;
    if let Ok(serialized) = serde_json::to_string(&result) {
        // 防缓存穿透：有结果按配置缓存 5 分钟，空结果也短缓存 30 秒避免恶意词反复穿透上游
        let ttl = if result.total > 0 {
            state.config.search_cache_ttl_secs
        } else {
            30
        };
        state.cache.set(&cache_key, &serialized, Some(ttl)).await;
    }

    Ok(Json(
        ApiResponse::ok(result, start.elapsed().as_millis() as u64, false)
            .with_request_id(req_id.0),
    ))
}

/// 缓存与返回音频直链的精简载体
#[derive(Debug, Serialize, Deserialize)]
struct StreamPayload {
    url: String,
    quality_label: String,
    ext: String,
}

/// 解析并返回歌曲直链元信息（缓存 10 分钟，避免频繁重复打第三方解析节点）
async fn resolve_stream(
    State(state): State<AppState>,
    Path((source_str, id)): Path<(String, String)>,
) -> Json<ApiResponse<StreamPayload>> {
    let start = Instant::now();
    let Some(source) = MusicSource::from_str_loose(&source_str) else {
        return Json(ApiResponse::err(400, format!("未知音源: {source_str}"), 0));
    };

    let cache_key = format!("mf:stream:v2:{}:{}", source.as_str(), id);
    if let Some(cached) = state.cache.get(&cache_key).await {
        if let Ok(payload) = serde_json::from_str::<StreamPayload>(&cached) {
            return Json(ApiResponse::ok(
                payload,
                start.elapsed().as_millis() as u64,
                true,
            ));
        }
    }

    match state.engine.resolve_stream(source, &id).await {
        Ok((url, quality, ext)) => {
            let payload = StreamPayload {
                url,
                quality_label: quality.label().to_string(),
                ext,
            };
            if let Ok(serialized) = serde_json::to_string(&payload) {
                state.cache.set(&cache_key, &serialized, Some(600)).await;
            }
            Json(ApiResponse::ok(
                payload,
                start.elapsed().as_millis() as u64,
                false,
            ))
        }
        Err(e) => Json(ApiResponse::err(
            502,
            e.to_string(),
            start.elapsed().as_millis() as u64,
        )),
    }
}

/// 音频流反向代理：
/// 为什么要走后端代理而不让前端 `<audio>` 直接连上游？
///   1. 上游音源常校检 `Referer` 头，前端直接请求会报 403 防盗链；
///   2. 透传客户端的 `Range` 请求头，支持毫秒级拖动音频进度条；
///   3. 采用零拷贝异步流式转发（`Body::from_stream`），边下边播，不占用服务端内存；
///   4. 如果缓存里的旧直链过期失效，后端会自动重新解析一次再继续转发。
async fn proxy_audio_stream(
    State(state): State<AppState>,
    Path((source_str, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some(source) = MusicSource::from_str_loose(&source_str) else {
        return (StatusCode::BAD_REQUEST, "未知音源").into_response();
    };

    // 优先读直链缓存（同时取出真实探测出的音频格式 ext，防止上游返回笼统 MIME 导致无损被误判为 mp3）
    let cache_key = format!("mf:stream:v2:{}:{}", source.as_str(), id);
    let cached_payload = if let Some(cached) = state.cache.get(&cache_key).await {
        serde_json::from_str::<StreamPayload>(&cached).ok()
    } else {
        None
    };

    let mut target_url = cached_payload.as_ref().map(|p| p.url.clone());
    let mut resolved_ext = cached_payload
        .as_ref()
        .map(|p| p.ext.clone())
        .unwrap_or_default();

    let mut from_cache = target_url.is_some();
    if target_url.is_none() {
        match state.engine.resolve_stream(source, &id).await {
            Ok((u, q, ext)) => {
                let payload = StreamPayload {
                    url: u.clone(),
                    quality_label: q.label().to_string(),
                    ext: ext.clone(),
                };
                if let Ok(s) = serde_json::to_string(&payload) {
                    state.cache.set(&cache_key, &s, Some(600)).await;
                }
                target_url = Some(u);
                resolved_ext = ext;
            }
            Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
        }
    }

    // 按音源补齐对应官网 Referer，绕过防盗链拦截
    let referer = match source {
        MusicSource::Netease => "https://music.163.com/",
        MusicSource::Qq => "https://y.qq.com/",
        MusicSource::Kuwo => "https://www.kuwo.cn/",
        MusicSource::Migu => "https://h5.nf.migu.cn/",
    };

    // 使用无总时长上限的长流专用客户端（stream_http_client），彻底杜绝 20~60MB 无损文件在 10 秒处被截断！
    let fetch_upstream = |u: &str| {
        let mut req = state
            .engine
            .stream_http_client()
            .get(u)
            .header("Referer", referer);
        if let Some(range) = headers.get(header::RANGE) {
            req = req.header(header::RANGE, range);
        }
        req.send()
    };

    // 若命中缓存的旧直链失效，自动触发一次强制重解析兜底
    let mut upstream = match fetch_upstream(target_url.as_deref().unwrap_or("")).await {
        Ok(r) if r.status().is_success() || r.status().as_u16() == 206 => r,
        _ if from_cache => {
            from_cache = false;
            match state.engine.resolve_stream(source, &id).await {
                Ok((u, q, ext)) => {
                    let payload = StreamPayload {
                        url: u.clone(),
                        quality_label: q.label().to_string(),
                        ext: ext.clone(),
                    };
                    if let Ok(s) = serde_json::to_string(&payload) {
                        state.cache.set(&cache_key, &s, Some(600)).await;
                    }
                    resolved_ext = ext;
                    match fetch_upstream(&u).await {
                        Ok(r) => r,
                        Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
                    }
                }
                Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
            }
        }
        Ok(r) => {
            return (StatusCode::BAD_GATEWAY, format!("upstream {}", r.status())).into_response()
        }
        Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    };
    let _ = from_cache;

    // 透传核心音频响应头（Content-Length / Content-Range / Accept-Ranges），并校正真实的 Content-Type
    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::OK);
    let mut resp_builder = Response::builder().status(status);
    for h in [
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
    ] {
        if let Some(val) = upstream.headers().get(&h) {
            resp_builder = resp_builder.header(&h, val);
        }
    }
    let corrected_ctype = match resolved_ext.to_lowercase().as_str() {
        "flac" => Some("audio/flac"),
        "m4a" | "mp4" => Some("audio/mp4"),
        "wav" => Some("audio/wav"),
        _ => None,
    };
    if let Some(ct) = corrected_ctype {
        resp_builder = resp_builder.header(header::CONTENT_TYPE, ct);
    } else if let Some(val) = upstream.headers().get(header::CONTENT_TYPE) {
        resp_builder = resp_builder.header(header::CONTENT_TYPE, val);
    } else {
        resp_builder = resp_builder.header(header::CONTENT_TYPE, "audio/mpeg");
    }
    let _ = &mut upstream;

    // 以流式 Body 直接返回，边下载边推给桌面端播放器
    let body = Body::from_stream(upstream.bytes_stream());
    resp_builder
        .body(body)
        .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "stream error").into_response())
}

/// 获取同步 LRC 歌词（歌词几乎不变，缓存 1 小时）
async fn fetch_lyric(
    State(state): State<AppState>,
    Path((source_str, id)): Path<(String, String)>,
) -> Json<ApiResponse<LyricPayload>> {
    let start = Instant::now();
    let Some(source) = MusicSource::from_str_loose(&source_str) else {
        return Json(ApiResponse::err(400, format!("未知音源: {source_str}"), 0));
    };

    let cache_key = format!("mf:lyric:v2:{}:{}", source.as_str(), id);
    if let Some(cached) = state.cache.get(&cache_key).await {
        if let Ok(payload) = serde_json::from_str::<LyricPayload>(&cached) {
            return Json(ApiResponse::ok(
                payload,
                start.elapsed().as_millis() as u64,
                true,
            ));
        }
    }

    match state.engine.fetch_lyric(source, &id).await {
        Ok(payload) => {
            if let Ok(s) = serde_json::to_string(&payload) {
                state.cache.set(&cache_key, &s, Some(3600)).await;
            }
            Json(ApiResponse::ok(
                payload,
                start.elapsed().as_millis() as u64,
                false,
            ))
        }
        Err(e) => Json(ApiResponse::err(
            502,
            e.to_string(),
            start.elapsed().as_millis() as u64,
        )),
    }
}
