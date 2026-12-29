# Rigour MCP 增量闭环与 Git Hook 补位

> 本节指导如何把 Rigour MCP 从“启动打个招呼”升级为贯穿开发全周期的**省 Token + 增量审校引擎**，避免仅依赖全量 CLI 扫描导致大量存量历史告警淹没上下文。

## 1 四步 MCP 闭环（替代盲目通读与全量刷屏）

当项目配置了 `rigour` MCP（`.mcp.json`）时，在 Implement 与 Validate 阶段按以下四步串联：

| 阶段 | 调用工具 | 作用与省本效果 |
| --- | --- | --- |
| **1. 调研前（动工定范围）** | `rigour_brief` + `rigour_recall` + **`rigour_context_scope`** | 先取团队硬规则与历史避坑记忆，再用 `context_scope(goal)` 获取 3～10 个最小编辑文件及签名，**禁止盲目通读千行单体源码** |
| **2. 新建前（防重复造轮子）** | **`rigour_check_pattern`** | 新建函数、Service、DTO、Composable、工具类或 UI 组件前检查仓内是否已有同类实现，避免重复逻辑漂移 |
| **3. 提交前（增量差量审校）** | **`rigour_review`** →（如有失败）`rigour_get_fix_packet` | 只审查**本次改动引入的增量问题**，屏蔽全仓存量历史 NOTE；拿到精准修复包后一次改完 |
| **4. 关闭前（沉淀团队记忆）** | **`rigour_remember`** | 任务关闭时将本次高价值避坑结论（如环境特例、跨端契约约定、特殊阈值原因）写入记忆库，供后续会话复用 |

## 2 Worktree 与 CLI 协同注意事项

1. **`cwd` 必须指向当前实际开发的 worktree 路径**：切到独立 worktree 后，调用 `rigour_review` / `rigour_check` 时务必传入 worktree 根目录，确保检查的是任务分支上的真实改动，而非主工作区旧代码。
2. **MCP 优先、CLI 兜底**：
   - 日常开发迭代自检优先用 `rigour_review`（增量、低上下文噪声）；
   - 合入集成分支前或 CI 流水线中运行项目 CLI（如 `node .rigour/bin/rigour.mjs check` / `npx rigour check`）作为最终基线兜底；
   - 若 worktree 内缺少本地 `.rigour/` 缓存文件，优先使用 MCP 或在主仓路径执行只读对照，不向任务分支提交 `.rigour/` 临时缓存。
3. **记忆克制原则**：`rigour_remember` 只存**跨任务可复用的稳定规律**（每任务 0～2 条，短小精炼），不存一次性业务需求正文或临时调试流水。

## 3 C 层流程规则的 Git Hook 硬拦截补位

内置规则 G-07～G-10（改行为先改 spec、spec 与代码同次提交、禁用 `--no-verify`、一任务一 worktree）属于流程类约束，Rigour 无法单靠字面扫描硬拦。建议项目在真实仓库挂载本地 Git Hook（如 `lefthook`、`husky` 或轻量 `.githooks/pre-commit`），并将以下检查交由钩子与 CI 执行：

| 检查项 | 推荐落点 | 说明 |
| --- | --- | --- |
| 合并冲突标记（`<<<<<<<` / `>>>>>>>`）与密钥防泄漏 | `pre-commit` | 秒级机械拦截 |
| 禁止直接提交至受保护集成分支/发布分支（如 `main`） | `pre-commit` + 远端分支保护 | 防止误在主工作区或发布分支提交 |
| 改了受管特性源码却未同步 `spec.md` | `pre-commit`（警告或阻断）+ CI | 落实 G-07 / G-08 |
| 全量测试、跨模块编译与契约校验 | CI（PR / Merge Gate） | 避免在每个 worktree 重复冷编译拖慢开发 |

## 4 不同技术栈的 Rigour 阈值调优原则

不要把一套默认阈值机械套用到所有技术栈，各项目应在 `rigour.yml` 按语言特性调优（不弱化安全与红线门禁）：

- **Rust / 后端服务**：保持严格错误零 Panic、分层依赖检查与安全扫描；对单文件测试代码豁免业务行数上限。
- **Java（Spring Boot）**：严格约束 `controller/`、`service/`、`manager/` 复杂度与分层；对 `**/entity/**`、`**/dto/**`、`**/vo/**`、`**/generated/**` 等数据模型目录放宽行数与方法数限制，避免 POJO 刷屏误报。
- **Vue / React 前端**：Vue SFC 含模板/脚本/样式三段，建议将 `max_file_lines` 适当放宽至 `450～500` 行，同时强制复杂状态/算法下沉至纯 TS 的 `composables/` 或 `lib/`（保持低复杂度 ≤ 8 并配纯逻辑单测）。
