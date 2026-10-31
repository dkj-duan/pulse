# Pulse · 系统监控

桌面系统监控应用（Tauri 2 + Rust + Vue 3 + ECharts），macOS 风格 UI，深浅主题。

前端在 `frontend/`，Rust 后端在 `backend/`。

## 功能

- **概览**：CPU（总量 + 每核）/ 内存 / GPU（NVML）/ 网络 / 磁盘 / 系统信息，实时曲线，60 秒～1 小时时间窗
- **进程**：应用 / 后台进程分组（窗口归属检测）、父子树、exe 图标、子树聚合、EMA 稳定排序 + FLIP 动画、结束进程
- **网络**：全量 TCP/UDP 连接（netstat 同源），进程归属与图标，端口/IP 筛选
- **启动项**：注册表 + 启动文件夹，启用/禁用（任务管理器同款 StartupApproved 机制）
- **历史**：分钟级采样落 SQLite（默认保留 14 天），24 小时 / 7 天报表，堆叠式网络流量卡（下载/上传按小时/天聚合 + 峰值速率）
- **悬浮窗**：桌面置顶半透明卡片，10 项指标自定义，ICMP 延迟 / 屏幕刷新率
- **告警**：CPU / 内存 / 磁盘 / GPU 温度阈值 Windows 通知
- 托盘常驻、开机自启、数据存储位置可迁移

## 开发 / 打包

```bash
npm install
npm run tauri dev      # 开发运行
npm run tauri build    # 产出 NSIS 安装包（中文向导，支持自定义安装位置）
# 产物：backend/target/release/bundle/nsis/Pulse_0.1.0_x64-setup.exe
```

数据默认存放在 `%APPDATA%/com.pulse.desktop/`，可在设置页更改并自动迁移。

## 设计约束

改 UI / 动画 / 数据口径前先读 [AGENTS.md](./AGENTS.md)。
