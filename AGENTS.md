# MusicFree AI 协作与开发指引

本文件供 **反重力 IDE（Antigravity）** 与 **Codex CLI** 共同读取，用于统一团队的日常开发流程与底线约束。

---

## 1. 最高工程基准

- 项目完整架构约束、技术栈锁定与 CI/CD 规范见 **[`.specify/memory/constitution.md`](./.specify/memory/constitution.md)**。
- 任何代码改动不得违背宪法原则；如确需突破约束（如新增框架或跨层调用），必须先向开发者书面说明并获得明确批准。

---

## 2. 团队开发“红绿灯”分级（避免流程过重）

按改动规模选择对应方式，**不要一刀切**：

- 🟢 **小改动（直接改，不走方案流程）**
  - 适用：改文案、微调样式、修单文件小 Bug、补注释或小幅重构。
  - 做法：直接说明需求让 AI 修改，改完遵守宪法底线并跑对应自检即可。
- 🟡 **常规功能与跨文件改动（推荐 2 步极简流程）**
  - 适用：新增接口、新增页面/组件、涉及前后端联调、修改 2 个以上核心文件。
  - 做法：
    1. 发送 **`/dev-design <一句话需求>`**（Codex CLI 用 `$dev-design`）：AI 只出精简方案并停下汇报，不改代码；
    2. 确认方案没问题后，发送 **`/dev-go`**（Codex CLI 用 `$dev-go`）：AI 按清单编码并跑通门禁自检。
- 🔴 **跨模块大重构 / 复杂架构设计（完整 Spec Kit 流程）**
  - 适用：大型多阶段功能、核心数据模型或播放引擎大改。
  - 做法：按需分步调用 `/speckit-specify` → `/speckit-clarify` → `/speckit-plan` → `/speckit-tasks` → `/speckit-implement`。

---

## 3. 高频红线速查（摘要）

1. **绝不擅自新增未锁定生态**：不引入 ORM、Tailwind CSS、Redux/Zustand、React Router、ESLint 或 Vitest/Jest。
2. **后端四层单向依赖**：`middleware/` → `routes/` → `services/` → `repositories/`，禁止在 `routes/` 写 SQL，禁止新增 `routes` 直连 `repositories`。
3. **Rust 零崩溃零警告**：生产代码严禁 `.unwrap()`、`.expect()`、`dbg!()`、`todo!()`、`println!`；SQL 严禁 `SELECT *` 与字符串拼接；表变更须同步 SQLite 与 PostgreSQL 双份迁移。
4. **前端与原生桥接收敛**：业务网络请求统一走 `apps/desktop/src/lib/api.ts`，Tauri 原生音频/下载能力统一走 `apps/desktop/src/lib/audioEngine.ts`（并兼容纯 Web 预览不报错）。
5. **分支与版本保护**：日常改动仅合入 `dev`，绝不直接向 `main` 盲推；变更桌面版本号时必须同步修改根 `Cargo.toml`、`tauri.conf.json`、`apps/desktop/src/lib/version.ts`。

---

## 4. 交付前必跑门禁

- 通用检查：`pnpm check:all`、`pnpm test:rust`、`node .rigour/bin/rigour.mjs check`（Rigour 质检，禁止私自修改 `rigour.yml` 放宽规则）
- 改动 `apps/desktop/src-tauri/**` 时追加：
  - `cargo clippy -p musicfree-desktop --all-targets -- -D warnings`
  - `cargo test -p musicfree-desktop --lib`
