# SDD 工作流

| 项 | 内容 |
| --- | --- |
| 状态 | 现行 |
| 更新日期 | 2026-12-29 |
| 负责人 | 项目负责人 |

> 本文是项目宪法的一部分，是**初始开发**与**功能优化**的统一约束。MusicFree 当前为老项目中途接入（**阶段 B**）：不追溯补写存量历史特性 spec，仅从新纳入或改造的特性开始执行本流程。

## 1 七步流程

```text
Constitution → Specify → Clarify → Plan → Tasks → Implement → Validate
```

| 步骤 | 做什么 | 产出 | 完成条件 |
| --- | --- | --- | --- |
| 1 Constitution | 确立红线、技术基线、文档规范、本流程 | `docs/constitution/` | 用户确认 |
| 2 Specify | 从已确认需求拆特性，写 spec | `spec.md`（验收标准 `AC-n`） | 需求引用非空且指向现行文档 |
| 3 Clarify | 清零 spec 的未决问题并回写 | 回写后的 `spec.md` | 「需要确认」无待确认项，用户确认 |
| 4 Plan | 在红线与架构内定方案，派生用例 | `plan.md`、`cases.md` | 必备章节齐全，红线声明已写 |
| 5 Tasks | 拆成可在一个 worktree 内完成的任务，纳入迭代 | `tasks.md`、`iteration.md` | 每项有目标、关联用例、分支、状态 |
| 6 Implement | 在独立 worktree 开发并提交 | 任务分支提交 | 工作区干净，已提交，门禁通过 |
| 7 Validate | 合入前验证、合入、集成分支复验 | 执行记录（分支+提交+用例指纹） | 两次验证均通过 |

**上游未完成，不进下游**：需求未确认不 Specify；spec 有未决项不 Plan；plan 缺红线声明不 Tasks。

## 2 阶段文档路由

| 步骤 | 必读（依赖） | 产出 | 下游读取 |
| --- | --- | --- | --- |
| 1 Constitution | 无 | 红线、技术基线、文档规范、本文 | 所有步骤 |
| 2 Specify | 宪法；需求依据索引 | `spec.md` | Clarify 读「需要确认」；Plan 读「验收标准」「需求引用」 |
| 3 Clarify | 宪法（红线）；`spec.md`；相关架构 | 回写后的 `spec.md` | Plan 读更新后的 `spec.md` |
| 4 Plan | **宪法（红线、技术基线）；相关架构文档；已澄清 `spec.md`** | `plan.md`、`cases.md` | Tasks 读「方案概述」「实施分解」「验证方式」 |
| 5 Tasks | `plan.md`、`cases.md` | `tasks.md`、`iteration.md` | Implement 读任务、分支与关联用例 |
| 6 Implement | `tasks.md`、`plan.md`、宪法红线 | 任务分支提交 | Validate 读提交 |
| 7 Validate | `cases.md`、`spec.md` 验收标准、提交 | 执行记录 | 关闭任务；有效结论回写 spec/plan |

## 3 初始开发与中途接入（阶段 B）

1. 先核对 `sdd.requirements_index`：未配置固定 PRD 时必须先提示用户自行判断（A 先拟轻量需求草稿 / B 直接澄清进 `spec.md` / C 补绑已有 PRD），不擅自假设；存量特性在被修改时才反向整理 `spec.md` 并列入 `adoption.adopted_features`。
2. **用户必审 `spec.md`** 并走 Clarify 清零；L1 级小改动可采用轻量单文件 `spec.md`，L2/L3 下游 `plan.md`、`cases.md`、`tasks.md` 由模型派生、用户抽查。
3. **上下文节流与 MCP 闭环**：脚本只执行不读源码；Clarify 确认后与合入复验前建议 `/compact`；编码遵循 Rigour MCP 四步闭环（`brief/context_scope → check_pattern → review → remember`）。
4. 按任务建独立 worktree 开发：合入前按 `gates.scoped_checks` 执行受影响范围快检与 UI 实测（纯前端改动不触发 Rust 冷编译）→ `--no-ff` 合入 `dev` → `dev` 复验 → 关闭任务并跑 `check_stale.py`。

## 4 功能优化（变更）

1. **入口只有 spec，其次是验收用例**；不得先改下游再补 spec。
2. 先判级并列出**影响清单**（C0 仅文字修订；C1 细化验收并重开旧任务；C2 增删验收；C3 范围变化经确认调迭代）。
3. 传导按绑定关系（`AC-n → TC → T → 迭代`）最小更新，不整层重写；小改动只**重新打开**已有任务，不另建。

## 5 工作区与 git

1. **一个任务一个 worktree、一个分支**，不在主工作区直接改代码；集成分支为 `dev`。
2. 验证对象必须是**具体提交**，记录分支与短哈希；合入前在 worktree 验证，合入 `dev` 后在 `dev` 复验。
3. 复验通过后才关闭任务、清理 worktree 与临时分支，并运行 `check_stale.py` 汇报清理建议。
4. 合入方式：`merge --no-ff`；回滚使用 `git revert`；不得使用 `--no-verify` 绕过钩子。

## 6 评审、回写与清理

1. 评审报告不落盘，有效结论回写 `spec.md` / `plan.md`；涉及技术选型或架构取舍的新决策写入 `docs/adr/NNNN-标题.md`。
2. 迭代结束后运行过期与规模检查，清理由用户逐项确认，不自动删除。
3. 文档只描述当前事实，变更历史由 git 承担；规则措辞变更须同步 `AGENTS.md` 与 `rigour.yml`。
