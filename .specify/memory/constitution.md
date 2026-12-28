<!--
同步影响报告（Sync Impact Report - 临时审阅记录，提交前可按需移除）
- 版本变更：初始占位模板 -> 1.0.0（首次基于现有仓库现状正式批准生效）
- 原则确立（新建 6 项核心原则，完全贴合老项目既有实现）：
  1. 一、Monorepo 模块边界与服务端四层单向依赖
  2. 二、Rust 零崩溃、零警告与静态分析铁律
  3. 三、双引擎数据持久化与缓存降级高可用
  4. 四、统一接口契约、流式传输保护与安全基线
  5. 五、桌面端轻量原生桥接与前端收敛规范
  6. 六、自动化测试与 CI/CD 质量门禁
- 新增章节：
  - 现有技术栈与仓库现状约束（填充模板第 2 扩展章节）
  - 开发工作流与分支发布规则（填充模板第 3 扩展章节）
- 移除章节：无（已完整替换全部模板占位符）
- 待办事项（TODO）：无（所有原则、技术栈、阈值与发布规则均已从仓库源码与工作流核实，未引入任何未使用框架或虚构规范）
-->

# MusicFree 项目宪法

## 核心原则

### 一、Monorepo 模块边界与服务端四层单向依赖

MusicFree 仓库采用 Cargo Workspace 与 pnpm Workspace 协同管理的 Monorepo 结构，所有新增或重构代码必须严格遵守既有模块职责与单向依赖边界：

- **Workspace 成员职责不可越界**：
  - `crates/shared-types`（`musicfree-types`）仅承载跨 crate 共享领域模型、枚举（`MusicSource`、`AudioQuality`）、DTO 与统一响应信封 `ApiResponse<T>`，不得依赖 Web 框架、数据库或网络客户端；
  - `crates/music-core`（`musicfree-core`）仅承载纯 Rust 多源异步音乐检索、解析与长流 HTTP 引擎（`MusicEngine` 与 `MusicProvider` trait），新增音源必须通过实现 `MusicProvider` 接入；
  - `apps/server`（`musicfree-server`）必须保持 `lib.rs`（导出 `build_app(state)` 供内存集成测试调用）与 `main.rs`（配置加载、基础设施初始化、Ctrl+C 优雅停机）分离；
  - `apps/desktop`（`@musicfree/desktop` + `musicfree-desktop`）仅负责 UI 交互、Tauri 2 原生外壳、本机 `127.0.0.1` 音频热缓存代理与自托管更新校验安装。
- **后端 `apps/server/src/` 严格执行四层单向依赖**：
  - `middleware/` 负责全链路 `X-Request-Id` 注入、声明式 JWT 提取器（`AuthUser` 强鉴权 / `OptionalAuthUser` 游客兼容）与限流控制；
  - `routes/` 为薄 HTTP 协议适配层，仅负责参数解析与校验、提取鉴权上下文与 `RequestId`、调用 `services/`（或引擎）并封装响应，**禁止**在 `routes/` 中编写 SQL 语句或承载复杂业务编排；
  - `services/` 承载全部核心业务规则、归属权与越权校验、密码哈希与双 Token 轮换、缓存策略及外部大模型调用；
  - `repositories/` 仅负责纯 SQL 数据存取并兼容 SQLite/PostgreSQL 双驱动，**禁止**感知 HTTP 状态码或混入业务逻辑。
  - **存量例外约束**：`routes/app_release.rs` 中管理员发版前实时回查角色存在对 `user_repo` 的直接调用；所有新功能必须严格走 `routes -> services -> repositories` 单向链路，不得新增 `routes` 直连 `repositories` 的路径。

**理由**：清晰的跨 crate 边界和四层单向依赖是控制多音源引擎、鉴权、歌单、历史、AI Agent 与版本分发协同演进且不腐化的基础，同时确保 `apps/server/Dockerfile` 可在不拉取桌面 GUI 依赖的情况下独立构建极简后端镜像。

### 二、Rust 零崩溃、零警告与静态分析铁律

仓库内全部 4 个 Rust 成员 crate（`musicfree-types`、`musicfree-core`、`musicfree-server`、`musicfree-desktop`）必须统一继承根目录 `Cargo.toml` 的 `[workspace.lints]` 并受 `clippy.toml` 与 `rustfmt.toml` 硬约束：

