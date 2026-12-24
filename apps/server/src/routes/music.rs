use std::time::Instant;

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use musicfree_types::{ApiResponse, LyricPayload, MusicSource, SearchResult, SourceInfo};
use serde::{Deserialize, Serialize};

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/sources", get(list_sources))
        .route("/search", get(search_tracks))
        .route("/stream/{source}/{id}", get(resolve_stream))
        .route("/play/{source}/{id}", get(proxy_audio_stream))
        .route("/lyric/{source}/{id}", get(fetch_lyric))
}

async fn list_sources(State(state): State<AppState>) -> Json<ApiResponse<Vec<SourceInfo>>> {
    Json(ApiResponse::ok(state.engine.list_sources(), 0, false))
}

#[derive(Debug, Deserialize)]
struct SearchParams {
    q: String,
    sources: Option<String>,
    limit: Option<usize>,
}

async fn search_tracks(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Json<ApiResponse<SearchResult>> {
    let start = Instant::now();
    let q = params.q.trim();
    if q.is_empty() {
        return Json(ApiResponse::err(400, "搜索关键词不能为空", 0));
    }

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
        sources.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",")
    };
    let cache_key = format!("mf:search:v2:{}:{}:{}", src_key, limit, q.to_lowercase());

    if let Some(cached) = state.cache.get(&cache_key).await {
        if let Ok(result) = serde_json::from_str::<SearchResult>(&cached) {
            return Json(ApiResponse::ok(result, start.elapsed().as_millis() as u64, true));
        }
    }

    let result = state.engine.search(q, &sources, limit).await;
    if result.total > 0 {
        if let Ok(serialized) = serde_json::to_string(&result) {
            state
                .cache
                .set(&cache_key, &serialized, Some(state.config.search_cache_ttl_secs))
                .await;
        }
    }

    Json(ApiResponse::ok(result, start.elapsed().as_millis() as u64, false))
}

#[derive(Debug, Serialize, Deserialize)]
struct StreamPayload {
    url: String,
    quality_label: String,
    ext: String,
}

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
            return Json(ApiResponse::ok(payload, start.elapsed().as_millis() as u64, true));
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
            Json(ApiResponse::ok(payload, start.elapsed().as_millis() as u64, false))
        }
        Err(e) => Json(ApiResponse::err(502, e.to_string(), start.elapsed().as_millis() as u64)),
    }
}

/// 音频流代理（自动透传 Range + 缓存失效自动重解析 + Referer 补全）
async fn proxy_audio_stream(
    State(state): State<AppState>,
    Path((source_str, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some(source) = MusicSource::from_str_loose(&source_str) else {
        return (StatusCode::BAD_REQUEST, "未知音源").into_response();
    };

    let cache_key = format!("mf:stream:v2:{}:{}", source.as_str(), id);
    let mut target_url = if let Some(cached) = state.cache.get(&cache_key).await {
        serde_json::from_str::<StreamPayload>(&cached).ok().map(|p| p.url)
    } else {
        None
    };

    let mut from_cache = target_url.is_some();
    if target_url.is_none() {
        match state.engine.resolve_stream(source, &id).await {
            Ok((u, q, ext)) => {
                let payload = StreamPayload {
                    url: u.clone(),
                    quality_label: q.label().to_string(),
                    ext,
                };
                if let Ok(s) = serde_json::to_string(&payload) {
                    state.cache.set(&cache_key, &s, Some(600)).await;
                }
                target_url = Some(u);
            }
            Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
        }
    }

    let referer = match source {
        MusicSource::Netease => "https://music.163.com/",
        MusicSource::Qq => "https://y.qq.com/",
        MusicSource::Kuwo => "https://www.kuwo.cn/",
        MusicSource::Migu => "https://h5.nf.migu.cn/",
    };

    let fetch_upstream = |u: &str| {
        let mut req = state.engine.http_client().get(u).header("Referer", referer);
        if let Some(range) = headers.get(header::RANGE) {
            req = req.header(header::RANGE, range);
        }
        req.send()
    };

    let mut upstream = match fetch_upstream(target_url.as_deref().unwrap_or("")).await {
        Ok(r) if r.status().is_success() || r.status().as_u16() == 206 => r,
        _ if from_cache => {
            // 缓存链接已失效，强制重新解析一次
            from_cache = false;
            match state.engine.resolve_stream(source, &id).await {
                Ok((u, q, ext)) => {
                    let payload = StreamPayload {
                        url: u.clone(),
                        quality_label: q.label().to_string(),
                        ext,
                    };
                    if let Ok(s) = serde_json::to_string(&payload) {
                        state.cache.set(&cache_key, &s, Some(600)).await;
                    }
                    match fetch_upstream(&u).await {
                        Ok(r) => r,
                        Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
                    }
                }
                Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
            }
        }
        Ok(r) => return (StatusCode::BAD_GATEWAY, format!("upstream {}", r.status())).into_response(),
        Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    };
    let _ = from_cache;

    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::OK);
    let mut resp_builder = Response::builder().status(status);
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
        resp_builder = resp_builder.header(header::CONTENT_TYPE, "audio/mpeg");
    }
    let _ = &mut upstream;

    let body = Body::from_stream(upstream.bytes_stream());
    resp_builder
        .body(body)
        .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "stream error").into_response())
}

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
            return Json(ApiResponse::ok(payload, start.elapsed().as_millis() as u64, true));
        }
    }

    match state.engine.fetch_lyric(source, &id).await {
        Ok(payload) => {
            if let Ok(s) = serde_json::to_string(&payload) {
                state.cache.set(&cache_key, &s, Some(3600)).await;
            }
            Json(ApiResponse::ok(payload, start.elapsed().as_millis() as u64, false))
        }
        Err(e) => Json(ApiResponse::err(502, e.to_string(), start.elapsed().as_millis() as u64)),
    }
}
