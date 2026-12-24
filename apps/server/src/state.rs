use std::time::Instant;

use musicfree_core::MusicEngine;

use crate::cache::CacheService;
use crate::config::AppConfig;
use crate::db::Database;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub engine: MusicEngine,
    pub db: Database,
    pub cache: CacheService,
    pub started_at: Instant,
}