- **禁止不安全代码与忽略返回值**：全局执行 `unsafe_code = "forbid"` 与 `unused_must_use = "deny"`。
- **请求链路零 Panic 原则**：工作区开启 `dbg_macro = "deny"`、`unwrap_used = "warn"`、`expect_used = "warn"`、`todo = "warn"`，结合 CI 的 `-D warnings` 门禁，任何生产代码中均**禁止**未受控地使用 `.unwrap()`、`.expect()`、`todo!()` 或 `dbg!()`；所有可恢复错误必须通过 `AppResult<T>`（`Result<T, AppError>`）或 `Result` 配合 `?` 向上传播。
- **复杂度与格式硬阈值**：必须满足 `clippy.toml` 设定的阈值上限（认知复杂度 ≤ 25、函数参数个数 ≤ 7、单函数行数 ≤ 120）以及 `rustfmt.toml`（Edition 2021、行宽 100、4 空格缩进、Unix LF、自动重排 imports/modules）。
- **异步非阻塞与结构化可观测性**：**禁止**在 `async fn` 中执行阻塞式系统 IO（如 `std::thread::sleep` 或同步大文件读写）；所有外部 HTTP 请求必须显式设置超时，且元数据短超时连接池（10s）与无损音频长流连接池（10s 建连、30s 读空闲超时、无总时长上限）必须保持隔离。**禁止**在业务代码中使用 `println!` 输出日志，必须统一使用 `tracing::{info, warn, error, debug}` 结构化日志，且严禁记录密码、JWT、Refresh Token、Redis 密码或大模型 API Key。
- **中文可读性注释**：关键模块文件顶部须交代模块职责与设计意图，核心公共结构体与函数须编写中文 `///` 文档注释说明边界条件。

**理由**：单次音乐解析或外部接口异常绝不允许导致后端服务或桌面原生代理进程崩溃；工作区级 lint 与 `-D warnings` 将规范转化为编译器级机械门禁，避免依赖人工审查记忆。

### 三、双引擎数据持久化与缓存降级高可用

MusicFree 必须在「本地零配置开箱即用」与「云端生产高并发部署」之间保持完全同构的行为：

- **SQLx 双库同构与版本化迁移**：后端统一通过 `Database::Sqlite` 与 `Database::Postgres` 双驱动运行，所有表结构变更必须同步维护 `apps/server/migrations/sqlite/` 与 `apps/server/migrations/postgres/` 下对应的幂等递增迁移脚本，**禁止**手改生产表结构或仅更新单一方言。
- **SQL 编写红线**：所有 SQL 必须 100% 使用 SQLx 参数化绑定，**严禁**字符串拼接用户输入；**禁止**使用 `SELECT *`，必须显式列出查询字段；表名采用全小写蛇形复数、字段采用全小写蛇形、外键命名遵循 `{单数表名}_id`；时间全栈统一使用 UTC（PostgreSQL 使用 `TIMESTAMPTZ`，SQLite 存储 RFC3339 UTC 字符串）。
- **外部音源与自有数据边界**：全网搜索结果、歌词与带时效签名的上游音频直链**严禁**持久化入库，仅允许写入缓存层；数据库 `tracks` 表仅对用户产生互动（收藏、加入歌单、播放历史）的曲目执行按需 `UPSERT` 懒写入。
- **二级缓存命名与故障降级**：Redis Key 必须统一采用 `mf:{模块}:{子类型}:{标识}` 命名空间且必须设置明确 TTL；任何 Redis 未配置、连接超时或读写异常均**不得**导致核心听歌、搜索或鉴权接口直接返回 500，必须记录 `tracing::warn!` 并自动降级至 `Moka` 内存缓存与进程内计数桶。

**理由**：本地开发者无需安装 PostgreSQL/Redis 即可秒级启动并运行全量集成测试，而云端 2C2G 容器环境又能无缝启用 PostgreSQL 16 与 Redis 7 并在中间件短暂抖动时保持听歌主链路可用。

### 四、统一接口契约、流式传输保护与安全基线

所有前后端与运维交互必须遵守既定协议契约与最小暴露安全边界：

