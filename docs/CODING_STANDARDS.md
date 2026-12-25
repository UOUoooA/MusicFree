# MusicFree 企业级研发与编码规范

> **制定目标**：用“清晰的约定 + 自动化工具硬约束 + CI 门禁”保证项目从第一行代码起就具备生产级可维护性，避免随着业务（鉴权、歌单、Redis、AI 后端）膨胀而腐化。

---

## 1. 工程分层与模块边界铁律

后端（`apps/server`）严格执行 **四层单向依赖**：

```text
routes (Handler)  ──▶  services (业务编排)  ──▶  repositories (SQL 访问)
                                 │
                                 ├──▶ cache (Redis / Moka)
                                 ├──▶ music-core (第三方音源引擎)
                                 └──▶ ai/llm (大模型 Provider)
```

- **Handler 层（`routes/`）**：只做 4 件事——接收参数、入参校验、提取 `AuthUser`、把 `Service` 结果包装成 `ApiResponse`。**禁止直接写 SQL 或拼接缓存 Key**。
- **Service 层（`services/`）**：承载全部核心业务规则、权限校验、事务控制、缓存读写与上游调用。
- **Repository 层（`repositories/`）**：只负责纯数据库 CRUD，返回领域模型或 `sqlx::Error`，**不感知 HTTP 状态码、不写业务逻辑**。
- **共享协议层（`crates/shared-types`）**：所有跨 crate / 对外暴露的 DTO、枚举、响应信封统一沉淀在此，杜绝重复定义。

---

## 2. Rust 后端编码规范（核心红线）

### 2.1 错误处理：零崩溃原则
- **❌ 禁止**在任何请求处理链路中使用 `.unwrap()` 或 `.expect()`（单次请求异常绝不允许导致整个后端进程 Panic 宕机）。
- **✅ 必须**统一使用 `Result<T, AppError>` 与 `?` 向上传播错误，由 `AppError::into_response` 统一映射到标准 HTTP 状态码与业务错误码。
- 仅允许在程序启动初始化阶段（如静态正则编译、明确不可恢复的启动配置检查）使用 `.expect("清晰原因")`。

### 2.2 异步与并发规范
- **❌ 禁止**在 `async fn` 中执行阻塞式系统 IO（如 `std::thread::sleep`、同步 `std::fs` 大文件读写、同步网络请求），避免卡死 Tokio 工作线程。
- **✅ 必须**对所有外部 HTTP 请求（音源、大模型 API）显式设置 `timeout` 与 `connect_timeout`；多节点探测优先使用 `select_ok` 竞速并自动取消慢节点。

### 2.3 日志与可观测性
- **❌ 禁止**在业务代码中使用 `println!` / `dbg!` 输出日志。
- **✅ 必须**使用 `tracing::{info, warn, error, debug}` 输出**结构化字段日志**（附带 `request_id`、`user_id`、`latency_ms`），**严禁在日志中打印密码、JWT、Refresh Token 或大模型 API Key**。

```rust
// ✅ 推荐：结构化日志，不泄露敏感信息
tracing::warn!(user_id = %uid, source = "netease", error = %err, "音源解析失败，准备降级");

// ❌ 禁止：println 或打印密钥/密码
println!("login failed: password={}", req.password);
```

### 2.4 注释与可读性规范
- **每个文件顶部**：必须有 2~5 行模块职责注释，交代这个文件管什么、设计思路是什么。
- **每个 `pub` 结构体 / 关键函数**：必须写 `///` 中文文档注释，解释**“为什么这么设计”**和**边界条件**，而不仅仅是把英文函数名直译一遍。
- **单函数长度**：建议控制在 60~80 行以内（Clippy 阈值上限 120 行），嵌套超过 3 层时优先用早返回（Early Return）或拆分辅助函数。

### 2.5 静态检查与格式化（硬约束）
- 所有 Rust 代码提交前必须通过 `cargo fmt --all` 与 `cargo clippy -- -D warnings`；
- 工作区 `Cargo.toml` 统一开启 `[workspace.lints]`，消除未使用变量、未使用依赖与潜在性能隐患。

---

## 3. 前端 TypeScript / React 规范

