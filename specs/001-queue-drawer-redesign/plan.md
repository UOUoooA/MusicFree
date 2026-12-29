# 技术方案：右侧播放队列悬浮抽屉视觉与交互重构

## 1. 拟修改与新增的文件清单

| 操作 | 文件路径 | 核心职责 |
| --- | --- | --- |
| **新增** | `apps/desktop/src/components/QueueDrawer.tsx` | 独立封装新版右侧悬浮曜石毛玻璃播放队列组件：承载精密头部、队列搜索、两步确认清空、播放模式条、「正在播放」聚焦卡、唱片感曲目列表、零依赖 Pointer Events 拖拽排序、一键定位当前播放与空态引导。 |
| **修改** | `apps/desktop/src/App.tsx` | 移除原有内联简易 `.queue-drawer` JSX，接入 `QueueDrawer`；新增队列变更处理回调（单曲移除 `handleRemoveQueueTrack`、下一首插队 `handleMoveQueueTrackNext`、拖拽重排 `handleReorderQueue`、安全清空 `handleClearQueue`）；新增非输入态 `Q` 键开关队列并更新底栏队列按钮提示。 |
| **修改** | `apps/desktop/src/styles/index.css` | 重构第 5 节（`/* ================= 5. 右侧滑出：播放队列抽屉 ================= */`）：修复被顶栏遮挡的定位问题，实现悬浮曜石毛玻璃容器、硬件加速开合动效、正在播放局部柔光聚焦卡与 2px 进度微条、唱片感行项悬浮双态、拖拽指示线、脉冲高亮及精致空态样式（同时支持 `prefers-reduced-motion` 降级）。 |

> 说明：本次需求为纯前端桌面 UI 与交互升级，不涉及 `apps/server/`、`crates/` 及 `apps/desktop/src-tauri/` 任何代码与配置变更。

## 2. 核心数据结构、接口契约与状态流转

### 2.1 `QueueDrawerProps` 组件契约

在 `apps/desktop/src/components/QueueDrawer.tsx` 中定义严格 TypeScript 接口（零 `any`，复用 `api.ts` 导出的 `Track`）：

```ts
export type PlayMode = 'loop' | 'single' | 'shuffle';

export interface QueueDrawerProps {
  open: boolean;
  playlist: Track[];
  currentIndex: number;
  playing: boolean;
  buffering: boolean;
  playMode: PlayMode;
  currentTime: number;
  duration: number;
  favIdSet: Set<string>;
  downloadedIds: Set<string>;
  quickStartFavoriteCount: number;
  canQuickStartDiscover: boolean;
  onClose: () => void;
  onPlayAt: (index: number) => void;
  onTogglePlay: () => void;
  onCyclePlayMode: () => void;
  onMoveToNext: (index: number) => void;
  onReorder: (fromIndex: number, toIndex: number) => void;
  onRemoveAt: (index: number) => void;
  onClear: () => void;
  onToggleFavorite: (track: Track) => void;
  onOpenAddMenu: (e: React.MouseEvent, track: Track) => void;
  onOpenArtist: (name: string) => void;
  onQuickPlayFavorites: () => void;
  onQuickPlayDiscover: () => void;
  onExploreDiscover: () => void;
}
```

### 2.2 队列变更状态流转（收敛于 `App.tsx`）

1. **拖拽重排 `handleReorderQueue(fromIndex, toIndex)`**：
   - 校验边界 `0 <= fromIndex, toIndex < playlist.length` 且 `fromIndex !== toIndex`；
   - 复制数组执行 `splice(fromIndex, 1)` 与 `splice(toIndex, 0, moved)`；
   - 精准映射 `currentIndex`：
     - `currentIndex === fromIndex` → `toIndex`
     - `fromIndex < currentIndex && toIndex >= currentIndex` → `currentIndex - 1`
     - `fromIndex > currentIndex && toIndex <= currentIndex` → `currentIndex + 1`
   - 置空 `preloadedNextKeyRef.current = null`，使本地 SSD 下一首预加载机制自动对齐新顺序。

2. **设为下一首播放 `handleMoveQueueTrackNext(index)`**：
   - 若 `currentIndex < 0`，目标插入位 `target = 0`；
   - 若 `index === currentIndex` 或 `index === currentIndex + 1`，直接跳过；
   - 否则计算重排后位置：`target = index < currentIndex ? currentIndex : currentIndex + 1`，复用 `handleReorderQueue(index, target)` 并触发 Toast `已设为下一首播放：《${track.title}》`。

3. **单曲移出队列 `handleRemoveQueueTrack(index)`**：
   - 若移除非当前行：过滤出 `nextList`，当 `index < currentIndex` 时 `currentIndex - 1`，并置空 `preloadedNextKeyRef.current = null`；
   - 若移除当前行：
     - 先调用 `flushPlayHistory(false)`；
     - 若移除后列表为空，复用 `handleClearQueue()` 完整重置播放态与 `<audio>`；
     - 若移除后仍有曲目，计算 `nextIdx = Math.min(index, nextList.length - 1)`：若当前处于 `playing` 则调用 `playTrackList(nextList, nextIdx)` 顺滑续播；若当前处于暂停，则更新 `playlist`、`currentIndex`、`<audio>.src` 与歌词并保持暂停态，不突兀出声。