- **版本化 API 与统一响应信封**：所有对外后端路由必须挂载在 `/api/v1` 前缀下；所有 JSON 接口统一返回 `ApiResponse<T>`（包含 `code`、`message`、`data`、`request_id`、`latency_ms`、`cache_hit`）并在响应头透传 `X-Request-Id`。错误映射必须复用 `AppError` 既有业务错误码体系（`0`、`40001`、`40101`、`40102`、`40301`、`40401`、`40901`、`41201`、`42901`、`50201`、`50000`），其中 `50000` 内部错误必须对外脱敏，仅在服务端日志记录详细错误。
- **响应压缩白名单保护（不可破坏）**：`tower_http::compression::CompressionLayer` 必须严格限制为仅压缩 `application/json` 与 `text/plain`（`CompressJsonAndTextOnly`）；**严禁**对安装包二进制流（`application/octet-stream`）、音视频流（`audio/*`）与 AI SSE 事件流（`text/event-stream`）启用 Gzip，确保精确 `Content-Length` 进度条与零流解码截断。
- **鉴权、防越权与防滥用**：密码必须采用 `Argon2id` 加盐哈希；采用短期 HS256 JWT + 可吊销轮换式 Refresh Token，数据库仅保存 Refresh Token 的 `SHA-256` 哈希，主动登出必须将 `jti` 写入黑名单；所有用户私人资源（歌单、AI 会话等）必须校验归属权防止水平越权；管理员发版接口必须实时校验数据库角色 `role == "admin"`；搜歌、鉴权与 AI 对话必须受限流或每日配额保护（超限返回 `42901` 与 `Retry-After` 头）。
- **文件安全与密钥零入库**：安装包下载、上传与桌面端本地文件定位接口必须校验路径安全性，彻底阻断 `../` 路径穿越；真实 `.env`、私钥与数据库文件严禁提交至 Git 仓库，仓库仅保留不含真实凭据的 `.env.example` 与 `deploy/.env.example`。

**理由**：这些规则均来自项目真实踩坑与生产加固实践（如大无损下载截断、安装包 Gzip 二次压缩失败、刷新令牌防重放与云主机防爆盘），直接关系到线上可用性与账号安全。

### 五、桌面端轻量原生桥接与前端收敛规范

`apps/desktop` 必须维持轻量原生外壳与纯粹 React + TypeScript 的低依赖架构，不引入冗余抽象层：

- **前端网络与类型严格收敛**：TypeScript 必须保持 `strict: true`、`noUnusedLocals: true`、`noUnusedParameters: true`、`noFallthroughCasesInSwitch: true`，严禁滥用 `any`。所有后端 HTTP/SSE 请求与契约类型必须统一收敛在 `apps/desktop/src/lib/api.ts`（统一注入 Bearer Token、处理 `40101` Single-Flight 单飞无感刷新并重放请求、支持节点切换），**禁止**在 React 视图组件中直接裸写业务 `fetch()`。
- **Tauri 原生能力桥接与 Web 预览降级**：所有与 Tauri 原生代理、预加载、下载进度事件（`track-download-progress`）和离线曲库交互的逻辑必须收敛在 `apps/desktop/src/lib/audioEngine.ts`，并在非 Tauri 的纯 Web 浏览器预览模式下保持零报错优雅降级。
- **本地音频代理与文件原子性**：`apps/desktop/src-tauri/src/audio_cache.rs` 中的本机 `127.0.0.1` 音频缓存代理必须保持 RFC 7233 `HTTP 206 Range` 支持、1 GiB LRU 自动淘汰与 RAII 中断残片清理，下载与自更新安装均须坚持临时文件校验后再原子落盘（自更新强制 `SHA-256` 校验）。
- **目录与视觉收敛**：前端源码保持既有 `src/components/`、`src/lib/`、`src/styles/index.css` 扁平目录组织；界面样式延续 Monochrome Obsidian Studio 单色暗黑体系，颜色与字体变量统一收敛于 `:root` CSS Token，遵循 `apps/desktop/.prettierrc`（2 空格、单引号、分号、LF）与根目录 `.editorconfig`。

**理由**：桌面端安装包仅约 5.8 MB，保持低依赖、单入口 API 收敛与原生代理隔离，才能在维持轻量体积的同时实现商业级离线缓存与无感 Token 续期体验。

### 六、自动化测试与 CI/CD 质量门禁

任何提交进入集成分支或发布分支前，必须满足既有的自动化测试与构建门禁要求：

- **后端内存端到端集成测试**：所有新增或变更的后端接口、鉴权、歌单归属权、限流策略、AI SSE 流式逻辑与版本发布流，必须补充自动化测试。集成测试必须依托 `musicfree_server::build_app(state)` + `sqlite::memory:` + `CacheService::connect(None, ...)` + `tower::ServiceExt` 在进程内存中零端口独立运行，不得依赖外部数据库或外网环境。
- **桌面端原生单元测试与前端构建校验**：`apps/desktop/src-tauri` 核心缓存、范围解析与安全校验逻辑必须配套 `cargo test -p musicfree-desktop --lib` 单元测试；前端变更必须通过严格 TypeScript 校验与 Vite 生产构建（`pnpm --filter @musicfree/desktop build`）。
- **零妥协 CI 门禁**：所有推送或 Pull Request 必须全绿通过 `cargo fmt --all -- --check`、Rust `clippy --all-targets -- -D warnings`、`cargo test` 及前端 `tsc && vite build`，禁止通过注释掉测试或全局 `#[allow(...)]` 掩盖真实告警来绕过门禁。

