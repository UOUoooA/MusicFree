# 施工任务清单：右侧播放队列悬浮抽屉视觉与交互重构

- [x] T001 新建右侧播放队列悬浮抽屉组件骨架与 Props 契约（含头部曲目数/总时长统计、播放模式切换条、两步防误触清空与关闭逻辑）—— `apps/desktop/src/components/QueueDrawer.tsx`
- [x] T002 实现「正在播放」聚焦卡片（局部封面溶底光晕、动态声波/播放暂停切换、音质微标、`ArtistLinks` 直达、快捷红心与加入歌单、底缘 2px 实时进度微条）及精致空状态一键起播引导 —— `apps/desktop/src/components/QueueDrawer.tsx`
- [x] T003 实现唱片感曲目列表行（专辑封面容错占位、已下载状态标识、静默时长与悬浮操作切换：下一首播放/红心/加入歌单/移出队列）、队列内实时搜索过滤（支持 `Esc` 优先退出搜索）与一键定位当前播放（含打开自动滚入视野与脉冲高亮） —— `apps/desktop/src/components/QueueDrawer.tsx`
- [x] T004 实现零依赖原生 Pointer Events 拖拽排序引擎（手柄触发、阈值防误触、象牙白插入指示线、边缘自动滚动及搜索过滤态自动禁用） —— `apps/desktop/src/components/QueueDrawer.tsx`
- [x] T005 在主应用中接入 `QueueDrawer`，补齐单曲移除、下一首插队、拖拽重排（精准维护 `currentIndex` 并刷新下一首预加载键）、安全清空（`removeAttribute('src')` 防误报 `onError`）及非输入态 `Q` 键开关队列 —— `apps/desktop/src/App.tsx`
- [x] T006 重构播放队列全套 Monochrome Obsidian Studio 样式（修复顶栏遮挡定位、悬浮圆角毛玻璃卡片、硬件加速滑入淡出与 `prefers-reduced-motion` 适配、局部溶底聚焦卡、悬浮操作切换、拖拽指示线、脉冲动画及窄屏响应） —— `apps/desktop/src/styles/index.css`
- [x] T007 运行本地质量门禁校验：`pnpm check:all` 与 `pnpm test:rust`，确认 TypeScript 严格检查、Vite 生产构建及 Rust 全量检查全部通过 —— 仓库根目录
