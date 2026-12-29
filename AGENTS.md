# MusicFree 智能体入口（唯一事实源）

> 本文件是所有智能体与开发者的唯一入口。规则正文在 `docs/constitution/`，工作流在 `docs/sdd/workflow.md`。不要在其他位置复制规则。
> 规则用英文命令句书写，便于 Rigour 识别；改动措辞会改变规则 id，须同步 `rigour.yml` 的 `rules:`。

## 0 内置规则（project-doc-governance，必加，措辞不得改动）

> 以下规则由 `project-doc-governance` 提供，唯一来源 `.agents/skills/project-doc-governance/assets/builtin-rules.yml`。**逐字写入，不得改措辞**。

- Never create a `reviews/`, `changes/` or `archive/` directory under any documentation root.
- Never create or keep a file named `CHANGELOG.md` under any documentation root.
- Never commit a file containing a merge conflict marker line starting with `<<<<<<<` or `>>>>>>>`.
- Never put a version number or a date in the file name of a `.md` document.
- Never add a new `.md` file outside `docs/` and the directories defined in `docs/constitution/03-文档规范.md`.
- Always confirm or update `spec.md` before changing behaviour.
- Always commit a spec change and the matching code change together.
- Never bypass the commit hook with `--no-verify`.
- Always use one worktree and one branch per task.

## 1 项目红线（摘要，详表见 `docs/constitution/01-工程红线.md`）

- Never use `unwrap()`, `expect()`, `dbg!`, `todo!` or `println!` in production Rust code under `apps/server/src/` or `crates/`.
- Never write SQL queries or `SELECT *` inside `apps/server/src/routes/`.
- Never enable Gzip compression on binary, audio or SSE responses outside `CompressJsonAndTextOnly` in `apps/server/src/lib.rs`.
- Never call raw `fetch(` directly inside `apps/desktop/src/components/`.
- Never add `tailwindcss`, `redux`, `zustand`, `react-router`, `eslint` or `diesel` dependencies without an approved ADR.
- Never update `apps/server/migrations/sqlite/` without adding the matching migration in `apps/server/migrations/postgres/`.
- Never commit real `.env` files, private keys, JWT secrets or database files to git.
- Never push daily development changes directly to `main` branch.

## 2 SDD 工作流

Constitution → Specify → Clarify → Plan → Tasks → Implement → Validate，详见 [docs/sdd/workflow.md](docs/sdd/workflow.md)；当前项目接入阶段为 **B（老项目中途接入）**，仅对纳入规范的新增/改动特性执行完整闭环。

## 3 文档地图

| 位置 | 用途 |
| --- | --- |
| `docs/constitution/` | 工程红线、技术基线、文档规范（最高约束） |
| `docs/sdd/` | SDD 七步流程与模板 |
| `docs/adr/` | 架构决策记录，只增不改 |
| `docs/specs/` | 按特性隔离的 `spec.md` / `plan.md` / `tasks.md` / `cases.md` |
| `docs/ARCHITECTURE.md` 等 | 既有参考手册（与宪法冲突时以宪法为准） |

## 4 智能体行为约定与门禁

- 以代码与本入口为准；信息缺失或无固定 PRD 时先提示用户自行判断，不自行假设。
- 凡涉及项目文档新增、修改、移动、删除、拆分或功能开发/需求变更，调用 `.agents/skills/project-doc-governance/SKILL.md` 执行对应检查（校验脚本只执行取输出，不读 `scripts/*.py` 源码）。
- **Rigour MCP 四步闭环**：调研前调 `rigour_brief` / `rigour_recall` / `rigour_context_scope` 定最小范围；新建函数或组件前调 `rigour_check_pattern`；提交前优先调 `rigour_review`（增量审校）；关闭任务前用 `rigour_remember` 沉淀高价值避坑记忆。
- **分层门禁**：独立 worktree 合入前按 `.agents/doc-governance.yml` 的 `gates.scoped_checks` 运行受影响范围快检（纯前端改动不触发 Rust 冷编译）+ Rigour 审校；集成分支 `dev` 复验或涉及后端改动时运行 `pnpm check:all`、`pnpm test:rust`、`node .rigour/bin/rigour.mjs check`（改动 `apps/desktop/src-tauri/**` 时追加 `cargo clippy -p musicfree-desktop --all-targets -- -D warnings` 与 `cargo test -p musicfree-desktop --lib`）。

## 5 开发环境与预装

- 项目级 MCP 配置见 `.mcp.json`（含 `rigour` MCP）；长任务建议在 Clarify 确认后与合入复验前执行 `/compact`。
- 必备工具：`node >=22.0.0`、`pnpm >=11.0.0`、`cargo >=1.82.0`、`python >=3.11.0`（含 `pyyaml`）；多 worktree 开发建议配置共享 `CARGO_TARGET_DIR`。
