# MusicFree 后端系统架构与数据库设计方案（RFC）

> **文档定位**：本设计方案按照真实互联网后端工程规范编写，作为 MusicFree 从原型演进为“高可维护、可上云、支持多端同步与 AI 后端扩展”的生产级系统的蓝图。
> **当前技术栈**：`Rust (Axum + Tokio)` · `SQLx (SQLite / PostgreSQL)` · `Redis + Moka` · `Tauri 2 + React`

---

## 1. 架构设计核心原则：外部歌源与自有数据的边界

MusicFree 的音乐搜索与播放直链来自外部开源/第三方聚合接口，因此必须清晰划分**“什么只放缓存、什么必须落库”**：

| 数据类别 | 存储位置 | 生命周期 | 原因 |
| :--- | :--- | :--- | :--- |
| 全网搜索结果 | **Redis / Moka 缓存** | 5 分钟 TTL | 全网曲库庞大，没必要自己爬取入库，按需实时搜 + 短缓存即可 |
| 音频播放直链 (`stream_url`) | **Redis / Moka 缓存** | 10 分钟 TTL | 上游直链带时效签名，过期即 403，严禁当永久数据存进数据库 |
| 用户互动过的曲目元信息 (`tracks`) | **PostgreSQL / SQLite** | 永久（按需懒写入） | 只有当用户**收藏、加入歌单、播放记录**时才写入一张轻量 `tracks` 表，避免冗余并支撑 AI 标签/向量扩展 |
| 用户账号、会话、歌单、历史、AI 对话 | **PostgreSQL / SQLite** | 永久 | 核心自有业务资产，需要强一致性与多端云同步 |
| 限流计数、黑名单、在线状态 | **Redis** | 按窗口过期 | 高并发原子读写，保护服务器与 AI 大模型账单 |

---

## 2. 系统总体架构与代码四层规范

```mermaid
flowchart LR
    Client["Tauri 2 桌面端 / Web 端"] -->|"HTTPS / REST / SSE"| Gateway["Caddy / Nginx 反向代理"]
    Gateway --> Middleware["Axum 中间件层\n(Request-ID / CORS / Trace / RateLimit / Auth)"]
    Middleware --> Routes["1. Routes / Handler 层\n参数校验 · 鉴权提取 · 统一响应"]
    Routes --> Services["2. Service 业务编排层\nAuthService · MusicService · PlaylistService · AiService"]
    Services --> Repo["3. Repository 数据访问层\nSQLx (SQLite / PostgreSQL)"]
    Services --> Cache["Cache 缓存层\nRedis (优先) / Moka (降级)"]
    Services --> Core["crates/music-core\n四源并发引擎 (select_ok)"]
    Services --> LLM["外部大模型 API\n(DeepSeek / OpenAI / Gemini)"]
```

### 后端目录重构蓝图（`apps/server/src/`）

```text
apps/server/
├── migrations/                # SQLx 版本化数据库迁移脚本（告别手写 CREATE TABLE）
│   ├── 0001_init_core.sql     # users / user_sessions / tracks / playlists / playlist_tracks
│   └── 0002_history_and_ai.sql# play_histories / ai_conversations / ai_messages
└── src/
    ├── main.rs                # 启动入口 + 优雅停机（Graceful Shutdown）
    ├── config.rs              # 强类型环境配置与安全校验
    ├── error.rs               # 统一 AppError 枚举 + IntoResponse 错误映射
    ├── state.rs               # 全局依赖注入容器（AppState）
    ├── middleware/            # 中间件：Request-ID 注入、Redis 滑动窗口限流、JWT 提取器
    │   ├── auth.rs            # AuthUser 提取器（路由签名加参数即可强制鉴权）
    │   ├── rate_limit.rs      # 按 IP / UserID 限流（保护搜歌与 AI 接口）
    │   └── request_id.rs      # X-Request-Id 全链路追踪
    ├── routes/                # 接口层（薄层，不写 SQL 和复杂业务）
    │   ├── auth.rs            # 注册 / 登录 / 刷新 Token / 登出 / 当前用户信息
    │   ├── music.rs           # 搜歌 / 直链解析 / 音频代理 / 歌词
    │   ├── playlists.rs       # 歌单管理（含默认「我喜欢」歌单）与加歌/删歌
    │   ├── history.rs         # 播放上报与历史查询
    │   └── ai.rs              # AI 策展 / 多轮对话（SSE 流式）
    ├── services/              # 业务编排层（事务、缓存策略、调用第三方/AI）
    └── repositories/          # 纯 SQL 数据访问层（按表拆分）
```

---

