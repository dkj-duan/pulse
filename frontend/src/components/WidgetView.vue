<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { LogicalSize, PhysicalPosition } from "@tauri-apps/api/dpi";
import { currentMonitor, cursorPosition } from "@tauri-apps/api/window";
import { WebviewWindow, getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { initStore, loadWidgetCfg, store, type WidgetCfg } from "../store";
import type { Sample } from "../types";
import { isDark } from "../theme";
import { fmtBytes, fmtSpeed, fmtUptime, pctColor } from "../utils";
import { t } from "../i18n";

const win = getCurrentWebviewWindow();
let moveTimer: number | undefined;
let unlistenMoved: (() => void) | null = null;
let unlistenCfg: (() => void) | null = null;
let pingTimer: number | undefined;
let hzTimer: number | undefined;

const cfg = ref<WidgetCfg>(loadWidgetCfg());
const pingMs = ref<number | null>(null);
const hz = ref<number | null>(null);

/* 底色透明度(深浅两套基色)+ 整体字号缩放 */
const widgetBg = computed(() => {
  const o = Math.min(1, Math.max(0.3, cfg.value.opacity ?? 0.82));
  return isDark.value
    ? `rgba(21, 24, 29, ${o.toFixed(2)})`
    : `rgba(255, 255, 255, ${Math.min(1, o + 0.08).toFixed(2)})`;
});
const widgetZoom = computed(() => Math.min(1.2, Math.max(0.8, cfg.value.fontScale ?? 1)));

/* 迷你趋势线:最近 60 个采样点(CPU 蓝 / GPU 绿) */
function sparkLine(sel: (s: Sample) => number): string {
  const pts = store.history.slice(-60);
  if (pts.length < 2) return "";
  const stepX = 120 / (pts.length - 1);
  return pts
    .map((s, i) => `${(i * stepX).toFixed(1)},${(22 - (sel(s) / 100) * 20 - 1).toFixed(1)}`)
    .join(" ");
}

const sparkPoints = computed(() => sparkLine((s) => s.cpuTotal));
const gpuSparkPoints = computed(() => sparkLine((s) => s.gpu?.util ?? 0));

/* ══ 一键收起：胶囊模式 ══ */
const collapsed = ref(localStorage.getItem("pulse-widget-collapsed") === "1");
/* 胶囊双通道:CPU / GPU 各占一格,曲线 + 当前值 */
function capLine(sel: (s: Sample) => number): string {
  const pts = store.history.slice(-40);
  if (pts.length < 2) return "";
  const stepX = 100 / (pts.length - 1);
  return pts
    .map((s, i) => `${(i * stepX).toFixed(1)},${(16 - (sel(s) / 100) * 14 - 1).toFixed(1)}`)
    .join(" ");
}
const capCpuPoints = computed(() => capLine((s) => s.cpuTotal));
const capGpuPoints = computed(() => capLine((s) => s.gpu?.util ?? 0));
const capCpuVal = computed(() => `${(store.latest?.cpuTotal ?? 0).toFixed(0)}%`);
const capGpuVal = computed(() => {
  const u = store.latest?.gpu?.util;
  return u != null ? `${u}%` : "—";
});
const hasGpu = computed(() => !!store.latest?.gpu);

function toggleCollapse(): void {
  collapsed.value = !collapsed.value;
  localStorage.setItem("pulse-widget-collapsed", collapsed.value ? "1" : "0");
  applySize();
  if (dock.value !== "none") {
    docked.value = true;
    void (async () => {
      const x = await edgeX(dock.value, true);
      if (x != null) await slideTo(x, pos.y, 160);
      savePos();
    })();
  }
}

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
  // 字号缩放下内容按 zoom 放大,窗口要同步放大,否则右侧被裁
  const f = Math.min(1.2, Math.max(0.8, cfg.value.fontScale ?? 1));
  if (collapsed.value) {
    win.setSize(new LogicalSize(Math.round(208 * f), Math.round(84 * f))).catch(() => {});
    return;
  }
  const h = Math.round(Math.max(64, 42 + cfg.value.items.length * 22) * f);
  win.setSize(new LogicalSize(Math.round(252 * f), h)).catch(() => {});
}

function loadCfgAndRestore(): void {
  cfg.value = loadWidgetCfg();
  applySize();
  void pingOnce();
  void loadHz();
}

/* ══ 贴边吸附自动隐藏 ════════════════════════════════════
   触发条件是「深推」：把悬浮窗推进屏幕外 ≥40% 宽度——
   路过边缘、贴边停顿都不会误触。吸附后只留 10px 把手，
   悬停滑出；光标离开 900ms 后才藏回，操作途中不打扰。 */