**理由**：零外部依赖的内存集成测试与全自动门禁使 2 核 2G 生产环境发布具备高确定性，确保每次合并均可安全交付。

## 现有技术栈与仓库现状约束

本宪法严格锁定项目当前实际使用的技术栈与基础设施，**未经宪法正式修订，不得擅自引入未使用的框架、状态管理库、ORM、样式框架或测试/校验工具链**：

- **语言与包管理**：Rust Stable（Edition 2021，`1.82+`，含 `rustfmt`、`clippy`）、TypeScript `5.7`、Node.js `22+`、pnpm `11`。
- **后端技术栈（`apps/server`、`crates/*`）**：
  - Web 与异步：`tokio 1`、`axum 0.8`、`tower 0.5`、`tower-http 0.6`、`reqwest 0.12`（`rustls-tls`）、`futures 0.3`；
  - 数据与缓存：`sqlx 0.8`（SQLite + PostgreSQL 16 双驱动，手写 SQL 与版本化迁移脚本）、`redis 0.27`（Redis 7）、`moka 0.12`；
  - 安全与工具：`argon2 0.5`、`jsonwebtoken 9`、`sha2 0.10`、`hex 0.4`、`serde 1`、`serde_json 1`、`thiserror 2`、`anyhow 1`、`chrono 0.4`、`uuid 1`、`tracing 0.1`、`tracing-subscriber 0.3`、`dotenvy 0.15`。
- **桌面端技术栈（`apps/desktop`）**：
  - 壳体与前端：`Tauri 2`（Windows NSIS 打包）、`React 19`、`Vite 6`、`lucide-react`、原生 CSS（`:root` CSS Token）。
  - **明确未引入且禁止擅自追加的外部生态**：后端不使用 ORM（如 Diesel/SeaORM）或其他 Web 框架；前端不使用 ESLint、Tailwind CSS、CSS-in-JS、Redux/Zustand、React Router 或 Vitest/Jest/Playwright，亦不虚构 `src/pages/`、`src/hooks/` 等不存在的强制目录。
- **生产容器与基础设施（`apps/server/Dockerfile`、`deploy/`）**：
  - 多阶段 Docker 镜像（`rust:1-bookworm` 编译并剥离桌面 crate -> `debian:bookworm-slim` 非 root 用户 `uid/gid 10001` 运行，带 `HEALTHCHECK`）；
  - `deploy/docker-compose.yml` 编排 `postgres:16-alpine`（384MB 限额）、`redis:7-alpine`（192MB 限额、128MB `allkeys-lru` + 强制密码）与 `musicfree-server`（384MB 限额），PostgreSQL `5432` 与 Redis `6379` 仅绑定 `127.0.0.1`，仅对外暴露服务端口 `3080`。

## 开发工作流与分支发布规则

本项目严格执行「开发/生产双分支隔离 + 路径感知全自动 CI/CD + 发布健康双验收」机制：

- **分支模型**：
  - `dev`（日常开发集成分支）：所有日常功能开发、界面优化与缺陷修复均提交至 `dev`（较大需求可从 `dev` 切出 `feat/<模块>` 或 `fix/<问题>`，自测通过后合回 `dev`）。向 `dev` 推送代码**仅触发 `.github/workflows/ci.yml`**，绝不触发任何线上容器部署或桌面安装包发版。
  - `main`（生产发布分支）：仅接受验证通过后的 `dev` 合并（或通过 PR 合并）。向 `main` 推送代码时按变更路径自动触发对应 CD 流水线（亦支持在 GitHub Actions 手动 `workflow_dispatch` 应急发版）。
- **提交规范与提交前本地自检**：
  - 提交信息遵循 Conventional Commits（`<type>(<scope>): <简明描述>`，常用类型：`feat`、`fix`、`refactor`、`perf`、`docs`、`chore`、`ci`、`style`、`build`、`test`）；桌面端自动生成用户中文更新日志时会自动剥离英文类型前缀。
  - 提交前必须运行对应自检命令：
    - 通用全量检查：`pnpm check:all`（`cargo fmt --all -- --check` + 后端 Clippy 零警告 + 前端 TS/Vite 构建）与 `pnpm test:rust`；
    - 涉及桌面原生壳变更时追加：`cargo clippy -p musicfree-desktop --all-targets -- -D warnings` 与 `cargo test -p musicfree-desktop --lib`。