4. **安全清空队列 `handleClearQueue()`**：
   - 先调用 `flushPlayHistory(false)`；
   - 重置 `playlist = []`、`currentIndex = -1`、`lyrics = []`、`currentTime = 0`、`duration = 0`、`playing = false`、`buffering = false`、`preloadedNextKeyRef.current = null`；
   - 对 `audioRef.current` 执行 `pause()`、`removeAttribute('src')`、`load()`，避免空字符串触发浏览器 `onError`。

### 2.3 零依赖 Pointer Events 拖拽引擎（`QueueDrawer.tsx` 内部状态）

- 拖拽仅在未启用搜索过滤且 `playlist.length > 1` 时激活；
- 由行左侧手柄 `.qd-drag-handle` 监听 `onPointerDown` 启动拖拽会话（记录 `fromIndex`、`startY`，并锁定 `user-select: none`）；
- 在 `window` 注册 `pointermove` / `pointerup` / `pointercancel`：
  - 纵向位移超过 `4px` 进入正式拖拽态（避免误触点击）；
  - 根据指针 `clientY` 遍历列表行 DOM 引用（`rowRefs.current`）的 `getBoundingClientRect()` 中点，动态计算目标插入槽位 `dropSlot`（范围 `0..playlist.length`），驱动对应行上方/下方渲染 `2px` 象牙白发光插入指示线；
  - 指针靠近列表滚动容器顶部/底部 `40px` 边缘时，通过 `requestAnimationFrame` 平滑自动滚动列表；
  - `pointerup` 时将 `dropSlot` 换算为数组重排下标 `toIndex = dropSlot > fromIndex ? dropSlot - 1 : dropSlot`，调用 `onReorder(fromIndex, toIndex)` 并清理拖拽状态。

### 2.4 布局与层级设计

- `.stage` 内部堆叠层级严格有序：
  - `.stage-scroll`：默认流
  - `.lyrics-overlay`：`z-index: 32`
  - `.queue-drawer`：`position: absolute; top: 72px; right: 14px; bottom: 14px; z-index: 40;`（彻底解决原 `top: 0; z-index: 35` 被 `height: 68px; z-index: 45` 顶栏裁切遮挡的缺陷）
  - `.stage-topbar`：`z-index: 45`
  - `.account-popover`：`z-index: 90`
  - `.toast`：`z-index: 95`
- 组件始终挂载壳体（避免开合瞬断），通过 `.queue-drawer.open` 控制 `opacity`、`transform` 与 `visibility`，并同步 `aria-hidden={!open}`；关闭时自动清理搜索词与清空二次确认态。

## 3. 宪法合规核对表

| 宪法核查项 | 状态 | 说明 |
| --- | --- | --- |
| 一、Monorepo 模块边界与服务端四层单向依赖 | ✅ 合规 | 仅改动 `apps/desktop/src/`，不触碰 `crates/` 与 `apps/server/`，无跨层调用。 |
| 二、Rust 零崩溃、零警告与静态分析铁律 | ✅ 合规 | 未修改任何 Rust 源码，门禁阶段仍完整执行 Rust 格式、Clippy 与单测。 |
| 三、双引擎数据持久化与 SQLx 迁移同构 | ✅ 合规 | 无表结构与 SQL 变更，不涉及 `SELECT *` 或迁移脚本。 |
| 四、统一接口契约与安全基线 | ✅ 合规 | 不新增或变更后端 `/api/v1` 路由与安全策略。 |
| 五、桌面端轻量桥接与前端收敛规范 | ✅ 合规 | 保持扁平 `src/components/` 与 `src/styles/index.css` 组织；无裸 `fetch()`；零 `any`；严格延续 Monochrome Obsidian Studio `:root` Token；纯 Web 预览零报错降级；**零新增外部依赖**。 |
| 六、版本号三处同步规则 | ✅ 合规 | 本次为日常功能迭代，不改动客户端发版版本号，无需变更三处版本号文件。 |

## 4. 测试与门禁验证计划

1. **类型与前端构建门禁**：执行 `pnpm --filter @musicfree/desktop build`（`tsc && vite build`），确保开启 `strict`、`noUnusedLocals`、`noUnusedParameters` 后零错误零告警。
2. **仓库全量通用门禁**：执行 `pnpm check:all` 与 `pnpm test:rust`，确保整仓格式、Clippy 与测试全部通过。
3. **交互与视觉手工回归清单**（开发完成由开发者或预览确认）：
   - 空队列展开/收起动效、一键播放收藏/发现页、顶栏与窗控按钮零遮挡；
   - 播放中打开抽屉验证顶部聚焦卡封面局部溶底、2px 实时进度条、自动滚动定位当前行；
   - 拖拽重排（向上拖、向下拖、拖当前播放行）、下一首插队、单曲移除（当前行与非当前行）、两步确认清空、搜索过滤 + `Esc` 分层收起、沉浸歌词浮层叠开队列与 `Q` 快捷键切换。
