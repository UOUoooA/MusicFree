-- =============================================================================
-- MusicFree 核心表结构初始化迁移脚本（SQLite 方言 · 版本 0001）
-- 覆盖 7 大核心业务表（含 AI 对话表与预留索引），严格遵守企业级 SQL 规范：
--   - 所有表使用全小写蛇形复数命名；
--   - 业务主键统一使用 UUID 文本，与 PostgreSQL 保持 100% 语义一致；
--   - 时间字段统一存储 RFC3339 UTC 字符串。
-- =============================================================================

-- 1. 用户账号核心表
CREATE TABLE IF NOT EXISTS users (
  id TEXT PRIMARY KEY,
  username TEXT NOT NULL UNIQUE,
  email TEXT NOT NULL UNIQUE,
  password_hash TEXT NOT NULL,
  nickname TEXT NOT NULL,
  avatar_url TEXT,
  role TEXT NOT NULL DEFAULT 'user',
  status TEXT NOT NULL DEFAULT 'active',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

-- 2. 登录会话 / Refresh Token 表（支持多端管理与主动踢下线，仅存 SHA-256 哈希）
CREATE TABLE IF NOT EXISTS user_sessions (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  refresh_token_hash TEXT NOT NULL UNIQUE,
  device_name TEXT NOT NULL DEFAULT 'Unknown Device',
  ip_address TEXT NOT NULL DEFAULT '',
  expires_at TEXT NOT NULL,
  revoked_at TEXT,
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_user_sessions_user ON user_sessions(user_id, revoked_at, expires_at);

-- 3. 曲目元数据快照中心表（按需懒写入：仅存储用户互动过的歌曲，绝不存短期播放直链）
CREATE TABLE IF NOT EXISTS tracks (
  id TEXT PRIMARY KEY,
  source TEXT NOT NULL,
  source_id TEXT NOT NULL,
  title TEXT NOT NULL,
  artists TEXT NOT NULL,
  album TEXT NOT NULL DEFAULT '',
  duration_ms INTEGER NOT NULL DEFAULT 0,
  cover_url TEXT,
  quality_label TEXT NOT NULL DEFAULT '标准',
  ext TEXT NOT NULL DEFAULT 'mp3',
  ai_tags_json TEXT,
  updated_at TEXT NOT NULL,
  UNIQUE(source, source_id)
);

-- 4. 歌单表（统一承载系统默认「我喜欢」歌单与用户自建歌单）
CREATE TABLE IF NOT EXISTS playlists (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  cover_url TEXT,
  is_favorite INTEGER NOT NULL DEFAULT 0,
  is_public INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_playlists_user ON playlists(user_id, is_favorite);

-- 5. 歌单与曲目多对多关联表
CREATE TABLE IF NOT EXISTS playlist_tracks (
  playlist_id TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
  track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
  sort_order INTEGER NOT NULL DEFAULT 0,
  added_at TEXT NOT NULL,
  PRIMARY KEY (playlist_id, track_id)
);
CREATE INDEX IF NOT EXISTS idx_playlist_tracks_order ON playlist_tracks(playlist_id, sort_order, added_at DESC);

-- 6. 播放历史表（为后续 AI 音乐口味画像与年度报告沉淀原始数据）
CREATE TABLE IF NOT EXISTS play_histories (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
  played_ms INTEGER NOT NULL DEFAULT 0,
  played_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_play_histories_user_time ON play_histories(user_id, played_at DESC);

-- 7. AI 对话会话与消息表（记录多轮上下文与大模型 Token 成本审计）
CREATE TABLE IF NOT EXISTS ai_conversations (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  title TEXT NOT NULL,
  model TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ai_conversations_user ON ai_conversations(user_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS ai_messages (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  conversation_id TEXT NOT NULL REFERENCES ai_conversations(id) ON DELETE CASCADE,
  role TEXT NOT NULL,
  content TEXT NOT NULL,
  prompt_tokens INTEGER NOT NULL DEFAULT 0,
  completion_tokens INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ai_messages_conv ON ai_messages(conversation_id, created_at ASC);

-- 兼容旧版未登录游客的本地轻量收藏表（待前端全面接入登录态后可平滑归档）
CREATE TABLE IF NOT EXISTS favorites (
  track_id TEXT PRIMARY KEY,
  source TEXT NOT NULL,
  source_id TEXT NOT NULL,
  title TEXT NOT NULL,
  artists TEXT NOT NULL,
  album TEXT NOT NULL DEFAULT '',
  duration_ms INTEGER NOT NULL DEFAULT 0,
  cover_url TEXT,
  quality_label TEXT NOT NULL DEFAULT '标准',
  ext TEXT NOT NULL DEFAULT 'mp3',
  created_at TEXT NOT NULL
);