- **CI 持续集成流水线（`.github/workflows/ci.yml`）**：
  - 在 `main` 与 `dev` 的 `push` / `pull_request` 自动运行两个并行任务：
    1. `rust-check`：`cargo fmt --all -- --check` -> `cargo clippy -p musicfree-types -p musicfree-core -p musicfree-server --all-targets -- -D warnings` -> `cargo test -p musicfree-types -p musicfree-core -p musicfree-server`；
    2. `desktop-frontend`：`pnpm install --frozen-lockfile` -> `pnpm --filter @musicfree/desktop build`。
- **后端生产 CD 规则（`.github/workflows/publish-server.yml`）**：
  - 仅在 `main` 推送且改动 `Cargo.toml`、`Cargo.lock`、`crates/**`、`apps/server/**`、`deploy/docker-compose.yml`、`.dockerignore` 或工作流本身时触发，且启用同分支串行队列（`cancel-in-progress: false`）。
  - 执行链路：发布前全量 Rust 门禁 -> 多阶段构建 `linux/amd64` 镜像推送至 GHCR（`latest` 与 `sha-` 标签） -> 专用 Ed25519 SSH 密钥无中断热更新阿里云（`docker compose up -d --no-deps server`，保持 PostgreSQL 与 Redis 零中断） -> 轮询 `/api/v1/health` 确认 `"code":0`、`"db_driver":"postgres"` 与 `"cache_backend":"redis"` -> 若健康验收失败则**自动回滚**至上一可用镜像 ID。
- **桌面端生产 CD 与三处版本同步规则（`.github/workflows/publish-desktop.yml`）**：
  - 仅在 `main` 推送且改动 `apps/desktop/**`、`Cargo.toml`、`Cargo.lock` 或 `crates/shared-types/**` 时触发，全局串行排队（`cancel-in-progress: false`）。
  - **三处语义化版本号（`X.Y.Z`）必须保持严格一致**：根目录 `Cargo.toml`（`[workspace.package].version`）、`apps/desktop/src-tauri/tauri.conf.json`（`version`）与 `apps/desktop/src/lib/version.ts`（`FALLBACK_APP_VERSION`），防止内嵌版本与远端清单不一致引发无限更新弹窗。
  - 执行链路：Windows 云主机执行前端构建 + `musicfree-desktop` Clippy 零警告 + 单元测试 -> `pnpm build:desktop` 打包 NSIS 安装包（`MusicFree_<ver>_x64-setup.exe`） -> 计算 `SHA-256` 并生成字段与 `AppReleaseInfo` 严格对齐的 `latest.json` -> 同步归档 GitHub Releases -> SSH 上传阿里云并复核远端 `SHA-256`、对齐非 root 属主 `10001:10001`、原子 `mv` 切换（自动清理仅保留最新 3 个安装包） -> 执行线上双验收（`/api/v1/app/version` 核对版本与校验和 + `/api/v1/app/download/<filename>` 核对精确 `Content-Length` 且零 Gzip 污染）。

## 治理与修订规则

- **宪法效力**：本宪法为 MusicFree 仓库的最高工程治理基准，优先级高于零散口头约定或过时设计草案（如早期 RFC 规划中尚未落地的设想）；`docs/CODING_STANDARDS.md`、`docs/ARCHITECTURE.md` 与 `docs/CLOUD_DEPLOY.md` 作为运行时研发与运维参考手册，若与本宪法冲突，以本宪法与仓库实际生效的 CI/CD 配置为准。
- **合规审查要求**：所有规格设计（Spec）、实现计划（Plan）、任务拆分（Tasks）与代码合并（PR）均必须在评审阶段核对本宪法的分层边界、技术栈锁定、零警告门禁、双库同构及分支隔离规则；任何确需引入新框架、新中间件或突破既有约束的例外，必须在计划文档的复杂度/例外说明中书面论证原因与替代方案评估，不可静默引入。
- **修订流程与语义化版本策略**：
  - 修改本宪法必须以独立文档变更提交，同步更新本文件版本号、修订日期与顶部同步影响报告；
  - 版本号严格遵守语义化版本（`MAJOR.MINOR.PATCH`）：
    - `MAJOR`：移除或向后不兼容地重定义核心原则、模块边界或技术栈基线；
    - `MINOR`：新增核心原则、新增工程约束章节或实质性扩展既有门禁要求；
    - `PATCH`：措辞澄清、排版修正或与代码同步的非语义性微调。

**版本**: 1.0.0 | **生效日期**: 2026-12-28 | **最后修订**: 2026-12-28
