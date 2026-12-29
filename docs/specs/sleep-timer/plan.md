# 睡眠定时（定时停止播放）方案

| 项 | 内容 |
| --- | --- |
| 状态 | 现行 |
| 更新日期 | 2026-12-29 |
| 负责人 | 项目负责人 |
| 依据 spec 指纹 | 6b9e25ff8e |

> 依赖：[01-工程红线.md](../../constitution/01-工程红线.md)、[02-技术基线.md](../../constitution/02-技术基线.md)、[spec.md](./spec.md)。

## 1 目标与范围

- 覆盖：AC-1、AC-2、AC-3、AC-4、AC-5、AC-6、AC-7。
- 不覆盖：定时起播（音乐闹钟）、系统托盘常驻、应用退出后唤醒、自动关机/退应用、云端多设备同步。

## 2 约束声明

| 红线 | 适用原因 | 如何不违反 |
| --- | --- | --- |
| R-04 | 本特性新增桌面端组件 `SleepTimerControl.tsx` | 纯本地状态与 `localStorage` 持久化，组件内不调用任何 `fetch(` 或网络请求 |
| R-05 | 涉及桌面端前端状态管理、UI 与定时逻辑 | 仅使用现有 React 19、TypeScript 5.7、原生 CSS Token 与 `lucide-react`，不新增任何 npm 或 Cargo 依赖 |
| R-08 | 涉及日常功能开发与分支合入 | 全流程在独立 worktree 任务分支 `feat/sleep-timer` 开发，验证后以 `--no-ff` 合入 `dev`，不推送 `main` |

- 适用的架构约束：严格遵守桌面端单向分层，不修改 `apps/server` 与 `crates/*`，不修改 `src-tauri` 原生壳，确保纯 Web 预览与 Tauri 桌面端完全一致运行。
- 适用的技术基线：TypeScript 严格模式、`pnpm --filter @musicfree/desktop build` 零错误、遵守 Rigour 文件行数与函数复杂度基线、定时器在卸载与取消时完整清理。

## 3 方案概述

将睡眠定时拆分为纯业务逻辑模块与轻量展示浮层组件，最小侵入式接入 `App.tsx` 的 `<audio>` 生命周期与底部播放控制栏：

1. **纯状态与持久化引擎**（`apps/desktop/src/lib/sleepTimer.ts`）：集中管理定时状态机、预设与输入校验、墙钟剩余时长计算、格式输出、最后 5 秒线性淡出增益计算、`localStorage` 读写容错与重启恢复策略。
2. **底部控制栏入口与配置浮层**（`apps/desktop/src/components/SleepTimerControl.tsx`）：遵循 `Monochrome Obsidian Studio` 视觉规范，在底栏右侧呈现静默/高亮状态按钮与向上弹出的配置浮层（预设、自定义分钟、等本曲播完开关、独立本曲止、`+10 分钟` 与取消）。
3. **播放器生命周期对接**（`apps/desktop/src/App.tsx` 与 `apps/desktop/src/styles/index.css`）：仅在倒计时运行态挂载单一定时器，统一处理到期前 5 秒平滑淡出、先暂停后恢复音量、冲刷播放历史、`onEnded` 拦截、清空队列清理以及 `Esc` 收起。

## 4 接口与契约

本特性不新增或修改任何后端 HTTP/SSE 接口、Tauri 原生命令或数据库契约。前端模块内部边界如下：

- 纯状态模块：[sleepTimer.ts](../../../apps/desktop/src/lib/sleepTimer.ts) 导出状态模型、常量及纯函数。
- 界面组件：[SleepTimerControl.tsx](../../../apps/desktop/src/components/SleepTimerControl.tsx) 通过单向 Props 与回调接入 `App.tsx`。

## 5 实施分解

| 步骤 | 内容 | 对应 AC | 依赖 |
| --- | --- | --- | --- |
| 1 | 实现本机持久化、倒计时计算、输入校验与音量淡出纯逻辑模块 `sleepTimer.ts` | AC-2、AC-3、AC-4、AC-6、AC-7 | 无 |
| 2 | 实现底部控制栏按钮、配置浮层组件 `SleepTimerControl.tsx` 及暗黑极简样式 | AC-1、AC-2 | 步骤 1 |
| 3 | 在 `App.tsx` 集成定时调度、5 秒淡出与音量还原、`onEnded` 拦截、队列清空与 `Esc` 联动 | AC-1、AC-3、AC-4、AC-5、AC-6、AC-7 | 步骤 1、2 |

## 6 风险与回退

