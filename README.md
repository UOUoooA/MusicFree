# MusicFree

> 高性能、高质感的全栈桌面音乐播放器与可扩展 AI 音乐后端工程。
> 基于 **Tauri 2 + Rust (Axum / SQLx / Redis) + React + TypeScript**，采用现代化 **Monorepo** 架构设计。

## 核心架构

```text
musicfree/
├── apps/
│   ├── desktop/              # Tauri 2 + React 极简科技感桌面客户端
│   └── server/               # 独立 Rust (Axum) 后端服务（REST / SSE / WebSocket，一键上云）
├── crates/
│   ├── shared-types/         # 前后端共享领域模型（音轨、音质分级、歌词、接口协议）
│   └── music-core/           # 纯 Rust 多音源异步并发搜索引擎
├── deploy/
│   └── docker-compose.yml    # 一键编排 PostgreSQL 16 + Redis 7 + MusicFree Server
├── Cargo.toml                # Rust Workspace 总控
└── pnpm-workspace.yaml       # 前端 Workspace 总控
```

## 技术亮点

- **极致性能与体积**：Rust 原生异步后端 + Tauri 2 桌面底座，告别臃肿运行时；
- **云边一体数据架构**：SQLx 同时兼容本地 **SQLite** 与生产级 **PostgreSQL**；缓存层原生支持 **Redis** 并在离线时平滑降级为 **Moka** 高性能内存缓存；
- **AI 后端扩展就绪**：内置 `/api/v1/ai/*` 扩展架构与 SSE 流式响应能力，方便持续演进自然语言搜歌、情绪歌单与听歌洞察；
- **开箱即用容器部署**：内置多阶段 `Dockerfile` 与 `docker-compose.yml`，随时部署至云服务器。

## 本地开发

```bash
# 1. 复制环境变量模板
cp .env.example .env

# 2. 启动独立 Rust 后端服务（默认端口 3080）
pnpm dev:server

# 3. 启动桌面客户端
pnpm dev:desktop
```

## 云端部署（PostgreSQL + Redis + Server）

```bash
cd deploy
docker compose up -d --build
```
