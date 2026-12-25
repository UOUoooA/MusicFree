// =============================================================================
// Service 业务编排层
// 职责：封装所有领域规则、参数校验、权限检查、密码加密与双 Token 签发，
//       让 Handler 层只专注 HTTP 协议转换，Repository 层只专注纯 SQL 读写。
// =============================================================================

pub mod ai_service;
pub mod artist_service;
pub mod auth_service;
pub mod discover_service;
pub mod history_service;
pub mod playlist_service;
