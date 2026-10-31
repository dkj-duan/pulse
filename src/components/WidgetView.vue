<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { LogicalSize, PhysicalPosition } from "@tauri-apps/api/dpi";
import { WebviewWindow, getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { initStore, loadWidgetCfg, store, type WidgetCfg } from "../store";
import "../theme";
import { fmtBytes, fmtSpeed, fmtUptime, pctColor } from "../utils";

const win = getCurrentWebviewWindow();
let moveTimer: number | undefined;
let unlistenMoved: (() => void) | null = null;
let unlistenCfg: (() => void) | null = null;
let pingTimer: number | undefined;
let hzTimer: number | undefined;

const cfg = ref<WidgetCfg>(loadWidgetCfg());
const pingMs = ref<number | null>(null);
const hz = ref<number | null>(null);

async function pingOnce(): Promise<void> {
  if (!cfg.value.items.includes("ping")) return;
  try {
    const ms = await invoke<number | null>("ping_latency", {
      host: cfg.value.pingHost || "223.5.5.5",
    });
    pingMs.value = ms;
  } catch {
    pingMs.value = null;
  }
}

async function loadHz(): Promise<void> {
  if (!cfg.value.items.includes("hz")) return;
  try {
    hz.value = await invoke<number | null>("get_refresh_rate");
  } catch {
    hz.value = null;
  }
}

function applySize(): void {
  const h = Math.max(64, 34 + cfg.value.items.length * 25);
  win.setSize(new LogicalSize(252, h)).catch(() => {});
}

function loadCfg(): void {
  cfg.value = loadWidgetCfg();
  applySize();
  void pingOnce();
  void loadHz();
}

onMounted(async () => {
  await initStore();
  await loadCfg();
  unlistenCfg = await listen<WidgetCfg>("widget-cfg", (e) => {
    if (e.payload?.items?.length) {
      cfg.value = e.payload;
      applySize();
      void pingOnce();
      void loadHz();
    }
  });

  // 恢复上次位置
  const saved = localStorage.getItem("pulse-widget-pos");
  if (saved) {
    try {
      const pos = JSON.parse(saved) as { x: number; y: number };
      await win.setPosition(new PhysicalPosition(pos.x, pos.y));
    } catch {
      // 位置无效则用默认
    }
  }
  unlistenMoved = await win.onMoved(({ payload }) => {
    window.clearTimeout(moveTimer);
    moveTimer = window.setTimeout(() => {
      localStorage.setItem(
        "pulse-widget-pos",
        JSON.stringify({ x: payload.x, y: payload.y })
      );
    }, 300);
  });

  pingTimer = window.setInterval(pingOnce, 2000);
  hzTimer = window.setInterval(loadHz, 30_000);
});
onBeforeUnmount(() => {
  unlistenMoved?.();
  unlistenCfg?.();
  if (pingTimer) window.clearInterval(pingTimer);
  if (hzTimer) window.clearInterval(hzTimer);
});

async function openMain(): Promise<void> {
  try {
    const main = await WebviewWindow.getByLabel("main");
    if (!main) return;
    await main.show();
    await main.setFocus();
  } catch {
    // 主窗口未就绪时忽略
  }
}

async function hide(): Promise<void> {
  await invoke("set_widget_visible", { visible: false }).catch(() => {});
}

interface Row {
  key: string;
  label: string;
  value: string;
  color?: string;
  bar?: number;
}

const memPct = computed(() => {
  const s = store.latest;
  if (!s || s.memTotal === 0) return 0;
  return (s.memUsed / s.memTotal) * 100;
});

const nets = computed(() => store.latest?.nets ?? []);
const mainNet = computed(() => {
  const list = nets.value.filter((n) => n.totalRx + n.totalTx > 0);
  if (list.length === 0) return nets.value[0] ?? null;
  return list.reduce((a, b) => (a.rxBps + a.txBps >= b.rxBps + b.txBps ? a : b));
});

function latencyColor(ms: number): string {
  if (ms < 60) return "#34c759";
  if (ms < 120) return "#ff9f0a";
  return "#ff453a";
}

const rows = computed<Row[]>(() => {
  const s = store.latest;
  const out: Row[] = [];
  for (const key of cfg.value.items) {
    switch (key) {
      case "cpu": {
        const v = s?.cpuTotal ?? 0;
        out.push({ key, label: "CPU", value: `${v.toFixed(0)}%`, color: pctColor(v), bar: v });
        break;
      }
      case "mem":
        out.push({
          key,
          label: "内存",
          value: `${memPct.value.toFixed(0)}%`,
          color: pctColor(memPct.value),
          bar: memPct.value,
        });
        break;
      case "gpu":
        if (s?.gpu) {
          out.push({
            key,
            label: "GPU",
            value: `${s.gpu.util}%`,
            color: pctColor(s.gpu.util),
            bar: s.gpu.util,
          });
        } else {
          out.push({ key, label: "GPU", value: "—" });
        }
        break;
      case "net":
        out.push({
          key,
          label: "网速",
          value: `${fmtSpeed(mainNet.value?.rxBps ?? 0)} / ${fmtSpeed(mainNet.value?.txBps ?? 0)}`,
        });
        break;
      case "temp":
        if (s?.gpu && s.gpu.temp > 0) {
          out.push({ key, label: "GPU 温度", value: `${s.gpu.temp}°C`, color: pctColor(s.gpu.temp) });
        } else {
          out.push({ key, label: "GPU 温度", value: "—" });
        }
        break;
      case "disk":
        out.push({
          key,
          label: "磁盘读写",
          value: `${fmtSpeed(s?.diskReadBps ?? 0)} / ${fmtSpeed(s?.diskWriteBps ?? 0)}`,
        });
        break;
      case "ping":
        out.push({
          key,
          label: "延迟",
          value: pingMs.value != null ? `${pingMs.value.toFixed(0)} ms` : "超时",
          color: pingMs.value != null ? latencyColor(pingMs.value) : "#ff453a",
        });
        break;
      case "hz":
        out.push({
          key,
          label: "刷新率",
          value: hz.value != null ? `${hz.value.toFixed(0)} Hz` : "—",
        });
        break;
      case "uptime":
        out.push({ key, label: "运行", value: fmtUptime(s?.uptimeSecs ?? 0) });
        break;
      case "procs":
        out.push({ key, label: "进程", value: String(s?.procCount ?? 0) });
        break;
    }
  }
  return out;
});

const memText = computed(() => {
  const s = store.latest;
  if (!s) return "";
  return `内存 ${fmtBytes(s.memUsed)} / ${fmtBytes(s.memTotal)}`;
});
</script>

<template>
  <div class="widget" v-widget-drag @dblclick="openMain">
    <div class="w-head">
      <span class="w-brand" :title="memText">
        <i class="w-dot"></i>PULSE
      </span>
      <button class="w-close" title="隐藏悬浮窗（托盘菜单可再次打开）" @click.stop="hide">
        <svg viewBox="0 0 12 12">
          <path d="M2.5 2.5 L9.5 9.5 M9.5 2.5 L2.5 9.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
        </svg>
      </button>
    </div>

    <div class="w-rows">
      <div v-for="r in rows" :key="r.key" class="w-row" :title="`${r.label}: ${r.value}`">
        <span class="w-label">{{ r.label }}</span>
        <div v-if="r.bar != null" class="w-bar">
          <i :style="{ width: `${Math.min(100, r.bar)}%`, background: r.color ?? 'var(--accent)' }"></i>
        </div>
        <b class="w-val" :style="{ color: r.color }">{{ r.value }}</b>
      </div>
    </div>
  </div>
</template>

<style scoped>
.widget {
  width: 100vw;
  height: 100vh;
  box-sizing: border-box;
  background: var(--w-bg);
  border: 1px solid var(--border-card);
  border-radius: 14px;
  color: var(--text-1);
  padding: 8px 13px 10px;
  user-select: none;
  cursor: default;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI Variable Text", "Segoe UI",
    "Microsoft YaHei UI", sans-serif;
  font-size: 12px;
  box-shadow: 0 10px 36px rgba(0, 0, 0, 0.4);
  position: relative;
}
.widget:hover {
  border-color: color-mix(in srgb, var(--accent) 40%, var(--border-card));
}

.w-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 16px;
}
.w-brand {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 9.5px;
  font-weight: 800;
  letter-spacing: 1.8px;
  color: var(--text-2);
}
.w-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--accent);
  box-shadow: 0 0 7px var(--accent);
  animation: w-pulse 2s ease-in-out infinite;
}
@keyframes w-pulse {
  0%,
  100% {
    opacity: 1;
    transform: scale(1);
  }
  50% {
    opacity: 0.4;
    transform: scale(0.7);
  }
}
.w-close {
  border: none;
  background: transparent;
  color: var(--text-3);
  width: 18px;
  height: 18px;
  border-radius: 5px;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: default;
  padding: 0;
  opacity: 0;
  transition: opacity 0.15s, background 0.15s, color 0.15s;
}
.widget:hover .w-close {
  opacity: 1;
}
.w-close:hover {
  background: var(--bg-active);
  color: var(--text-1);
}
.w-close svg {
  width: 9px;
  height: 9px;
}

.w-rows {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 4px;
  justify-content: space-around;
  min-height: 0;
}
.w-row {
  display: flex;
  align-items: center;
  gap: 9px;
  height: 21px;
  min-width: 0;
}
.w-label {
  flex: 0 0 auto;
  color: var(--text-3);
  font-size: 10.5px;
  min-width: 52px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.w-bar {
  flex: 1 1 auto;
  height: 4px;
  border-radius: 2px;
  background: var(--bg-inset);
  overflow: hidden;
  min-width: 0;
}
.w-bar i {
  display: block;
  height: 100%;
  border-radius: 2px;
  transition: width 0.6s cubic-bezier(0.22, 1, 0.36, 1), background 0.4s;
}
.w-val {
  flex: 0 0 auto;
  margin-left: auto;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
  font-size: 12px;
  max-width: 150px;
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
