import { reactive } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import type { AlertConfig, Sample } from "./types";

export const MAX_POINTS = 3600;

/* ---------------- 悬浮窗配置 ---------------- */

export const WIDGET_ITEMS: { key: string; label: string }[] = [
  { key: "cpu", label: "CPU" },
  { key: "mem", label: "内存" },
  { key: "gpu", label: "GPU" },
  { key: "net", label: "网速" },
  { key: "temp", label: "GPU 温度" },
  { key: "disk", label: "磁盘" },
  { key: "ping", label: "延迟" },
  { key: "hz", label: "刷新率" },
  { key: "uptime", label: "运行时间" },
  { key: "procs", label: "进程数" },
  { key: "battery", label: "电池" },
];

const DEFAULT_WIDGET_ITEMS = ["cpu", "mem", "gpu", "net"];

export interface WidgetCfg {
  items: string[];
  /** 延迟测试目标（IPv4 或域名），默认 223.5.5.5 */
  pingHost?: string;
  /** CPU 行迷你趋势线 */
  showSpark?: boolean;
  /** 底色不透明度 0.3-1 */
  opacity?: number;
  /** 整体字号缩放 0.85-1.15 */
  fontScale?: number;
}

export function loadWidgetCfg(): WidgetCfg {
  try {
    const raw = localStorage.getItem("pulse-widget-cfg");
    if (raw) {
      const parsed = JSON.parse(raw) as WidgetCfg;
      if (Array.isArray(parsed.items) && parsed.items.length > 0) return parsed;
    }
  } catch {
    // 解析失败用默认
  }
  return { items: [...DEFAULT_WIDGET_ITEMS], pingHost: "223.5.5.5", showSpark: false, opacity: 0.82, fontScale: 1 };
}

export function saveWidgetCfg(cfg: WidgetCfg): void {
  localStorage.setItem("pulse-widget-cfg", JSON.stringify(cfg));
  // 广播给悬浮窗（独立 webview，同源 localStorage 可兜底，事件保证实时）
  emit("widget-cfg", cfg).catch(() => {});
}

export const DEFAULT_ALERT_CONFIG: AlertConfig = {
  enabled: true,
  cpuEnabled: true,
  cpuPct: 90,
  cpuSecs: 10,
  memEnabled: true,
  memPct: 90,
  diskEnabled: true,
  diskFreeGb: 10,
  gpuTempEnabled: true,
  gpuTemp: 85,
  netDailyEnabled: false,
  netDailyGb: 10,
  procCpuEnabled: false,
  procCpuPct: 80,
};

export function loadAlertConfig(): AlertConfig {
  try {
    const raw = localStorage.getItem("pulse-alert-config");
    if (raw) return { ...DEFAULT_ALERT_CONFIG, ...(JSON.parse(raw) as AlertConfig) };
  } catch {
    // 解析失败用默认值
  }
  return { ...DEFAULT_ALERT_CONFIG };
}

export function saveAlertConfig(cfg: AlertConfig): void {
  localStorage.setItem("pulse-alert-config", JSON.stringify(cfg));
  invoke("set_alert_config", { config: cfg }).catch(() => {
    // 后端暂不可用时忽略，下次启动会再推送
  });
}

interface AppState {
  latest: Sample | null;
  history: Sample[];
  live: boolean;
}

export const store = reactive<AppState>({
  latest: null,
  history: [],
  live: false,
});

let started = false;

export async function initStore(): Promise<void> {
  if (started) return;
  started = true;

  // 把本地保存的告警配置推给后端
  invoke("set_alert_config", { config: loadAlertConfig() }).catch(() => {
    // 忽略：后端未就绪时下次启动会再推
  });

  await listen<Sample>("metrics", (event) => {
    // 主窗口隐藏到托盘时跳过前端缓冲与图表重算，CPU 占用几乎归零；
    // 重新显示后下一个采样点（1 秒内）会自动跟上
    if (typeof document !== "undefined" && document.hidden) return;
    store.latest = event.payload;
    store.history.push(event.payload);
    if (store.history.length > MAX_POINTS) {
      store.history.splice(0, store.history.length - MAX_POINTS);
    }
    store.live = true;
  });

  // 启动时向后端补齐已有历史（最多 1 小时）
  try {
    const backfill = await invoke<Sample[]>("get_history", { seconds: 3600 });
    if (backfill.length > store.history.length) {
      store.history = backfill;
    }
  } catch {
    // 后端还没产出数据时忽略
  }
}