| 风险 | 触发条件 | 应对 / 回退 |
| --- | --- | --- |
| 窗口最小化或后台标签页定时器降频导致倒计时漂移 | 浏览器节流 `setInterval` 间隔 | 始终使用 `endsAtMs - Date.now()` 墙钟差值计算剩余时长与到期判断，不依赖 tick 累计 |
| 淡出暂停瞬间出现音量回弹爆音 | 先还原 `audio.volume` 再执行 `audio.pause()` | 严格保证先调用 `audio.pause()` 再恢复 `audio.volume = volumeRef.current` |
| 淡出过程中用户主动拖动音量条被淡出循环覆盖 | 剩余时间 ≤ 5 秒且用户拖动滑块 | 维护 `fadeBypassedRef`，手动调音量立即跳过本轮淡出并即时生效 |
| `localStorage` 异常或旧数据损坏导致白屏 | 隐私模式禁用存储或手工改坏 JSON | 读写统一 `try/catch` + 字段类型校验，异常时静默回退默认状态 |
| 上线后需回退 | 复验发现阻塞问题或业务变更 | 本特性零迁移零后端改动，在 `dev` 对合并提交执行 `git revert -m 1` 即可完整回退 |

## 7 验证方式

| AC | 验证方式 | 用例范围 |
| --- | --- | --- |
| AC-1 | 桌面端/Web 预览实测底部按钮未启用、倒计时（分秒/时分秒）与「本曲止」三态展示 | TC-F01-001 |
| AC-2 | 界面交互测试浮层开合、外部点击/`Esc`、预设、自定义输入非法拦截、`+10 分钟` 与取消 | TC-F01-002、TC-F01-003 |
| AC-3 | 逻辑自动化测试 + 实测倒计时到期自动暂停、历史冲刷、已暂停/空队列静默结束 | TC-F01-004、TC-F01-005 |
| AC-4 | 实测独立「播完当前歌曲停止」、等本曲播完开关在各播放模式下拦截切歌及空队列提示 | TC-F01-006、TC-F01-007 |
| AC-5 | 实测定时期间手动暂停/恢复/拖动/切歌共存，以及本曲止模式下清空队列自动取消 | TC-F01-008 |
| AC-6 | 逻辑自动化测试 + 实测最后 5 秒音量线性淡出、暂停后音量还原及中途取消/延长/调音量打断淡出 | TC-F01-009 |
| AC-7 | 逻辑自动化测试 + 实测游客/登录态持久化、刷新恢复未过期倒计时、过期与坏数据容错清理 | TC-F01-010 |

## 8 需要确认

无。方案完全位于既有架构与工程红线内。

## 9 架构与数据模型

- **模块边界**：仅改动 `apps/desktop/src/`（新增 `lib/sleepTimer.ts`、`components/SleepTimerControl.tsx`，最小化接入 `App.tsx` 与 `styles/index.css`）；不涉及 `crates/*`、`apps/server` 与 `apps/desktop/src-tauri`。
- **数据模型**：无数据库表与迁移；使用 `localStorage` 键 `musicfree.sleep_timer.v1` 持久化 `SleepTimerState`（`mode`、`endsAtMs`、`finishCurrentTrack`、`waitingTrackEnd`、`customMinutes`、`preferFinishCurrentTrack`）。

## 10 权限、失败处理与异常空态

- **权限**：无需登录即可使用，游客与登录用户在客户端权限一致；仅登录用户会在自动暂停/完播时沿用既有 `flushPlayHistory` 上报听歌历史。
- **失败处理**：`localStorage` 不可用或内容损坏时静默降级为内存态运行并回退默认偏好；自定义分钟非法输入阻止提交并在浮层展示明确提示。
- **异常与空态**：无曲目播放时支持正常设置倒计时（到期静默结束不误播），但点击独立「播完当前歌曲后停止」时提示「当前未在播放歌曲」且不进入无效挂起态；纯 Web 预览与 Tauri 桌面端共用同一套浏览器标准音频与存储 API，无需降级分支。

## 11 页面与路由、组件与状态

- **页面与路由**：不新增主视图标签或路由；入口收敛在 `App.tsx` 底部 `.player-bar > .dock-right` 中，紧邻音量控制与队列按钮，微调 `.player-bar` 右列宽度保证倒计时展开时不挤压折行。
- **组件与状态**：`SleepTimerControl` 仅维护浮层自定义输入草稿与校验错误态；真实定时状态与剩余毫秒数由 `App.tsx` 单一数据源驱动并同步 `<audio>` 实例与 `localStorage`，不绕过 `api.ts` / `audioEngine.ts`。
