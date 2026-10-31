# Pulse · 系统监控 — 项目约束（Agent / 开发者必读）

Tauri 2 + Rust（sysinfo / NVML / Win32）+ Vue 3 + ECharts 的桌面系统监控应用。
本文件约束 UI 设计、动画与数据口径，**改动前先读，改动后遵守**。

## 架构速览

- 前端在 `frontend/`（Vue 3 + Vite），Rust 后端在 `backend/`（Tauri 2，原 `src-tauri/`）
- `backend/src/sampler.rs` — 唯一数据源：1 秒采样线程 → `metrics` 事件广播 + 3600 点环形缓冲 + 分钟级 SQLite（`backend/src/history.rs`）
- `backend/src/commands.rs` — 全部 IPC 命令；结构体字段 camelCase（serde rename）
- `backend/src/{netstat,startup,winlist,icons,alerts,history}.rs` — 网络连接 / 启动项 / 窗口归属 / exe 图标 / 告警 / 历史库
- `frontend/src/store.ts` — 前端唯一状态源（latest + history + 告警/悬浮窗配置），主窗口隐藏（`document.hidden`）时跳过缓冲
- `frontend/src/theme.ts` — 深浅主题唯一来源：CSS 变量（App.vue）+ ECharts 色板（`palette`）
- `frontend/src/components/WidgetView.vue` — 独立 webview 悬浮窗（`?view=widget`），与主窗口经 `widget-cfg` 事件同步配置；不加载 App.vue 全局样式，令牌需自带或写字面值

## 设计令牌（唯一配色来源，禁止硬编码颜色）

在 `App.vue` 全局 `:root` / `:root[data-theme="dark"]` 定义：

- 颜色：`--text-1/2/3`、`--accent`、`--green/orange/red`、`--bg-card`（半透明玻璃）、`--bg-inset/hover/active`、`--separator`、`--border-card`
- 语义色只允许 4 个：成功 `--green`、警告 `--orange`、危险 `--red`、主色 `--accent`
- 占用等级色：统一走 `utils.ts pctColor()`（<50 绿 / <80 橙 / ≥80 红），禁止另写阈值
- 半透明叠加用 `color-mix(in srgb, var(--accent) N%, transparent)`，禁止手写 rgba 叠加在令牌上

## 布局约定

- 每页根节点：`<div class="page rise">`（`.rise` 提供子元素入场编排）
- 页面标题：`.page-head` **吸顶工具条**（sticky + 玻璃底 + 全宽负边距）。负边距 `-18px -22px` 必须与 `.content` 的 padding 保持一致，改一处同步另一处
- 卡片：`.card`（玻璃：半透明 + backdrop-blur + 悬停浮起）；长列表用 `.table-card` / `.group-card`（同玻璃令牌，不悬停浮起）
- 滚动条**局部化**：外层 `.content` 滚动条隐藏（`scrollbar-width: none`）；滚动条只出现在卡片内部；所有表格 `overflow-x` 禁止横向滚动，长内容一律省略号
- 表格：`table-layout: fixed` + `thead th` 固定列宽 + 吸顶表头（sticky，z-index 1）+ 单元格省略号
- 数字一律 `font-variant-numeric: tabular-nums`

## 动画系统（统一时长与缓动）

标准缓动 `cubic-bezier(0.22, 1, 0.36, 1)`（弹性收尾）；时长档位：微交互 0.12–0.2s / 常规 0.25–0.45s / 位移编排 0.55s。令牌化：`--ease`、`--spring`、`--t-fast/med/slow`（App.vue `:root`），新样式一律引用令牌，不再手写曲线。

- 页面切换：`<Transition name="page" mode="out-in">` + `.page-*`（App.vue）
- 列表换位：`<TransitionGroup tag="tbody" name="row">` + `.row-move`（FLIP），行进出有淡入淡出
- 入场编排：容器加 `.rise`，子元素 50ms 阶梯上浮 + 模糊收焦
- 悬停：卡片浮起 -2px；按钮按下 scale(0.96)；展开箭头 rotate 0.2s
- 进度条/热度色块：width/background 过渡 0.45s `--ease`，禁止跳变
- 分段控件一律用 `components/Seg.vue`（滑块 thumb 走 transform）；开关样式在 App.vue 全局 `.switch`
- 弹簧物理（ring/tooltip 滑移等）用 motion-v（`useMotionValue` + `animate`，见 TrafficCard.vue）；禁止再引其他动画库
- 禁止：animate `width/height/top/left` 做位移动画（用 transform）；在每秒更新的图表上开 ECharts `animation`（会闪烁）——低频刷新的历史图可开（`makeLineOption` 的 `animate: true`）

## 数据口径（显示值必须与任务管理器可比）

- 进程/系统 CPU：整机归一化（后端已除以核心数，最多 100%）
- 进程分组：父行显示**子树聚合**（含全部后代），排序用 **EMA 平滑值**（0.6/0.4）防止行序抖动；行位变化必须走 FLIP 动画
- 「应用」= 拥有可见顶层窗口（winlist.rs EnumWindows）且祖先无窗口进程
- 提交内存 = GlobalMemoryStatusEx（Windows 页面文件口径），非 sysinfo swap
- 磁盘速率 = 进程 IO 聚合口径（sysinfo 0.32 无物理磁盘接口），UI 注明
- 单进程网络速率不可靠（需 ETW），不展示；延迟 = ICMP（netstat.rs，目标可配置）
- 隐藏到托盘时：前端缓冲/轮询全部暂停（`document.hidden` 守卫），悬浮窗除外

## 悬浮小组件

- 配置：`store.ts loadWidgetCfg/saveWidgetCfg`（localStorage `pulse-widget-cfg` + `widget-cfg` 事件广播）
- 指标行 = 标签 + 迷你进度条（可选）+ 右对齐值，**单行永不确定换行截断**；新增指标在 `WIDGET_ITEMS` 注册并在 WidgetView `cells` 实现取数
- 尺寸由行数自动计算（`applySize`），位置持久化 `pulse-widget-pos`

## 其他约束

- 新 IPC 命令必须：backend/src/commands.rs 实现 + lib.rs `generate_handler` 注册 + 必要时 capabilities 加权限；Windows 专属代码放 `#[cfg(windows)]` 并提供非 Windows 回退
- 禁止引入新 UI 框架/CSS 库；动画库只有 motion-v（已引入）；图标优先内联 SVG（stroke 1.7–1.8）
- 中文文案，语气克制；错误信息可直接展示给用户
- 改完必须：`cargo check`（backend/）+ `npm run build`（含 vue-tsc）全绿后再交付