type DockSide = "none" | "left" | "right";
const dock = ref<DockSide>("none");
const docked = ref(false);
const TAB = 10; // 吸附隐藏后留在屏内的把手宽度
const OVERLAP_RATIO = 0.4; // 深推判定：出屏部分占窗宽的比例
const LEAVE_DELAY = 900; // 光标离开后多久藏回
let pos = { x: 0, y: 0 };
let animSeq = 0;
let animating = false;
let settleTimer: number | undefined;
let leaveTimer: number | undefined;

function savePos(): void {
  localStorage.setItem(
    "pulse-widget-pos",
    JSON.stringify({ x: pos.x, y: pos.y, dock: dock.value })
  );
}

/** 窗口滑动动画：rAF 三次缓出，逐帧 setPosition */
function slideTo(tx: number, ty: number, ms: number): Promise<void> {
  const seq = ++animSeq;
  const fx = pos.x;
  const fy = pos.y;
  const t0 = performance.now();
  animating = true;
  return new Promise((resolve) => {
    const step = (t: number): void => {
      if (seq !== animSeq) {
        animating = false;
        return resolve();
      }
      const k = Math.min(1, (t - t0) / ms);
      const e = 1 - Math.pow(1 - k, 3);
      pos = { x: Math.round(fx + (tx - fx) * e), y: Math.round(fy + (ty - fy) * e) };
      void win.setPosition(new PhysicalPosition(pos.x, pos.y)).catch(() => {});
      if (k < 1) requestAnimationFrame(step);
      else {
        animating = false;
        resolve();
      }
    };
    requestAnimationFrame(step);
  });
}

async function screenBounds(): Promise<{
  sx: number; sy: number; sw: number; sh: number; w: number; h: number;
} | null> {
  const mon = await currentMonitor();
  if (!mon) return null;
  const size = await win.innerSize();
  return {
    sx: mon.position.x,
    sy: mon.position.y,
    sw: mon.size.width,
    sh: mon.size.height,
    w: size.width,
    h: size.height,
  };
}

/** side 侧「贴齐位 / 藏起位」的窗口 x（物理像素） */
async function edgeX(side: DockSide, hidden: boolean): Promise<number | null> {
  const b = await screenBounds();
  if (!b || side === "none") return null;
  if (side === "right") return hidden ? b.sx + b.sw - TAB : b.sx + b.sw - b.w;
  return hidden ? b.sx - b.w + TAB : b.sx;
}

/** 拖动停稳后判定：只有深推出屏才吸附藏起，否则留在原地不动 */
async function evaluateDock(): Promise<void> {
  const b = await screenBounds();
  if (!b) return;
  let side: DockSide = "none";
  if (pos.x + b.w - (b.sx + b.sw) >= b.w * OVERLAP_RATIO) side = "right";
  else if (b.sx - pos.x >= b.w * OVERLAP_RATIO) side = "left";
  dock.value = side;
  if (side !== "none") {
    pos = { ...pos, y: Math.max(b.sy + 8, Math.min(pos.y, b.sy + b.sh - b.h - 8)) };
    docked.value = true;
    const x = await edgeX(side, true);
    if (x != null) await slideTo(x, pos.y, 180);
  }
  savePos();
}

function onEnter(): void {
  window.clearTimeout(leaveTimer);
  if (dock.value === "none" || !docked.value) return;
  docked.value = false;
  void (async () => {
    const x = await edgeX(dock.value, false);
    if (x == null) return;
    await slideTo(x, pos.y, 200);
    savePos();
    // 滑出后光标若已被甩在窗外，按离开处理；否则保持展开任由操作
    const cur = await cursorPosition().catch(() => null);
    const b = await screenBounds();
    if (cur && b && (cur.x < pos.x || cur.x > pos.x + b.w || cur.y < pos.y || cur.y > pos.y + b.h)) {
      onLeave();
    }
  })();
}

function onLeave(): void {
  if (dock.value === "none" || docked.value) return;
  window.clearTimeout(leaveTimer);
  leaveTimer = window.setTimeout(() => {
    docked.value = true;
    void (async () => {
      const x = await edgeX(dock.value, true);
      if (x != null) await slideTo(x, pos.y, 180);
      savePos();
    })();
  }, LEAVE_DELAY);
}

