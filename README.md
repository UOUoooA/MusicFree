<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128@2x.png" width="88" height="88" alt="MusicFree Logo" />

# MusicFree

**高质感、高性能的全栈桌面音乐播放器与生产级 Rust + AI 音乐后端工程**

基于 **Tauri 2 + Rust (Axum 0.8 / SQLx / Redis) + React 19 + TypeScript**，采用企业级 **Monorepo** 架构设计。

[![MusicFree CI](https://github.com/UOUoooA/MusicFree/actions/workflows/ci.yml/badge.svg)](https://github.com/UOUoooA/MusicFree/actions/workflows/ci.yml)
[![Build & Deploy Server (CD)](https://github.com/UOUoooA/MusicFree/actions/workflows/publish-server.yml/badge.svg)](https://github.com/UOUoooA/MusicFree/actions/workflows/publish-server.yml)
[![Build & Release Desktop (CD)](https://github.com/UOUoooA/MusicFree/actions/workflows/publish-desktop.yml/badge.svg)](https://github.com/UOUoooA/MusicFree/actions/workflows/publish-desktop.yml)
![Version](https://img.shields.io/badge/version-v1.2.0-141418?style=flat)
![Rust](https://img.shields.io/badge/Rust-Axum%200.8%20%2B%20SQLx-141418?style=flat)
![Tauri](https://img.shields.io/badge/Desktop-Tauri%202-141418?style=flat)

</div>

---

## 核心特性

### 1. 纯净单色暗黑桌面体验（Monochrome Obsidian Studio）
- **Tauri 2 原生轻量化桌面外壳**：Windows 安装包仅约 **5.8 MB**，无边框沉浸窗口、黑曜石铂金品牌图标、全宽精密播放控制台与可滑出播放队列；
- **个性化发现与真实歌手档案**：融合近 30 天听歌画像的时段推荐卡片、8 批 48 组多流派精选唱片墙、真实歌手主页（高清写真、官方简介、热门 50 单曲、点击专辑原地展开整张专辑）；
- **双语同步歌词浮层**：自动对齐原文与中文译文时间轴（`±0.25s` 容错），支持点击任意一句跳转进度与一键切换「译」开关。

### 2. 商业级本地音频缓存、预加载与下载管理
- **内置 `127.0.0.1` 本地磁盘热缓存代理**：完整实现 RFC 7233 `HTTP 206 Range` 分片响应——首播边播边缓，二播与单曲循环消耗 **0 字节云端流量** 且支持任意秒拖动，内置 **1 GiB LRU 自动淘汰** 与 RAII 中断残片清理；
- **下一首静默预加载**：在播放间隙提前将队列下一首写入本地 SSD 缓存，实现真正 `0ms` 无缝切歌；
- **网易云风格「下载管理」页面**：左侧导航实时展示下载百分比徽标；支持 **「正在下载」**（每 160ms 推送实时进度条、已下载/总体积、实时网速与失败一键重试）与 **「已下载」**（本地持久索引 + 存量音频扫描、0 流量离线直播、定位高亮文件夹与安全删除）。

### 3. Tool-Calling AI 音乐顾问（BYOK 真实大模型流式代理）
- **SSE 逐字流式对话 + 多轮持久记忆**：支持用户接入任意 OpenAI 兼容大模型（DeepSeek / OpenAI / OneAPI / 自定义节点），密钥仅保存在本地并由后端安全流式转发；
- **4 项真实后端工具调用（Function Calling）**：支持 **歌词全文搜歌**（`search_by_lyrics`）、**多音源曲库实查**（`search_tracks`）、**歌手档案检索**（`get_artist_profile`）与 **个人乐库画像读取**（`get_user_library`），最多 3 轮自主查询后再给出真实可播曲目与纯净 Markdown 排版，支持一键整包收藏或存为新歌单。

### 4. 企业级 Rust 后端、自托管自动更新与全自动 CI/CD
- **双数据库 + 二级缓存架构**：SQLx 统一支持本地零配置 **SQLite** 与云端生产级 **PostgreSQL 16**；缓存层优先 **Redis 7**，离线或异常时无感降级为 **Moka** 高性能内存缓存；
- **完整鉴权与安全防护**：`Argon2id` 密码哈希、短期 JWT + 轮换式 Refresh Token（库内仅存 SHA-256 哈希）、`X-Request-Id` 全链路追踪、基于 Redis 的滑动窗口限流与 RBAC 管理员权限隔离；
- **自托管客户端热更新**：内置 `/api/v1/app/*` 流式分发与版本校验接口，支持 Tauri 原生流式下载、`SHA-256` 完整性校验与一键覆盖升级；
- **开发 / 生产分支隔离全自动 CI/CD**：`dev` 仅运行测试门禁；合并至 `main` 后自动构建并部署后端 Docker 镜像（含健康验收与失败自动回滚）及 Windows 桌面端安装包（云端 NSIS 打包 -> GitHub Releases -> 阿里云原子发布双验收）。

---

## 系统架构全景

```mermaid
flowchart TB
    subgraph Desktop["Tauri 2 桌面客户端 (apps/desktop)"]
        UI["React + TypeScript 界面\n发现 / 歌手 / 歌单 / 下载管理 / AI 工作室"]
        Proxy["本机 127.0.0.1 音频热缓存代理\nRFC 7233 206 Range · 1GB LRU · 离线直播"]
        Updater["原生下载器 & 自更新引擎\n实时进度事件 · SHA-256 校验 · 一键安装"]
        UI --> Proxy
        UI --> Updater
    end

    subgraph Server["Rust 后端服务 (apps/server · Axum 0.8)"]
        MW["中间件层\nRequest-ID · CORS · RateLimit · JWT 鉴权 · 精准 Gzip 过滤"]
        Routes["Routes 路由层\n/auth · /music · /artists · /playlists · /history · /ai · /app"]
        Services["Service 业务层\n发现画像 · Agent Tool-Calling · 流式音频长连接代理"]
        Core["crates/music-core\n多源并发引擎 (网易云 / QQ / 酷我 / 咪咕)"]
        MW --> Routes --> Services --> Core
    end

    subgraph Infra["云端基础设施 (Docker Compose)"]
        PG[("PostgreSQL 16\n(127.0.0.1 仅本机可见)")]
        Redis[("Redis 7\n(密码认证 · 128MB LRU)")]
        Vol[("releases_data 卷\n安装包与 latest.json")]
    end

    LLM["外部大模型 API\n(BYOK OpenAI 兼容)"]

    Proxy -->|"音频长流代理"| MW
    UI -->|"REST / SSE"| MW
    Updater -->|"检查更新 / 流式拉包"| MW
    Services --> PG
    Services --> Redis
    Services --> Vol
    Services -->|"Tool-Calling 流式对话"| LLM
```

---

## Monorepo 目录结构

```text
musicfree/
├── .github/workflows/
│   ├── ci.yml                      # CI 门禁：rustfmt / clippy -D warnings / 全量测试 / 前端构建
│   ├── publish-server.yml          # 后端 CD：仅 main 触发 -> 镜像构建 -> 阿里云热更新与自动回滚
│   └── publish-desktop.yml         # 桌面端 CD：仅 main 触发 -> Windows NSIS 打包 -> Release & 阿里云推送
├── apps/
│   ├── desktop/                    # Tauri 2 + React 19 + TypeScript 桌面客户端
│   │   ├── src/                    # 前端页面、状态与音频/更新桥接层
│   │   └── src-tauri/              # Rust 原生外壳、本机音频缓存代理与下载引擎
│   └── server/                     # 独立 Rust Axum 后端服务（四层分层 + 自动化集成测试）
│       ├── migrations/             # SQLx 双库迁移脚本（sqlite/ 与 postgres/）
│       ├── src/                    # routes / services / repositories / middleware
│       ├── tests/                  # 鉴权、歌单、历史限流、AI Agent、版本发布集成测试
│       └── Dockerfile              # 多阶段最小权限（uid 10001）生产容器镜像
├── crates/
│   ├── shared-types/               # 前后端共享领域模型与统一响应信封 ApiResponse<T>
│   └── music-core/                 # 纯 Rust 四源异步并发搜索、歌词检索与长流客户端
├── deploy/
│   ├── docker-compose.yml          # 面向 2C2G 主机调优的 PG16 + Redis7 + Server 编排
│   ├── setup-ubuntu.sh             # Ubuntu 24.04 一键初始化 Docker / Swap / 随机强密码
│   └── .env.example                # 生产环境变量模板
└── docs/
    ├── ARCHITECTURE.md             # 系统架构、鉴权流程与 7 张核心表 ER 设计文档
    ├── CODING_STANDARDS.md         # Rust / TypeScript 企业级代码规范与零警告门禁说明
    └── CLOUD_DEPLOY.md             # 云主机生产部署、DBX SSH 隧道与全自动 CD 指南
```

---

## 核心 API 路由概览

| 模块 | 路径前缀 | 主要能力 |
| --- | --- | --- |
| 系统与探活 | `/api/v1/health` | 返回服务版本、数据库驱动（`postgres`/`sqlite`）、缓存引擎与运行时长 |
| 账号与鉴权 | `/api/v1/auth/*` | 注册、登录、Refresh Token 轮换续期、单/全设备登出、当前用户档案 |
| 曲库与发现 | `/api/v1/music/*` | 多源并发搜索、音质分级、无损长流代理、双语歌词、个性化三层发现页 |
| 歌手与专辑 | `/api/v1/artists/*` | 歌手检索、歌手全量档案（热门单曲/专辑/简介）、专辑完整曲目展开 |
| 个人乐库 | `/api/v1/favorites`, `/api/v1/playlists/*` | 「我喜欢的音乐」同步、自建歌单增删改查与曲目管理 |
| 听歌统计 | `/api/v1/history/*` | 播放时长上报、最近播放记录、近 30 天 Top 曲目与歌手画像统计 |
| AI 音乐顾问 | `/api/v1/ai/*` | 会话管理、Tool-Calling SSE 流式对话代理、模型连通性校验 |
| 客户端分发 | `/api/v1/app/*` | 公开版本检查、64KB 流式安装包下载、管理员专属流式发版 |

---

## 本地开发指南

### 环境要求
- **Rust**：`1.82+`（含 `rustfmt`、`clippy`）
- **Node.js**：`22+` 与 **pnpm** `11+`
- 本地开发**无需安装 PostgreSQL 或 Redis**——默认零配置自动使用 SQLite + Moka 内存缓存启动。

### 快速启动

```bash
# 1. 安装前端依赖
pnpm install

# 2. 复制环境变量模板（按需调整，默认可直接运行）
cp .env.example .env

# 3. 启动独立 Rust 后端服务（默认监听 http://127.0.0.1:3080）
pnpm dev:server

# 4. 新开终端，启动 Tauri 2 桌面客户端（或使用 pnpm dev:web 仅浏览器预览）
pnpm dev:desktop
```

### 质量门禁与自动化测试

```bash
# 格式检查 + 后端 Clippy 零警告 + 前端 TypeScript 与 Vite 生产构建
pnpm check:all

# 运行全部后端单元测试与端到端集成测试
pnpm test:rust

# 桌面端 Rust 静态检查与缓存引擎单元测试
cargo clippy -p musicfree-desktop --all-targets -- -D warnings
cargo test -p musicfree-desktop --lib

# 本地手动打包 Windows NSIS 安装包
pnpm build:desktop
```

---

## 分支策略与全自动发布流程

本项目遵循标准 **开发 / 生产分支隔离** 规范：

- **`dev`（日常开发分支）**：所有日常功能开发、UI 调优与 Bug 修复均提交至 `dev`。推送后仅自动执行 **MusicFree CI** 门禁校验，**不会触发任何线上部署或客户端发版**；
- **`main`（生产发布分支）**：确认版本验收无误后将 `dev` 合并至 `main`（或通过 PR 合并），GitHub Actions 按实际改动路径自动完成发布：
  - 后端/核心库变更 -> 自动构建 Docker 镜像并免密热更新至云服务器，探活失败自动回滚；
  - 桌面端变更 -> 自动在 Windows 云主机打包安装包、创建 GitHub Release 并原子推送至云服务器，所有客户端下次打开即自动弹窗升级。

> 完整云主机一键上线、DBX SSH 隧道连库与免密部署密钥配置，请参阅 [docs/CLOUD_DEPLOY.md](docs/CLOUD_DEPLOY.md)。

---

## 延伸文档

- [系统架构与数据库 ER 设计方案（ARCHITECTURE.md）](docs/ARCHITECTURE.md)
- [企业级代码规范与安全红线（CODING_STANDARDS.md）](docs/CODING_STANDARDS.md)
- [云服务器生产部署与全自动 CD 指南（CLOUD_DEPLOY.md）](docs/CLOUD_DEPLOY.md)
