import { ref, shallowRef } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { HistoryPoint, Sample, StaticInfo } from "../types";

export const MAX_POINTS = 3600;

/**
 * 高性能浅响应遥测仓库：
 * - historyBuffer 为普通数组（不包裹 Vue 深度 Proxy），避免 3600 点每秒 GC 抖动；
 * - latest 使用 shallowRef；
 * - tick 每收到新样本递增 1，图表和视图监听 tick 即可按需采样重绘。
 */
const historyBuffer: HistoryPoint[] = [];

export const latest = shallowRef<Sample | null>(null);
export const staticInfo = shallowRef<StaticInfo | null>(null);
export const live = ref(false);
export const widgetVisible = ref(true);
export const tick = ref(0);
export const etwAvailable = ref(false);

export function getHistorySince(cutoff: number): HistoryPoint[] {
  let start = historyBuffer.length;
  while (start && historyBuffer[start - 1].ts >= cutoff) start--;
  return historyBuffer.slice(start);
}

export function getHistoryLength(): number {
  return historyBuffer.length;
}

let currentProcessView = false;

export function reportUiDemand(processView?: boolean): void {
  if (typeof processView === "boolean") {
    currentProcessView = processView;
  }
  const mainVisible = typeof document === "undefined" ? true : !document.hidden;
  void invoke("set_ui_demand", {
    mainVisible,
    processView: mainVisible && currentProcessView,
  }).catch(() => {});
}

let unlistenMetrics: UnlistenFn | null = null;
let started = false;

function slimSample(s: Sample): HistoryPoint {
  return {
    ts: s.ts, cpuTotal: s.cpuTotal, diskReadBps: s.diskReadBps, diskWriteBps: s.diskWriteBps,
    nets: s.nets.map(({ name, rxBps, txBps }) => ({ name, rxBps, txBps })),
    gpus: s.gpus.map(({ name, util }) => ({ name, util })),
  };
}

function onVisibility() { reportUiDemand(); }

export async function initTelemetry(): Promise<void> {
  if (started) return;
  started = true;

  if (typeof document !== "undefined") {
    document.addEventListener("visibilitychange", onVisibility);
  }
  reportUiDemand(false);

  unlistenMetrics = await listen<Sample>("metrics", (event) => {
    if (typeof document !== "undefined" && document.hidden) return;
    const s = event.payload;
    latest.value = s;
    historyBuffer.push(slimSample(s));
    if (historyBuffer.length > MAX_POINTS) {
      historyBuffer.splice(0, historyBuffer.length - MAX_POINTS);
    }
    live.value = true;
    tick.value++;
  });

  // 并行加载静态信息、ETW 状态和内存历史回填
  void invoke<StaticInfo>("get_system_static")
    .then((info) => {
      staticInfo.value = info;
    })
    .catch(() => {});

  void invoke<boolean>("nettrace_available")
    .then((v) => {
      etwAvailable.value = v;
    })
    .catch(() => {});

  try {
    const [backfill, current] = await Promise.all([
      invoke<HistoryPoint[]>("get_history", { seconds: 3600 }),
      invoke<Sample | null>("get_latest"),
    ]);
    if (!latest.value && current) latest.value = current;
    if (backfill.length > 0) {
      const end = backfill[backfill.length - 1].ts;
      const newer = historyBuffer.filter(s => s.ts > end);
      historyBuffer.splice(0, historyBuffer.length, ...backfill, ...newer);
      live.value = true;
      tick.value++;
    }
  } catch {
    // 后端尚未产出样本时忽略
  }
}

export function disposeTelemetry(): void {
  document.removeEventListener("visibilitychange", onVisibility);
  if (unlistenMetrics) {
    unlistenMetrics();
    unlistenMetrics = null;
  }
  started = false;
}
