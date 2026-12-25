// =============================================================================
// Repository 数据访问层（纯 SQL CRUD，严禁混入 HTTP 状态码或业务编排）
//   - user_repo:     用户表（users）与会话表（user_sessions）
//   - playlist_repo: 曲目快照表（tracks）、歌单表（playlists）、歌单关联表（playlist_tracks）
// =============================================================================

pub mod ai_repo;
pub mod history_repo;
pub mod playlist_repo;
pub mod user_repo;
