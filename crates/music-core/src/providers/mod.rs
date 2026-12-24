pub mod kuwo;
pub mod migu;
pub mod netease;
pub mod qq;

use std::future::Future;
use std::pin::Pin;

use musicfree_types::{AudioQuality, MusicSource, Track};

use crate::error::CoreError;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 统一音源提供者接口（面向 trait 扩展，未来可轻松热插拔新音源）
pub trait MusicProvider: Send + Sync {
    fn source(&self) -> MusicSource;

    fn search<'a>(&'a self, keyword: &'a str, limit: usize) -> BoxFuture<'a, Result<Vec<Track>, CoreError>>;

    fn resolve_stream<'a>(
        &'a self,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<(String, AudioQuality, String), CoreError>>;

    fn fetch_lyric<'a>(
        &'a self,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<(String, Option<String>), CoreError>>;
}
