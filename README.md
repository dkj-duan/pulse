# Pulse · 精密系统遥测与诊断（v0.2.4）

<p align="center">
  <img src="backend/icons/128x128@2x.png" width="112" alt="Pulse Icon" />
</p>

基于 **Tauri 2 + Rust（sysinfo / NVML / Windows PDH / ETW / Win32）+ Vue 3 + 自研高 DPI Canvas2D 示波器** 打造的轻量级 Windows 系统遥测、性能诊断与桌面悬浮监控工具。

- **Gitee 主仓**：<https://gitee.com/duan_kangjia/pulse>
- **GitHub 镜像**：<https://github.com/dkj-duan/pulse>

---

## 核心特性（v0.2.4）

### 1. 系统遥测概览工作台
- **Bento 可自定义面板**：支持显隐任意监控卡与紧凑核心矩阵，配置由后端统一持久化。
- **自研高 DPI Canvas2D 示波器**：彻底告别沉重图表库（生产 JS 仅 ~143 kB gzip），支持 60s / 10m / 1h 实时波形、十字游标与低 GC 浅响应环形缓冲。
- **Windows 原生 PDH 采集**：
  - **分物理盘独立读写速率与活动时间**（`PhysicalDisk(*)`，精准关联各盘符，不可用时优雅回退进程 IO 聚合）。
  - **多显卡全品牌支持**：优先 NVML（含温度/功耗/风扇），回退 PDH 支持 AMD / Intel 核显与独显，支持多卡实时切换。
- **外部传感器零驱动桥接**：自动只读探测 HWiNFO64 共享内存（`HWiNFO_SENS_SM2`），补全 CPU 封装温度、功耗与风扇转速（含转速联动叶片动画）。
- **资源热点 Top 5**：固定槽位防抖展示，点击任意进程直达进程检查器。

### 2. 进程中心 & Process Inspector 操控台
- **分组树 / 平铺双视图**：应用与后台进程精准分层（任务管理器同源可见顶层窗口判定 + 专用工作集内存口径），EMA 稳定排序防抖与超百行自动虚拟滚动。
- **每进程实时网速**：管理员权限下基于 `RwLock + AtomicU64` 低争用 ETW 全量流量统计，普通权限回退 TCP EStats。
- **冻结刷新（Freeze / `Space`）** 与 **内存持续增长（泄露嫌疑）侦测**：一键锁定快照或筛选持续增长进程。
- **右侧 Process Inspector 抽屉**：
  - 40 点单进程实时 CPU/内存轨迹波形、命令行/工作目录/父进程与活跃网络连接。
  - **发布商与 Authenticode 数字签名验证**。
  - **6 档进程优先级调节**、**可视化 64 核 CPU 核心亲和性点阵开关**、**一键整理工作集（`EmptyWorkingSet`）**、挂起/恢复/结束进程树。

### 3. 全链路诊断模块与全局命令面板
- **全局命令面板（`Ctrl+K`）**：支持输入 `:3000` 实时反查端口占用并一键结束进程、搜进程/切页面/切情景模式/换显卡/导出诊断报告。
- **网络诊断**：实时适配器吞吐、多目标 ICMP 延迟实时波形、TCP/UDP 连接表（支持冻结、虚拟滚动、点击复制与跳转进程检查）。
- **系统服务 & 开机启动项**：支持系统服务启停与重启、PID 跳转排查；启动项采用任务管理器同款 `StartupApproved` 机制（无需管理员）。
- **历史趋势与异常尖峰归因**：SQLite WAL 模式保留 14 天分钟级历史，资源尖峰或告警触发时自动拍下当时 **Top 5 进程快照**，点击图表红点即可回溯归因；内置弹簧堆叠网络流量卡与 **一键导出自包含 HTML / Markdown 系统诊断报告**、CSV 导出。

