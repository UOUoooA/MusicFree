pub mod kuwo;
pub mod migu;
pub mod netease;
pub mod qq;

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use futures::future::select_ok;
use musicfree_types::{AudioQuality, MusicSource, Track};
use reqwest::Client;

use crate::error::CoreError;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 并发竞速多个解析节点：谁先返回有效音频直链立刻返回，自动取消剩余慢节点！
pub async fn race_first_ok<T>(futs: Vec<BoxFuture<'_, Option<T>>>) -> Option<T> {
    if futs.is_empty() {
        return None;
    }
    let wrapped: Vec<BoxFuture<'_, Result<T, ()>>> = futs
        .into_iter()
        .map(|f| Box::pin(async move { f.await.ok_or(()) }) as BoxFuture<'_, Result<T, ()>>)
        .collect();
    select_ok(wrapped).await.ok().map(|(ok, _)| ok)
}

/// 统一音源提供者接口
pub trait MusicProvider: Send + Sync {
    fn source(&self) -> MusicSource;

    fn search<'a>(
        &'a self,
        keyword: &'a str,
        limit: usize,
    ) -> BoxFuture<'a, Result<Vec<Track>, CoreError>>;

    fn resolve_stream<'a>(
        &'a self,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<(String, AudioQuality, String), CoreError>>;

    fn fetch_lyric<'a>(
        &'a self,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<(String, Option<String>), CoreError>>;
}

/// 清洗搜索结果中的 HTML 实体与 Unicode 转义残留（如酷我的 &nbsp;、\\u0026）
pub fn clean_text(raw: &str) -> String {
    let mut s = raw
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("\\\\u0026", " / ")
        .replace("\\u0026", " / ")
        .replace("\\\\u002F", "/")
        .replace("\\u002F", "/");

    // 折叠多余空白
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for ch in s.trim().chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    s.clear();
    out
}

/// 快速校验解析出来的音频直链是否真实可播（排除 404/HTML 错误页/极短试听碎片）
pub async fn probe_audio_url(
    client: &Client,
    url: &str,
    referer: Option<&str>,
) -> Option<(String, Option<u64>)> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return None;
    }
    let mut req = client
        .get(url)
        .timeout(Duration::from_secs(5))
        .header("Range", "bytes=0-1");
    if let Some(r) = referer {
        req = req.header("Referer", r);
    }
    let resp = req.send().await.ok()?;
    let status = resp.status();
    if !status.is_success() && status.as_u16() != 206 {
        return None;
    }
    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    if ct.contains("text/html") || ct.contains("application/json") || ct.contains("text/plain") {
        return None;
    }
    // 解析总字节数（优先 Content-Range: bytes 0-1/12345678，否则 Content-Length）
    let total_bytes = resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|cr| cr.rsplit('/').next())
        .and_then(|n| n.parse::<u64>().ok())
        .or_else(|| {
            resp.headers()
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|n| n.parse::<u64>().ok())
        });

    // 小于 120KB 大概率是无效错误响应或极短试听，直接过滤
    if let Some(sz) = total_bytes {
        if sz < 120_000 {
            return None;
        }
    }

    let final_url = resp.url().to_string();
    Some((final_url, total_bytes))
}

/// 根据 URL 和体积推测格式与音质分级
pub fn infer_quality_and_ext(url: &str, bytes: Option<u64>) -> (AudioQuality, String) {
    let lower = url.to_lowercase();
    let ext = if lower.contains(".flac") {
        "flac"
    } else if lower.contains(".m4a") {
        "m4a"
    } else if lower.contains(".ogg") {
        "ogg"
    } else if lower.contains(".wav") {
        "wav"
    } else {
        "mp3"
    };
    let sz = bytes.unwrap_or(0);
    let q = if ext == "flac" || ext == "wav" {
        if sz >= 55_000_000 {
            AudioQuality::Master
        } else if sz >= 32_000_000 {
            AudioQuality::HiRes
        } else {
            AudioQuality::Lossless
        }
    } else if sz >= 6_500_000 {
        AudioQuality::High
    } else {
        AudioQuality::Standard
    };
    (q, ext.to_string())
}