## 3. 登录与鉴权设计（双 Token + Argon2 + Redis）

采用生产级 **Access Token (JWT) + Refresh Token (有状态会话)** 组合方案：

```mermaid
sequenceDiagram
    participant C as 客户端 (Desktop)
    participant S as Rust 后端 (Axum)
    participant DB as PostgreSQL / SQLite
    participant R as Redis

    Note over C,DB: 1. 注册流程
    C->>S: POST /api/v1/auth/register (email, password, nickname)
    S->>S: 参数校验 + Argon2id 随机盐哈希密码
    S->>DB: 写入 users 表 + 自动创建默认「我喜欢」歌单
    S-->>C: 返回用户信息 + AccessToken(30m) + RefreshToken(14d)

    Note over C,R: 2. 携带 JWT 访问受保护接口
    C->>S: GET /api/v1/playlists (Authorization: Bearer <AccessToken>)
    S->>S: AuthUser 提取器验签并解析 user_id / role
    S->>R: (可选) 检查 JWT 黑名单/强制下线标记
    S-->>C: 返回属于该用户的歌单数据

    Note over C,R: 3. 无感续期与安全退出
    C->>S: POST /api/v1/auth/refresh (refresh_token)
    S->>DB: 校验 token_hash 未过期且未被吊销
    S->>DB: 轮换新 RefreshToken，旧 Token 标记 revoked
    S-->>C: 下发新的 AccessToken + RefreshToken
```

### 关键安全细节
1. **密码哈希**：使用 `argon2`（Argon2id），绝不存储明文或弱哈希（MD5/SHA256）。
2. **Refresh Token 落库不存原文**：数据库/Redis 中只保存 Refresh Token 的 `SHA-256` 哈希，即便拖库也无法伪造会话。
3. **平滑兼容本地游客模式**：未登录时依然允许免费**搜歌与听歌**；登录账号后解锁**多端收藏同步、自建歌单、播放历史沉淀、AI 每日配额与上下文记忆**。

---

## 4. 数据库 ER 模型与核心表结构（7 张基础表）

```mermaid
erDiagram
    users ||--o{ user_sessions : "owns"
    users ||--o{ playlists : "creates"
    users ||--o{ play_histories : "records"
    users ||--o{ ai_conversations : "starts"
    playlists ||--o{ playlist_tracks : "contains"
    tracks ||--o{ playlist_tracks : "referenced_by"
    tracks ||--o{ play_histories : "played_in"
    ai_conversations ||--o{ ai_messages : "has"

    users {
        text id PK "UUID v7 / 雪花ID"
        text username UK "登录名(唯一)"
        text email UK "邮箱(唯一)"
        text password_hash "Argon2id 密码哈希"
        text nickname "展示昵称"
        text avatar_url "头像"
        text role "user | admin"
        text status "active | disabled"
        timestamptz created_at
        timestamptz updated_at
    }

    user_sessions {
        text id PK
        text user_id FK
        text refresh_token_hash UK "SHA-256 哈希"
        text device_name "设备名(Windows Desktop等)"
        text ip_address
        timestamptz expires_at
        timestamptz revoked_at "为空表示有效"
        timestamptz created_at
    }

    tracks {
        text id PK "UUID 或复合主键"
        text source "netease | qq | kuwo | migu"
        text source_id "上游曲目 ID"
        text title "歌名快照"
        text artists "歌手快照"
        text album "专辑快照"
        bigint duration_ms "时长(毫秒)"
        text cover_url "封面快照"
        text quality_label "最高音质标签"
        text ext "音频后缀"
        text ai_tags_json "预留：AI 情绪/风格标签 JSON"
        timestamptz updated_at
    }

    playlists {
        text id PK
        text user_id FK
        text name "歌单名"
        text description "简介"
        text cover_url
        boolean is_favorite "是否为系统默认「我喜欢」歌单"
        boolean is_public "是否公开分享"
        timestamptz created_at
        timestamptz updated_at
    }

    playlist_tracks {
        text playlist_id PK,FK
        text track_id PK,FK
        integer sort_order "歌单内自定义排序"
        timestamptz added_at
    }

    play_histories {
        bigint id PK "自增主键"
        text user_id FK
        text track_id FK
        bigint played_ms "实际收听时长(判断完播/跳过)"
        timestamptz played_at
    }

    ai_conversations {
        text id PK
        text user_id FK
        text title "会话标题"
        text model "使用的模型名"
        timestamptz created_at
        timestamptz updated_at
    }

    ai_messages {
        bigint id PK "自增主键"
        text conversation_id FK
        text role "system | user | assistant | tool"
        text content "对话文本"
        integer prompt_tokens "输入 Token 消耗"
        integer completion_tokens "输出 Token 消耗"
        timestamptz created_at
    }
```

