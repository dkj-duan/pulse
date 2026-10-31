# Pulse · 系统监控

桌面系统监控应用（Tauri 2 + Rust + Vue 3 + ECharts），仪器面板风格 UI，深浅主题。

前端在 `frontend/`，Rust 后端在 `backend/`。

## 功能（v0.2.0）

- **概览**：CPU（总量 + 每核）/ 内存 / GPU（NVML）/ 网络 / 磁盘 / 系统信息，实时曲线，60 秒～1 小时时间窗
- **进程**：应用 / 后台进程分组（窗口归属检测）、父子树、exe 图标、子树聚合、EMA 稳定排序 + FLIP 动画、结束进程
- **网络**：全量 TCP/UDP 连接（netstat 同源），进程归属与图标，端口/IP 筛选
- **启动项**：注册表 + 启动文件夹，启用/禁用（任务管理器同款 StartupApproved 机制）
- **历史**：分钟级采样落 SQLite（默认保留 14 天），24 小时 / 7 天报表，堆叠式网络流量卡（下载/上传按小时/天聚合 + 峰值速率）
- **悬浮窗**：桌面置顶半透明卡片，10 项指标自定义，ICMP 延迟 / 屏幕刷新率
- **告警**：CPU / 内存 / 磁盘 / GPU 温度阈值 Windows 通知
- **服务页**：系统服务列表与启动/停止（需管理员）
- **告警**:CPU / 内存 / 磁盘 / GPU 温度 / 当日流量 / 单进程 CPU 阈值 + 告警历史记录
- **悬浮窗**:胶囊收起、贴边深推吸附自动隐藏、点击穿透、透明度/字号/CPU 趋势线
- **中英双语**、历史数据导出 CSV、全局快捷键（Ctrl+Alt+P / W）、低功耗采样模式、电池电源状态、每进程实时网速（ETW,需管理员）、应用内检查更新
- 托盘常驻、开机自启、数据存储位置可迁移

## 更新签名

应用内更新使用 minisign 签名：私钥在 `backend/keys/pulse.key`（不入库），构建时需设置
`TAURI_SIGNING_PRIVATE_KEY` 指向该文件；`latest.json` 模板见 `deploy/`。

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