onMounted(async () => {
  await initStore();
  loadCfgAndRestore();
  unlistenCfg = await listen<WidgetCfg>("widget-cfg", (e) => {
    if (e.payload?.items?.length) {
      cfg.value = e.payload;
      applySize();
      void pingOnce();
      void loadHz();
    }
  });

  // 恢复上次位置（含吸附侧：吸附则直接以藏起状态出现）
  const saved = localStorage.getItem("pulse-widget-pos");
  if (saved) {
    try {
      const p = JSON.parse(saved) as { x: number; y: number; dock?: DockSide };
      pos = { x: p.x, y: p.y };
      dock.value = p.dock ?? "none";
      const b = await screenBounds();
      if (dock.value !== "none") {
        docked.value = true;
        const x = await edgeX(dock.value, true);
        const y = b ? Math.max(b.sy + 8, Math.min(p.y, b.sy + b.sh - b.h - 8)) : p.y;
        pos = { x: x ?? p.x, y };
      }
      await win.setPosition(new PhysicalPosition(pos.x, pos.y));
    } catch {
      // 位置无效则用默认
    }
  }
  unlistenMoved = await win.onMoved(({ payload }) => {
    pos = { x: payload.x, y: payload.y };
    if (animating) return; // 动画中的程序性移动不参与吸附判定
    window.clearTimeout(settleTimer);
    settleTimer = window.setTimeout(() => {
      void evaluateDock();
    }, 240);
    window.clearTimeout(moveTimer);
    moveTimer = window.setTimeout(() => {
      savePos();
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
  if (ms < 60) return "#42c878";
  if (ms < 120) return "#e0a23c";
  return "#e5544b";
}

const rows = computed<Row[]>(() => {
  const s = store.latest;
  const out: Row[] = [];
  for (const key of cfg.value.items) {
    switch (key) {
      case "cpu": {
        const v = s?.cpuTotal ?? 0;
        out.push({ key, label: t("w.item.cpu"), value: `${v.toFixed(0)}%`, color: pctColor(v), bar: v });
        break;
      }
      case "mem":
        out.push({
          key,
          label: t("w.item.mem"),
          value: `${memPct.value.toFixed(0)}%`,
          color: pctColor(memPct.value),
          bar: memPct.value,
        });
        break;
      case "gpu":
        if (s?.gpu) {
          out.push({
            key,
            label: t("w.item.gpu"),
            value: `${s.gpu.util}%`,
            color: pctColor(s.gpu.util),
            bar: s.gpu.util,
          });
        } else {
          out.push({ key, label: t("w.item.gpu"), value: "—" });
        }
        break;
      case "net":
        out.push({
          key,
          label: t("w.item.net"),
          value: `${fmtSpeed(mainNet.value?.rxBps ?? 0)} / ${fmtSpeed(mainNet.value?.txBps ?? 0)}`,
        });
        break;
      case "temp":
        if (s?.gpu && s.gpu.temp > 0) {
          out.push({ key, label: t("w.item.temp"), value: `${s.gpu.temp}°C`, color: pctColor(s.gpu.temp) });
        } else {
          out.push({ key, label: t("w.item.temp"), value: "—" });
        }
        break;
      case "disk":
        out.push({
          key,
          label: t("w.item.disk"),
          value: `${fmtSpeed(s?.diskReadBps ?? 0)} / ${fmtSpeed(s?.diskWriteBps ?? 0)}`,
        });
        break;
      case "ping":
        out.push({
          key,
          label: t("w.item.ping"),
          value: pingMs.value != null ? `${pingMs.value.toFixed(0)} ms` : t("w.timeout"),
          color: pingMs.value != null ? latencyColor(pingMs.value) : "#e5544b",
        });
        break;
      case "hz":
        out.push({
          key,
          label: t("w.item.hz"),
          value: hz.value != null ? `${hz.value.toFixed(0)} Hz` : "—",
        });
        break;
      case "uptime":
        out.push({ key, label: t("w.item.uptime"), value: fmtUptime(s?.uptimeSecs ?? 0) });
        break;
      case "procs":
        out.push({ key, label: t("w.item.procs"), value: String(s?.procCount ?? 0) });
        break;
      case "battery": {
        const bat = s?.battery;
        if (bat) {
          out.push({
            key,
            label: t("w.item.battery"),
            value: `${bat.percent}% · ${bat.acOnline ? t("w.charging") : t("w.onBattery")}`,
            color: bat.acOnline ? undefined : pctColor(bat.percent),
          });
        } else {
          out.push({ key, label: t("w.item.battery"), value: "—" });
        }
        break;
      }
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
  <div
    class="widget"
    :style="{ background: widgetBg, zoom: widgetZoom, '--wt-zoom': String(widgetZoom) }"
    v-widget-drag
    :data-dock="dock !== 'none' ? dock : undefined"
    :data-hidden="docked || undefined"
    :data-collapsed="collapsed || undefined"
    @dblclick="openMain"
    @mouseenter="onEnter"
    @mouseleave="onLeave"
  >
    <div class="w-head">
      <span class="w-brand" :title="memText">
        <i class="w-dot"></i>PULSE
      </span>
      <span class="w-actions">
        <button class="w-btn" :title="collapsed ? t('w.expand') : t('w.collapse')" @click.stop="toggleCollapse">
          <svg viewBox="0 0 12 12" :class="{ flip: collapsed }">
            <path d="M3 4.5 L6 7.5 L9 4.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        </button>
        <button class="w-btn" :title="t('w.hide')" @click.stop="hide">
          <svg viewBox="0 0 12 12">
            <path d="M2.5 2.5 L9.5 9.5 M9.5 2.5 L2.5 9.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
          </svg>
        </button>
      </span>
    </div>

    <div v-if="collapsed" class="w-caps">
      <div class="w-cap">
        <span class="w-cap-head"><i>CPU</i><b>{{ capCpuVal }}</b></span>
        <svg viewBox="0 0 100 18" preserveAspectRatio="none">
          <polyline :points="capCpuPoints" fill="none" stroke="var(--wt-accent)" stroke-width="1.3" stroke-linejoin="round" />
        </svg>
      </div>
      <div v-if="hasGpu" class="w-cap">
        <span class="w-cap-head"><i>GPU</i><b>{{ capGpuVal }}</b></span>
        <svg viewBox="0 0 100 18" preserveAspectRatio="none">
          <polyline :points="capGpuPoints" fill="none" stroke="var(--wt-accent-2)" stroke-width="1.3" stroke-linejoin="round" />
        </svg>
      </div>
    </div>

    <div v-if="!collapsed" class="w-rows">
      <div v-for="r in rows" :key="r.key" class="w-row" :title="`${r.label}: ${r.value}`">
        <span class="w-label">{{ r.label }}</span>
        <div v-if="r.key === 'cpu' && cfg.showSpark" class="w-spark">
          <svg viewBox="0 0 120 24" preserveAspectRatio="none">
            <polyline :points="sparkPoints" fill="none" stroke="var(--wt-accent)" stroke-width="1.4" stroke-linejoin="round" />
          </svg>
        </div>
        <div v-else-if="r.key === 'gpu' && cfg.showSpark && gpuSparkPoints" class="w-spark">
          <svg viewBox="0 0 120 24" preserveAspectRatio="none">
            <polyline :points="gpuSparkPoints" fill="none" stroke="var(--wt-accent-2)" stroke-width="1.4" stroke-linejoin="round" />
          </svg>
        </div>
        <div v-else-if="r.bar != null" class="w-bar">
          <i :style="{ width: `${Math.min(100, r.bar)}%`, background: r.color ?? 'var(--wt-accent)' }"></i>
        </div>
        <b class="w-val" :style="{ color: r.color }">{{ r.value }}</b>
      </div>
    </div>
  </div>
</template>

<style scoped>
/* 悬浮窗是独立 webview，不加载 App.vue 的令牌；
   令牌自包含，深浅两套都走 :root[data-theme] */
.widget {
  --wt-text-1: #e3e6ea;
  --wt-text-2: #9aa3ad;
  --wt-text-3: #626c76;
  --wt-line: rgba(255, 255, 255, 0.1);
  --wt-track: rgba(255, 255, 255, 0.09);
  --wt-accent: #4da3ff;
  --wt-accent-2: #3ecf8e;
  /* zoom 会把整个盒子放大,根盒子反向除回去:窗口多大,盒子就恰好多大 */
  width: calc(100vw / var(--wt-zoom, 1));
  height: calc(100vh / var(--wt-zoom, 1));
  box-sizing: border-box;
  /* 覆盖在桌面上的小仪器：半透明玻璃底，压得住任何壁纸 */
  background: rgba(21, 24, 29, 0.82);
  -webkit-backdrop-filter: blur(22px) saturate(1.5);
  backdrop-filter: blur(22px) saturate(1.5);
  border: 1px solid var(--wt-line);
  border-radius: 10px;
  color: var(--wt-text-1);
  padding: 7px 12px 9px;
  user-select: none;
  cursor: default;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-family: "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", sans-serif;
  font-size: 12px;
  box-shadow: 0 10px 34px rgba(0, 0, 0, 0.42);
  position: relative;
}
:root[data-theme="light"] .widget {
  --wt-text-1: #1b1e22;
  --wt-text-2: #5b636c;
  --wt-text-3: #9aa2aa;
  --wt-line: rgba(0, 0, 0, 0.09);
  --wt-track: rgba(0, 0, 0, 0.07);
  --wt-accent: #1c6fd6;
  --wt-accent-2: #0e9f6e;
  background: rgba(255, 255, 255, 0.86);
  box-shadow: 0 10px 32px rgba(30, 32, 36, 0.18);
}
.widget:hover {
  border-color: var(--wt-text-3);
}

/* 吸附藏起后：屏内只留一条把手（左缘或右缘的竖向亮点） */
.widget[data-dock="right"][data-hidden] {
  border-top-left-radius: 10px;
  border-bottom-left-radius: 10px;
}
.widget[data-dock="left"][data-hidden] {
  border-top-right-radius: 10px;
  border-bottom-right-radius: 10px;
}
.widget[data-hidden]::before {
  content: "";
  position: absolute;
  top: 14px;
  bottom: 14px;
  width: 3px;
  border-radius: 2px;
  background: var(--wt-accent);
}
.widget[data-dock="right"][data-hidden]::before {
  left: 3px;
}
.widget[data-dock="left"][data-hidden]::before {
  right: 3px;
}
.widget[data-hidden] .w-head,
.widget[data-hidden] .w-rows,
.widget[data-hidden] .w-caps {
  opacity: 0;
}

/* 收起为胶囊:头部 + CPU/GPU 双通道迷你曲线 */
.widget[data-collapsed] {
  gap: 4px;
}
.w-caps {
  display: flex;
  gap: 6px;
  min-height: 0;
}
.w-cap {
  flex: 1 1 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
  border: 1px solid var(--wt-line);
  border-radius: 6px;
  background: var(--wt-track);
  padding: 3px 6px 4px;
}
.w-cap-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 4px;
}
.w-cap-head i {
  font-style: normal;
  font-size: 8.5px;
  font-weight: 700;
  letter-spacing: 1.2px;
  color: var(--wt-text-3);
}
.w-cap-head b {
  font-family: "Cascadia Mono", Consolas, ui-monospace, monospace;
  font-variant-numeric: tabular-nums;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--wt-text-1);
}
.w-cap svg {
  display: block;
  width: 100%;
  height: 16px;
}

.w-head {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 20px;
}
.w-brand {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 9px;
  font-weight: 700;
  letter-spacing: 2px;
  color: var(--wt-text-2);
}
.w-dot {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--wt-accent);
  animation: w-blink 2.4s ease-in-out infinite;
}
@keyframes w-blink {
  0%,
  100% {
    opacity: 1;
  }
  50% {
    opacity: 0.35;
  }
}
.w-mini {
  margin-left: 2px;
  font-size: 12px;
  font-weight: 600;
  color: var(--wt-text-1);
  font-variant-numeric: tabular-nums;
}
.w-actions {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 2px;
  opacity: 0;
  transition: opacity 0.13s;
}
.widget:hover .w-actions {
  opacity: 1;
}
.w-btn {
  border: none;
  background: transparent;
  color: var(--wt-text-3);
  width: 17px;
  height: 17px;
  border-radius: 4px;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: default;
  padding: 0;
  transition: background 0.13s, color 0.13s;
}
.w-btn:hover {
  background: rgba(128, 128, 128, 0.18);
  color: var(--wt-text-1);
}
.w-btn svg {
  width: 9px;
  height: 9px;
  display: block;
  transition: transform 0.18s cubic-bezier(0.3, 0.7, 0.4, 1);
}
.w-btn svg.flip {
  transform: rotate(180deg);
}

.w-rows {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 3px;
  justify-content: space-around;
  min-height: 0;
}
.w-row {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 19px;
  min-width: 0;
}
.w-label {
  flex: 0 0 auto;
  color: var(--wt-text-3);
  font-size: 10.5px;
  min-width: 50px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.w-spark {
  flex: 1 1 auto;
  height: 22px;
  min-width: 0;
}
.w-spark svg {
  display: block;
  width: 100%;
  height: 100%;
}
.w-bar {
  flex: 1 1 auto;
  height: 3px;
  border-radius: 1.5px;
  background: var(--wt-track);
  overflow: hidden;
  min-width: 0;
}
.w-bar i {
  display: block;
  height: 100%;
  border-radius: 1.5px;
  /* 悬浮窗独立 webview，写字面值 */
  transition: width 0.4s cubic-bezier(0.3, 0.7, 0.4, 1), background 0.4s;
}
.w-val {
  flex: 0 0 auto;
  margin-left: auto;
  font-family: "Cascadia Mono", Consolas, ui-monospace, monospace;
  font-variant-numeric: tabular-nums;
  font-weight: 600;
  font-size: 11.5px;
  white-space: nowrap;
  max-width: 180px;
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