### 核心索引设计（防止后期慢查询）
- `tracks`: 联合唯一索引 `UNIQUE(source, source_id)`（实现按需 `UPSERT`，绝不重复插入同一首歌）
- `playlists`: 索引 `(user_id, is_favorite)`（快速查出用户的「我喜欢」和自建歌单）
- `playlist_tracks`: 复合主键 `(playlist_id, track_id)` + 索引 `(playlist_id, sort_order)`
- `play_histories`: 联合索引 `(user_id, played_at DESC)`（快速拉取用户最近 50 首播放记录喂给 AI 做口味分析）
- `user_sessions`: 索引 `(user_id, revoked_at, expires_at)`

---

## 5. Redis Key 命名规范与限流策略

统一采用 `mf:{模块}:{子类型}:{标识}` 命名空间，便于线上 `SCAN` 排查与监控：

| Redis Key 模式 | 用途 | 建议 TTL |
| :--- | :--- | :--- |
| `mf:search:v2:{sources}:{limit}:{kw}` | 多源聚合搜索结果 JSON | `300s`（空结果缓存 `30s` 防穿透） |
| `mf:stream:v2:{source}:{source_id}` | 音频播放直链缓存 | `600s` |
| `mf:lyric:v2:{source}:{source_id}` | 同步 LRC 歌词缓存 | `3600s` |
| `mf:rl:search:{ip_or_uid}` | 搜歌接口限流计数器（如 30 次/分钟） | `60s` |
| `mf:rl:ai:{user_id}:{yyyy-mm-dd}` | AI 每日调用额度计数（如普通用户 30 次/天） | `86400s` |
| `mf:auth:blacklist:{jti}` | 已主动登出的短期 JWT 黑名单 | 剩余有效期（≤ 30 分钟） |

---

## 6. 统一接口契约与错误码规范

所有 JSON 接口延续并强化统一的 `ApiResponse<T>` 结构（同时在 HTTP Header 返回 `X-Request-Id`）：

```json
{
  "code": 0,
  "message": "ok",
  "data": { ... },
  "request_id": "01940b2c-...",
  "latency_ms": 12,
  "cache_hit": true
}
```

| 业务码 `code` | HTTP 状态码 | 含义 |
| :---: | :---: | :--- |
| `0` | `200` | 成功 |
| `40001` | `400` | 参数校验失败（邮箱格式、密码长度、非法分页等） |
| `40101` | `401` | 未登录 / Access Token 过期（前端自动触发 `/auth/refresh`） |
| `40102` | `401` | 账号或密码错误 / Refresh Token 无效 |
| `40301` | `403` | 无权限访问他人歌单或管理员接口 |
| `40401` | `404` | 资源不存在 |
| `40901` | `409` | 用户名或邮箱已注册 |
| `42901` | `429` | 触发 Redis 限流或 AI 今日配额已用尽 |
| `50201` | `502` | 上游音源解析全部失败 |
| `50000` | `500` | 服务器内部异常（隐藏敏感堆栈，详情写入服务端 tracing 日志） |

---

## 7. 分阶段实战路线图（推荐按此节奏落地）

- **Phase 1：后端框架重构与鉴权基线**（当前下一步）
  - 引入四层目录结构、`AppError` 统一错误、`X-Request-Id` 中间件、`sqlx` 迁移脚本；
  - 落地 `users` + `user_sessions` + `tracks` + `playlists` + `playlist_tracks` 表；
  - 完成 **注册 / 登录（Argon2id + JWT + RefreshToken）/ 退出 / 当前用户信息**，并将旧「收藏」平滑升级为默认「我喜欢」歌单（支持多用户隔离）。
- **Phase 2：Redis 进阶与数据沉淀**
  - 引入基于 Redis 的接口限流中间件（支持降级本地限流）；
  - 落地自定义歌单管理与 `play_histories` 播放历史记录。
- **Phase 3：AI 后端工程实战**
  - 抽象 `LlmProvider` Trait、实现 **SSE 流式对话**、接入 `ai_conversations/ai_messages` 上下文持久化与 Token 审计；
  - 结合 `play_histories` + `tracks` 实现「AI 听歌画像」与「Function Calling 自动搜歌建歌单」。
- **Phase 4：生产部署与运维**
  - 上云服务器通过 `docker compose` 跑起 `PostgreSQL 16 + Redis 7 + MusicFree Server + Caddy (自动 HTTPS)`；
  - 配置 GitHub Actions 自动测试与镜像构建。