1. **严格类型安全**：开启 `strict: true`、`noUnusedLocals: true`、`noUnusedParameters: true`，**严禁随意使用 `any`**，后端响应类型统一定义在 `src/lib/api.ts`。
2. **API 收敛原则**：React 组件中**禁止直接裸写 `fetch()`**，所有网络请求必须统一经过 `src/lib/api.ts`（便于统一注入 `Authorization: Bearer`、自动拦截 401 无感刷新 Token、切换云端服务器域名）。
3. **文件与组件拆分**：
   - 单组件超过 300 行时按视图/领域拆分为 `src/components/`、`src/pages/`、`src/hooks/`；
   - 样式变量全部收敛到 `:root` CSS Token，禁止在 JSX 中大面积散落魔法色值。
4. **格式规范**：统一遵守 `apps/desktop/.prettierrc`（2 空格缩进、单引号、行尾分号、LF 换行）。

---

## 4. 数据库与 SQL 规范

1. **命名规范**：表名使用**全小写蛇形复数**（`users`, `playlists`, `play_histories`）；字段全小写蛇形（`created_at`, `duration_ms`）；外键统一命名为 `{单数表名}_id`（如 `user_id`, `track_id`）。
2. **禁止 `SELECT *`**：所有查询语句必须显式列出所需字段，防止加列后出现隐式映射错位或带宽浪费。
3. **防 SQL 注入**：100% 使用 SQLx 参数绑定（`?1` / `$1`），**绝对禁止字符串拼接用户输入到 SQL 中**。
4. **Schema 版本化迁移**：所有建表、加字段、建索引变更只能通过递增编号的迁移脚本（`apps/server/migrations/0001_xxx.sql`）管理，**禁止手改生产数据库表结构**。
5. **时间与时区**：全栈统一使用 **UTC 时间**（PostgreSQL 用 `TIMESTAMPTZ`，SQLite 存 RFC3339 UTC 字符串），前端展示时再按用户本地时区格式化。

---

## 5. Redis 与缓存规范

1. **统一 Key 命名**：严格遵循 `mf:{模块}:{子类型}:{业务标识}`（如 `mf:search:v2:...`、`mf:rl:ai:{uid}:{date}`），禁止使用无前缀的裸 Key。
2. **强制 TTL**：所有写入 Redis 的缓存 Key **必须设置明确过期时间**，禁止写入无期限垃圾数据撑爆内存。
3. **故障降级原则**：Redis 定位是**加速与保护层**，任何 Redis 读写超时或连接断开都不能导致核心听歌/查询接口直接 500 瘫痪，必须记录 `warn` 日志并优雅降级。

---

## 6. API 接口与安全基线

- **版本化路径**：全部对外接口统一使用 `/api/v1/...`，未来发生破坏性变更时升级为 `/api/v2/...`。
- **统一响应信封**：所有 JSON 接口统一返回 `{ code, message, data, request_id, latency_ms, cache_hit }`。
- **密钥零入库**：`.env`、数据库文件、私钥文件永远留在 `.gitignore` 中，仓库只保留不含真实值的 `.env.example` 模板。
- **最小暴露原则**：生产环境出现 `500` 内部错误时，只返回通用中文提示与 `request_id`，严禁把 SQL 语句、内部 IP 或报错堆栈吐给客户端。

---

## 7. Git 分支模型与 Commit 规范

### 分支约定
- `main`：稳定发布分支，只接受经过验证的 `dev` 合并，随时可用于云服务器部署；
- `dev`：日常开发集成分支；
- `feat/<模块>` / `fix/<问题>`：较大功能（如 `feat/auth-jwt`、`feat/ai-sse`）从 `dev` 切出，自测通过后合回 `dev`。

### 约定式提交（Conventional Commits）
格式：`<type>(<scope>): <简明描述>`

| Type | 含义 | 示例 |
| :--- | :--- | :--- |
| `feat` | 新功能 | `feat(auth): implement Argon2 register and JWT login` |
| `fix` | 修复缺陷 | `fix(music): decode kuwo html entities in track title` |
| `refactor` | 代码重构（不改变外部行为） | `refactor(server): extract service and repository layers` |
| `perf` | 性能优化 | `perf(core): switch stream resolver to select_ok racing` |
| `docs` | 文档与注释 | `docs: add enterprise coding standards and architecture RFC` |
| `chore` | 工程配置、构建、依赖、CI | `chore(ci): add GitHub Actions clippy and build workflow` |
| `test` | 补充或修改测试 | `test(auth): add unit tests for token rotation` |

### 提交前自检命令
```powershell
pnpm check:all   # 一键跑完 Rust 格式检查 + Clippy 静态检查 + 前端 TS 构建校验
```
