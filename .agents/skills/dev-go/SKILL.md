---
name: dev-go
description: >-
  MusicFree 团队日常需求“按确认后的方案编码实现并跑通质量门禁”的统一入口。当开发者确认 /dev-design 生成的方案后，调用 /dev-go（或 $dev-go）开始施工或断点续做未完成任务时使用。
---

# 团队极简施工入口（dev-go）

本技能负责严格依据已确认的方案文档逐项编码、更新任务进度，并在交付前跑通 MusicFree 宪法规定的本地质量门禁。

## 执行步骤

### 第一步：定位当前需求文档
1. 如果用户在命令后指定了具体目录或编号（如 `/dev-go 001` 或 `/dev-go specs/001-sleep-timer`），则以指定目录为准。
2. 否则读取 `.specify/feature.json` 中的 `feature_directory`。
3. 检查目标目录下是否至少存在 `plan.md` 与 `tasks.md`（推荐同时有 `spec.md`）：
   - 如果找不到目录或缺少 `plan.md` / `tasks.md`，**立刻停止**并提示用户：“未找到待执行的方案文档，请先运行 `/dev-design <你的需求>` 生成并确认方案后再执行 `/dev-go`。”

### 第二步：完整加载上下文与宪法红线
在修改任何代码前，先读取以下 4 份文件：
1. `.specify/memory/constitution.md`（最高工程治理基准）
2. `<FEATURE_DIR>/spec.md`
3. `<FEATURE_DIR>/plan.md`
4. `<FEATURE_DIR>/tasks.md`
5. 若当前会话已连接 **Rigour MCP**，开工前先查询本次涉及文件的历史避坑规则与团队记忆（未连接则跳过）。

检查 `tasks.md` 中是否全部已完成：
- 如果所有任务都已标记为 `- [x]`，提示用户所有任务已完成，并询问是否需要重新运行门禁验证或开启新需求。
- 如果存在部分 `- [x]` 和部分 `- [ ]`，说明是**断点续做**，跳过已完成项，从第一条未完成项 `- [ ]` 继续执行。

### 第三步：严格按清单逐项施工
1. 按照 `tasks.md` 的顺序逐项完成编码与测试编写。
2. 每完成一项任务，**立即将 `tasks.md` 中对应条目从 `- [ ]` 更新为 `- [x]`**，便于中途暂停、跨对话或换人接手。
3. 编码全程必须严守宪法底线：
   - **后端**：严格 `routes -> services -> repositories` 单向调用；禁止在 `routes` 写 SQL；禁止 `SELECT *`、字符串拼接 SQL；禁止生产代码使用 `.unwrap()`、`.expect()`、`dbg!()`、`todo!()`、`println!`；表变更必须同步更新 SQLite 与 PostgreSQL 双份迁移脚本；Redis 异常必须优雅降级至 Moka。
   - **前端/桌面端**：严禁擅自引入 Tailwind / Redux / Zustand / ESLint 等未锁定依赖；HTTP/SSE 请求统一收敛于 `apps/desktop/src/lib/api.ts`，Tauri 桥接收敛于 `apps/desktop/src/lib/audioEngine.ts` 并兼容纯 Web 预览降级；TypeScript 保持零 `any` 滥用与严格模式通过。
   - **变更控制**：若施工途中发现 `plan.md` 存在重大遗漏、需要偏离原定架构或新增外部依赖，**先暂停并向用户说明原因**，征得同意后再继续，不要擅自扩大修改范围。

### 第四步：完工前强制运行本地质量门禁
所有编码任务完成后，**必须实际执行**对应自检命令（不可跳过，也不可通过注释测试或添加全局 `#[allow(...)]` 掩盖警告）：

1. **通用必跑门禁**：
   - `pnpm check:all`（格式检查 + 后端 Clippy 零警告 + 前端 TS 与 Vite 构建）
   - `pnpm test:rust`（后端与核心 crate 测试）
   - `node .rigour/bin/rigour.mjs check`（Rigour 本地代码质检：拦截幻觉导入、硬编码密钥、安全漏洞与质量漂移；严禁私自修改 `rigour.yml` 放宽阈值来绕过检查）
2. **条件追加门禁**：
   - 若改动涉及 `apps/desktop/src-tauri/**`，必须追加执行：
     - `cargo clippy -p musicfree-desktop --all-targets -- -D warnings`
     - `cargo test -p musicfree-desktop --lib`
   - 若本次需求涉及应用版本号变更，必须核对三处版本完全一致：
     - 根目录 `Cargo.toml`（`[workspace.package].version`）
     - `apps/desktop/src-tauri/tauri.conf.json`（`version`）
     - `apps/desktop/src/lib/version.ts`（`FALLBACK_APP_VERSION`）
3. 如果任一门禁报错，必须定位根因并修复后重新验证，直到全部通过；若遇环境限制无法修复，如实报告详细报错。
4. 门禁全绿后，将 `tasks.md` 中最后一条验收任务勾选为 `- [x]`。

### 第五步：交付汇报（不擅自提交 Git）
1. **不要自动执行 `git commit` 或 `git push`**，将提交控制权留给开发者。
2. 用简明中文输出交付清单：
   - **完成进度**：`tasks.md` 已完成项数 / 总项数。
   - **核心改动文件**：按模块简述修改内容。
   - **门禁自检结果**：逐项列出实际跑过的命令及通过状态。
   - **人工验收建议**：给出 1~3 步最直接的手工体验验证路径，并提示开发者确认后按 Conventional Commits 规范提交代码。
