# Pulse 2.0 · 系统遥测与诊断 — 项目约束（Agent / 开发者必读）

Tauri 2 + Rust（sysinfo / NVML / Windows PDH / ETW / Win32）+ Vue 3 + 自研 Canvas2D 示波器的桌面系统遥测与诊断应用。
本文件约束架构分层、视觉系统、交互与数据口径，**改动前先读，改动后遵守**。

## 架构速览

- 前端在 `frontend/`（Vue 3 + Vite + TypeScript strict），Rust 后端在 `backend/`（Tauri 2）
- `backend/src/config.rs` — **唯一配置真理源**：持久化 `<data_dir>/pulse-settings.json`，管理主题、语言、采样间隔、情景模式（`default` / `gaming` / `battery` / `debug`）、概览布局、悬浮窗配置与告警规则，变更通过 `settings-changed` 广播至所有窗口
- `backend/src/sampler.rs` + `backend/src/pdh_win.rs` — 分频按需采样引擎：
  - 基于 `Instant` 真实时间积分（修复低频/高频采样下的分钟聚合与流量累计口径）
  - 优先通过动态加载 `pdh.dll` 获取物理磁盘读写/活动时间及全品牌 GPU（AMD/Intel/NVIDIA）回退，NVML 补全温度/功耗/风扇
  - 根据 `UiDemand`（主窗口显隐 & 是否在进程页）按需降频进程扫描
  - 同时发射完整 `metrics` 与极简 `widget-tick` 事件，并对资源异常尖峰自动留影写入 SQLite `spike_snapshots`
- `backend/src/nettrace.rs` / `tcpspeed.rs` — 管理员下基于 `RwLock + AtomicU64` 的低争用 ETW 全量每进程网速（带过期 PID 清理），普通权限下回退 TCP EStats
- `backend/src/history.rs` — WAL 模式 SQLite 持久化（`minute_stats`、`spike_snapshots`、`alert_log`，保留 14 天）
- `backend/src/commands.rs` — 全部 IPC 命令（含 `get_process_detail`、`get_spike_snapshots`、`apply_profile`、`set_ui_demand`、`show_main_window` 等），字段统一 camelCase
- `frontend/src/store/` — 模块化前端仓库：
  - `settings.ts`（后端配置投影）
  - `telemetry.ts`（非响应式普通环形缓冲 + `shallowRef` + `tick` 浅信号，脱离深度 Proxy）
  - `navigation.ts`（页面路由、侧栏折叠、命令面板 `Ctrl+K`、跨页下钻到进程检查器）
- `frontend/src/components/charts/TelemetryChart.vue` — 自研高 DPI Canvas2D 示波器（取代 ECharts），支持多曲线、十字游标 Tooltip 与**尖峰归因红点点击**
- `frontend/src/components/WidgetView.vue` + `widget/WidgetFrame.vue` — 独立 webview 悬浮窗（`?view=widget`），订阅轻量 `widget-tick` 与 `settings-changed`，支持三形态（`card` / `pill` / `bar`）、多屏贴边吸附、鼠标穿透与原生右键菜单；不加载 `App.vue` 全局样式，令牌需自包含

## 设计系统（Precision Telemetry · 精密遥测）

在 `App.vue` 全局 `:root` / `:root[data-theme="dark"]` 统一定义，禁止硬编码无法适配双主题的颜色：

- 颜色令牌：`--bg`、`--bg-panel`、`--bg-elevated`、`--bg-inset`、`--bg-hover`、`--bg-active`、`--line`、`--line-strong`、`--text-1/2/3`、`--accent`、`--accent-soft`、`--green`、`--orange`、`--red`、`--teal`、`--purple`
- 占用等级色：统一走 `utils.ts` `pctColor()` / `pctHex()`（<50 绿 / <80 橙 / ≥80 红）
- 视觉气质：克制锐利的精密仪器风——实底面板、1px 发丝线分割、等宽数字（`.mono` / `tabular-nums`）、无多余重阴影与厚重玻璃特效
- 半透明混色统一使用 `color-mix(in srgb, var(--token) N%, transparent)`

## 布局与交互约定

- 每页吸顶工具条 `.toolbar` + 内容区 `.page-body` + 容器 `.rise` 轻节奏入场
- 外层 `.content` 隐藏滚动条，滚动条局部化；所有表格 `table-layout: fixed` + 吸顶表头 + 省略号，禁止横向滚动
- 分段控件统一用 `components/Seg.vue`；开关样式统一用 `.switch`
- 跨页联动：概览热点进程、网络连接表、系统服务 PID、命令面板 `:端口` 反查均通过 `drillToProcess()` 直达进程中心并打开右侧 `ProcessInspector` 抽屉
- 动画缓动统一引用 `--ease`、`--t-fast/med/slow`；进程列表换位使用 `<TransitionGroup name="row">` FLIP 动画；弹簧交互使用 `motion-v`（如 `TrafficCard.vue`），禁止引入新 UI/图表库

## 数据口径

- 进程/系统 CPU：整机归一化（后端除以逻辑核心数，上限 100%）
- 进程内存：Windows `NtQuerySystemInformation` 专用工作集（与任务管理器对齐），失败回退 sysinfo RSS
- 进程分组：应用 = 可见顶层无 owner 非 toolwindow 且未被 DWM 遮蔽的窗口进程；父行子树聚合，EMA 平滑值（0.6/0.4）防抖排序
- 提交内存：`GlobalMemoryStatusEx` 页面文件口径
- 物理磁盘速率：优先 Windows PDH `PhysicalDisk(_Total)`（标注 `pdh`），不可用时回退进程 IO 聚合（标注 `process`）
- GPU：优先 NVML（含温度/功耗/风扇），不可用时回退 Windows PDH（支持 AMD/Intel 核显独显）

## 交付与校验约束

- 新 IPC 命令必须：`backend/src/commands.rs` 实现 + `backend/src/lib.rs` `generate_handler!` 注册 + 必要时更新 `capabilities/default.json`；Windows 专属代码置于 `#[cfg(windows)]` 并提供非 Windows 回退
- 改完必须通过：`cargo check` + `cargo clippy --offline --all-targets -- -D warnings` + `cargo test --offline`（`backend/`）以及 `npm run build`（含 `vue-tsc --noEmit`）全绿后交付