### 4. 四形态原生毛玻璃悬浮窗 & 情景感知
- **四形态随心切换**：精密卡片（`card`）/ 双通道胶囊（`pill`）/ 自定义指标极简桌面条（`bar`，2–5 项自由选配）/ **迷你双环仪表盘（`ring`）**。
- **原生毛玻璃与视觉自定义**：Windows 11 原生 DirectComposition `HostBackdropBrush` 毛玻璃（Windows 10 自动回退），支持 **毛玻璃 / 轻柔半透 / 精密实底** 3 种材质、**5 套精调底色**（跟随 / 黑曜 / 冰白 / 午夜 / 翡翠）、**自定义强调色与取色器**、3 档圆角与指标自由排序，设置页内置浅色/深色/渐变实时可视化预览工作室。
- **极致轻量与交互**：独立 `widget.html` 轻量入口 + WebView2 原生 `LOW` 内存模式 + 仅订阅 `widget-tick`；支持 `Ctrl + 滚轮` 实时调透明度 HUD、多屏边缘深推吸附、鼠标穿透、锁定位置与原生右键全功能菜单。
- **自动情景感知（Auto-Profile）**：支持日常 / 游戏 HUD / 续航省电 / 高频排查 4 套情景，可自动识别全屏独占应用与电池供电变化（3 秒防抖）并弹出弹簧 Toast 提示。
- **动态托盘图标 & 静默休眠**：系统托盘实时绘制 CPU/内存双柱仪表图标与动态摘要；支持主窗口隐藏到托盘后按设定时间自动回收 WebView2 内存，唤醒时瞬时重建。

---

## 安装与自动更新

- 直接在 [Gitee Releases](https://gitee.com/duan_kangjia/pulse/releases) 或 [GitHub Releases](https://github.com/dkj-duan/pulse/releases) 下载 `Pulse_x.y.z_x64-setup.exe`（NSIS 中文安装向导，支持自定义安装路径）。
- 软件默认内置双更新源（优先 Gitee 国内直连，失败自动回退 GitHub）：
  - 主更新清单：`https://gitee.com/duan_kangjia/pulse/raw/master/deploy/latest.json`
  - 备用更新清单：`https://github.com/dkj-duan/pulse/releases/latest/download/latest.json`
- 打开 **设置 → 快捷键与关于 → 检查更新** 即可校验 minisign 签名并自动下载安装新版本。
- 应用配置与历史数据库默认存放于 `%APPDATA%/com.pulse.desktop/`，可在设置页一键迁移目录。

---

## 开发与签名发布（Gitee CLI + GitHub CLI）

### 本地开发与测试

```bash
npm install
npm run tauri dev          # 开发运行
npm run build              # 前端类型检查与生产构建
cd backend
cargo check --offline
cargo clippy --offline --all-targets -- -D warnings
cargo test --offline
```

### 签名打包 NSIS 安装包

更新签名采用 minisign：私钥存放在 `backend/keys/pulse.key`（已在 `.gitignore` 中排除，切勿提交），对应公钥配置在 `backend/tauri.conf.json` 的 `plugins.updater.pubkey`。

```powershell
# PowerShell：传入签名私钥并构建带 .sig 签名的安装包
$env:TAURI_SIGNING_PRIVATE_KEY = (Get-Content -Raw backend\keys\pulse.key)
npm run tauri build
# 产物位置：
#   backend\target\release\bundle\nsis\Pulse_<version>_x64-setup.exe
#   backend\target\release\bundle\nsis\Pulse_<version>_x64-setup.exe.sig
```

### 双端仓库同步与发布 Release

仓库同时维护 `origin`（Gitee）与 `github`（GitHub）两个远程：

```powershell
# 1. 推送代码与标签到双端
git push origin master --tags
git push github master --tags

# 2. 使用 GitHub CLI 创建 Release 并上传安装包、签名与 latest.json
Copy-Item deploy\latest.github.json $env:TEMP\latest.json
gh release create v0.2.0 `
  backend\target\release\bundle\nsis\Pulse_0.2.0_x64-setup.exe `
  backend\target\release\bundle\nsis\Pulse_0.2.0_x64-setup.exe.sig `
  $env:TEMP\latest.json `
  --repo dkj-duan/pulse --title "Pulse v0.2.0" --notes-file deploy\release-notes.md

# 3. 使用 Gitee CLI 创建 Release（并通过 Gitee V5 API 上传附件）
gitee release create --repo duan_kangjia/pulse --tag v0.2.0 --name "Pulse v0.2.0" --body "见发布说明"
```

---

## 架构与设计约束

改动 UI、动效、IPC 或采集口径前请先阅读 [AGENTS.md](./AGENTS.md)。
