<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Menu } from "@tauri-apps/api/menu";
import {
  applyProfile, BAR_ITEM_CANDIDATES, DEFAULT_WIDGET_CONFIG, disposeSettings, initSettings,
  PROFILES, settingsState, updateSettings, WIDGET_ITEMS,
} from "../store/settings";
import type { Sample, WidgetMode, WidgetTick } from "../types";
import { palette } from "../theme";
import { t } from "../i18n";
import { fmtBytes, fmtDurationShort, fmtSpeedCompact, pctColor } from "../utils";
import Sparkline from "./common/Sparkline.vue";
import WidgetFrame from "./widget/WidgetFrame.vue";
import mascotLogo from "../assets/pulse-logo.png";

const cfg = computed(() => settingsState.data.widget);
const activeProfile = computed(() => settingsState.data.activeProfile);
const tick = shallowRef<WidgetTick | null>(null);
const ping = ref<number | null>(null);
const hz = ref<number | null>(null);
let unlisten: UnlistenFn | undefined;
let disposed = false;

// 除首帧外只接收 WidgetTick，不持有 Sample 或主窗口的历史队列。
function firstTick(s: Sample): WidgetTick {
  return {
    ts: s.ts, cpuTotal: s.cpuTotal, memUsed: s.memUsed, memTotal: s.memTotal,
    memPct: s.memTotal ? s.memUsed / s.memTotal * 100 : 0,
    gpuUtil: s.gpu?.util ?? null, gpuTemp: s.gpu?.temp || null,
    gpuName: s.gpu?.name ?? null, gpuCount: s.gpus?.length ?? (s.gpu ? 1 : 0),
    gpuMemPct: s.gpu?.memTotal ? s.gpu.memUsed / s.gpu.memTotal * 100 : null,
    netRxBps: s.nets.reduce((sum, n) => sum + n.rxBps, 0),
    netTxBps: s.nets.reduce((sum, n) => sum + n.txBps, 0),
    diskReadBps: s.diskReadBps, diskWriteBps: s.diskWriteBps, diskActivePct: s.diskActivePct,
    uptimeSecs: s.uptimeSecs, procCount: s.procCount, battery: s.battery, profile: s.profile,
  };
}

const CAPACITY = 48;
const cpuHist: number[] = [];
const gpuHist: number[] = [];
const netHist: number[] = [];
let cursor = 0;
let gpuPoints = 0;
const gpuCount = computed(() => tick.value?.gpuCount ?? 0);
const gpuIndex = computed(() => {
  const index = settingsState.data.selectedGpuIndex;
  return index >= 0 && index < gpuCount.value ? index : 0;
});
const gpuTitle = computed(() => {
  const name = tick.value?.gpuName;
  if (gpuCount.value < 2) return name ?? undefined;
  return [name, `GPU #${gpuIndex.value + 1}`, t("ov.gpuSwitch")].filter(Boolean).join(" · ");
});
function selectGpu(index: number) {
  if (index === gpuIndex.value || index >= gpuCount.value) return;
  void updateSettings({ selectedGpuIndex: index }).catch(console.warn);
}
function cycleGpu() {
  if (gpuCount.value > 1) selectGpu((gpuIndex.value + 1) % gpuCount.value);
}
// 同型号显卡也要分开记录。
watch(gpuIndex, () => { gpuPoints = 0; });

function receive(next: WidgetTick) {
  if (disposed || tick.value?.ts === next.ts) return;
  // 无独显数据时，第二条百分比曲线复用为内存。切换来源时不拼接两种读数。
  if (tick.value?.gpuName !== next.gpuName ||
      (tick.value?.gpuUtil == null) !== (next.gpuUtil == null)) gpuPoints = 0;
  gpuPoints = Math.min(CAPACITY, gpuPoints + 1);
  cpuHist[cursor] = next.cpuTotal;
  gpuHist[cursor] = next.gpuUtil ?? next.memPct;
  netHist[cursor] = next.netRxBps + next.netTxBps;
  cursor = (cursor + 1) % CAPACITY;
  tick.value = next;
}

function ordered(series: number[], count = series.length) {
  if (!cfg.value.showSpark || !count) return [];
  const start = (cursor - count + CAPACITY) % CAPACITY;
  return start < cursor ? series.slice(start, cursor) : series.slice(start).concat(series.slice(0, cursor));
}

onMounted(async () => {
  // 采样器使用 emit_to("widget", …)，监听目标必须包含窗口标签。
  const [, stop] = await Promise.all([
    initSettings(),
    listen<WidgetTick>("widget-tick", ({ payload }) => receive(payload), { target: "widget" }),
  ]);
  unlisten = stop;
  if (disposed) {
    unlisten();
    disposeSettings();
    return;
  }
  const s = await invoke<Sample | null>("get_latest").catch(() => null);
  if (s && !tick.value) receive(firstTick(s));
});

const barKeys = new Set(BAR_ITEM_CANDIDATES.map(({ key }) => key));
const barItems = computed(() => {
  const keys = [...new Set(cfg.value.barItems)].filter((key) => barKeys.has(key));
  return keys.length ? keys.slice(0, 5) : DEFAULT_WIDGET_CONFIG.barItems;
});

// 两处共用一个探测任务，配置广播不重启未变化的计时器。
watch(() => cfg.value.items.includes("ping") || barItems.value.includes("ping")
  ? cfg.value.pingHost || DEFAULT_WIDGET_CONFIG.pingHost : null,
  (host, _, cleanup) => {
    ping.value = null;
    if (!host) return;
    let expired = false;
    let pending = false;
    async function probe() {
      if (pending) return;
      pending = true;
      const ms = await invoke<number | null>("ping_latency", { host }).catch(() => null);
      if (!expired) ping.value = ms;
      pending = false;
    }
    void probe();
    const timer = window.setInterval(probe, 4000);
    cleanup(() => {
      expired = true;
      window.clearInterval(timer);
    });
  }, { immediate: true });

watch(() => cfg.value.items.includes("hz"), (enabled, _, cleanup) => {
  hz.value = null;
  if (!enabled) return;
  let expired = false;
  cleanup(() => { expired = true; });
  void invoke<number | null>("get_refresh_rate").then((rate) => {
    if (!expired) hz.value = rate;
  }).catch(console.warn);
}, { immediate: true });

const missing = "—";
const percent = (v?: number | null) => v == null ? missing : `${Math.round(v)}%`;
const speed = (v?: number) => v == null ? missing : fmtSpeedCompact(v);
const rates = computed(() => [speed(tick.value?.netRxBps), speed(tick.value?.netTxBps)]);
// 每个方向最多五个等宽字符，避免 99.99K/s 舍入为 100.0K 时挤占相邻读数。
const compact = computed(() => rates.value.map((v) => {
  const rate = v.replace(/(?:\.0)?([BKMG])\/s$/, "$1");
  return rate.length > 5 ? ">999G" : rate;
}));
const status = computed(() => {
  if (!tick.value) return "";
  if ((tick.value.gpuTemp ?? 0) >= 85) return "hot";
  return tick.value.cpuTotal >= 85 ? "busy" : "live";
});

const channels = computed(() => {
  const s = tick.value;
  const network = cfg.value.mode === "card" && s?.gpuUtil == null;
  return [
    { label: "CPU", value: percent(s?.cpuTotal), color: "var(--accent)", values: ordered(cpuHist), max: 100 },
    network
      ? { label: "NET", value: s ? speed(s.netRxBps + s.netTxBps) : missing,
          color: "var(--green)", values: ordered(netHist), max: null }
      : { label: s?.gpuUtil == null ? "MEM" : "GPU", value: percent(s?.gpuUtil ?? s?.memPct),
          color: "var(--teal)", values: ordered(gpuHist, gpuPoints), max: 100 },
  ];
});

interface Metric {
  value: string;
  bar?: number | null;
  title?: string;
}
const meter = (v?: number | null): Metric => ({ value: percent(v), bar: v });
const labels = new Map(WIDGET_ITEMS.map((item) => [item.key, item.labelKey]));
const items = computed(() => cfg.value.items.filter((key) => labels.has(key)));

const cells = computed<Record<string, Metric>>(() => {
  const s = tick.value;
  return {
    cpu: meter(s?.cpuTotal),
    mem: { ...meter(s?.memPct), title: s ? `${fmtBytes(s.memUsed)} / ${fmtBytes(s.memTotal)}` : undefined },
    gpu: { ...meter(s?.gpuUtil), title: gpuTitle.value },
    net: { value: `↓${rates.value[0]}  ↑${rates.value[1]}` },
    temp: { value: s?.gpuTemp ? `${Math.round(s.gpuTemp)} °C` : missing, title: s?.gpuName ?? undefined },
    disk: { ...meter(s?.diskActivePct), title: s ?
      `${t("ov.diskRead")} ${speed(s.diskReadBps)} · ${t("ov.diskWrite")} ${speed(s.diskWriteBps)}` : undefined },
    ping: { value: ping.value == null ? missing : `${Math.round(ping.value)} ms`, title: cfg.value.pingHost },
    hz: { value: hz.value == null ? missing : `${Math.round(hz.value)} Hz` },
    uptime: { value: s ? fmtDurationShort(s.uptimeSecs) : missing },
    procs: { value: s ? String(s.procCount) : missing },
    battery: { ...meter(s?.battery?.percent), title: s?.battery ?
      t(s.battery.acOnline ? "ov.ac" : "ov.onBattery") : undefined },
  };
});
const rows = computed(() => items.value.map((key) => ({
  key, label: t(labels.get(key)!), ...cells.value[key],
})));

// 固定每类读数的最大字宽，避免采样时窗口跟着数值跳动。网速保留两组方向和单位。
const barSlots: Record<string, [string, number]> = {
  cpu: ["CPU", 54], mem: ["MEM", 54], gpu: ["GPU", 54], battery: ["BAT", 54],
  temp: ["TEMP", 68], disk: ["DISK", 60], ping: ["PING", 76], net: ["NET", 94],
};
const barGap = 14;
const barWidth = computed(() => 2 * 9 + 20 + barItems.value.reduce(
  (sum, key) => sum + barGap + barSlots[key][1], 0,
));
const barMetrics = computed(() => barItems.value.map((key) => {
  const [label, width] = barSlots[key];
  const { value, bar, title } = cells.value[key];
  return {
    key, label, width, title: title ?? t(labels.get(key)!),
    value: value.replace(" ", ""),
    color: bar != null && (key === "cpu" || key === "mem") ? pctColor(bar) : undefined,
  };
}));

const scale = computed(() => Math.max(0.85, Math.min(1.2, cfg.value.fontScale)));
const size = computed(() => {
  const { mode, showSpark } = cfg.value;
  // 卡片上下内距 8+10，顶栏 22，波形含间隔 54，指标行高 23。
  const [w, h] = mode === "card" ? [252, 40 + (showSpark ? 54 : 0) + items.value.length * 23]
    : mode === "pill" ? [212, showSpark ? 80 : 56] : [barWidth.value, 34];
  return { width: Math.ceil(w * scale.value), height: Math.ceil(h * scale.value) };
});
const preview = ref<number | null>(null);
const opacity = computed(() => preview.value ?? Math.max(0.35, Math.min(1, cfg.value.opacity)));
const showHud = ref(false);
let hudTimer: number | undefined;
let saveTimer: number | undefined;
let revision = 0;
function adjustOpacity(e: WheelEvent) {
  if (!e.ctrlKey) return;
  e.preventDefault();
  if (!e.deltaY) return;
  const value = Math.max(35, Math.min(100, Math.round(opacity.value * 100) - Math.sign(e.deltaY) * 5)) / 100;
  preview.value = value;
  showHud.value = true;
  window.clearTimeout(hudTimer);
  hudTimer = window.setTimeout(() => { showHud.value = false; }, 1100);
  window.clearTimeout(saveTimer);
  const id = ++revision;
  saveTimer = window.setTimeout(async () => {
    saveTimer = undefined;
    try {
      await updateSettings({ widget: { opacity: value } });
    } catch (error) {
      console.warn(error);
    } finally {
      // 新一轮滚动已开始时，旧的 IPC 回执不能清掉本地预览。
      if (revision === id) preview.value = null;
    }
  }, 260);
}
const tokens = computed(() => {
  const p = palette.value;
  return {
    "--panel": p.bg, "--text-1": p.tooltipText, "--text-2": p.text, "--text-3": p.textFaint,
    "--accent": p.accent, "--green": p.green, "--teal": p.teal, "--orange": p.orange, "--red": p.red,
    "--opacity": `${Math.round(opacity.value * 100)}%`,
    "--bar-gap": `${barGap}px`,
  };
});

const modes: WidgetMode[] = ["card", "pill", "bar"];
const nextMode = computed(() => modes[(modes.indexOf(cfg.value.mode) + 1) % modes.length]);
const setMode = (mode: WidgetMode) => void updateSettings({ widget: { mode } }).catch(console.warn);
const openMain = () => void invoke("show_main_window").catch(console.warn);
const hide = () => void invoke("set_widget_visible", { visible: false }).catch(console.warn);

// Windows 原生拖拽可能接管 mouseup。第二次按下时先于拖拽指令处理，
// 浏览器正常派发 dblclick 时也只打开一次。
let handledAt = -Infinity;
function openOnDoubleClick(e: MouseEvent) {
  if (e.button !== 0 || (e.target as Element).closest("button")) return;
  if (e.type === "mousedown") {
    if (e.detail !== 2) return;
    e.stopPropagation();
    handledAt = e.timeStamp;
  } else if (e.timeStamp - handledAt < 500) return;
  openMain();
}

let menu: Menu | undefined;
async function contextMenu() {
  // popup 返回时菜单可能仍在等待选择，保留回调直至下次打开或卸载。
  await menu?.close();
  menu = await Menu.new({
    items: [
      { text: t("w.openMain"), action: openMain },
      { item: "Separator" },
      ...modes.map((mode) => ({
        text: t(`set.widgetMode.${mode}`), checked: cfg.value.mode === mode, action: () => setMode(mode),
      })),
      ...(gpuCount.value > 1 ? [{
        text: t("ov.gpuSwitch"),
        items: Array.from({ length: gpuCount.value }, (_, index) => ({
          text: `GPU #${index + 1}`, checked: gpuIndex.value === index, action: () => selectGpu(index),
        })),
      }] : []),
      {
        text: t("profile.title"),
        items: PROFILES.map(({ id, labelKey }) => ({
          text: t(labelKey), checked: activeProfile.value === id,
          action: () => void applyProfile(id).catch(console.warn),
        })),
      },
      { item: "Separator" },
      {
        text: t("set.widgetLocked"), checked: cfg.value.locked,
        action: () => void updateSettings({ widget: { locked: !cfg.value.locked } }).catch(console.warn),
      },
      { text: t("w.hide"), action: hide },
    ],
  });
  if (disposed) return menu.close();
  await menu.popup();
}

onBeforeUnmount(() => {
  disposed = true;
  window.clearTimeout(hudTimer);
  window.clearTimeout(saveTimer);
  if (saveTimer !== undefined) void updateSettings({ widget: { opacity: opacity.value } }).catch(console.warn);
  unlisten?.();
  disposeSettings();
  void menu?.close().catch(console.warn);
});
</script>

<template>
  <WidgetFrame
    v-if="settingsState.loaded"
    v-bind="size"
    class="widget"
    :class="cfg.mode"
    :style="tokens"
    @wheel="adjustOpacity"
    @contextmenu.prevent="contextMenu().catch(console.warn)"
    @mousedown.capture="openOnDoubleClick"
    @dblclick="openOnDoubleClick"
  >
    <div :key="cfg.mode" class="face"
         :style="{ zoom: scale, width: size.width / scale + 'px', height: size.height / scale + 'px' }">
      <template v-if="cfg.mode === 'bar'">
        <button class="bar-mode" :title="t('set.widgetMode.card')" @dblclick.stop @click="setMode('card')">
          <img :src="mascotLogo" alt="Pulse" class="mascot-ico" draggable="false" />
        </button>
        <span v-for="metric in barMetrics" :key="metric.key"
              :class="metric.key === 'net' ? 'transfer' : 'readout'"
              :style="{ width: metric.width + 'px' }" :title="metric.title">
          <template v-if="metric.key === 'net'">
            <b><i>↓</i>{{ compact[0] }}</b>
            <b><i>↑</i>{{ compact[1] }}</b>
          </template>
          <template v-else>
            {{ metric.label }}<b :style="{ color: metric.color }">{{ metric.value }}</b>
          </template>
        </span>
      </template>

      <template v-else>
        <header v-if="cfg.mode === 'card'">
          <img :src="mascotLogo" alt="Pulse" class="mascot-ico" draggable="false" />
          <strong>Pulse</strong>
          <i class="status" :class="status" :title="status === 'hot' ? 'GPU ' + cells.temp.value
            : status === 'busy' ? 'CPU ' + cells.cpu.value : t(tick ? 'ov.live' : 'ov.connecting')" />
          <span v-if="activeProfile !== 'default'" class="profile">{{ t(`profile.${activeProfile}`) }}</span>
          <div class="actions" @dblclick.stop>
            <button :title="t('w.cycleMode')" @click="setMode(nextMode)">
              <svg viewBox="0 0 20 20"><rect x="2" y="5" width="16" height="10" rx="5"/><path d="M10 5v10"/></svg>
            </button>
            <button :title="t('w.openMain')" @click="openMain">
              <svg viewBox="0 0 20 20"><path d="M8 4H4a1 1 0 0 0-1 1v11h12v-5M11 3h6v6m0-6-8 8"/></svg>
            </button>
            <button class="hide" :title="t('w.hide')" @click="hide">
              <svg viewBox="0 0 20 20"><path d="m5 5 10 10M15 5 5 15"/></svg>
            </button>
          </div>
        </header>

        <div v-if="cfg.showSpark || cfg.mode === 'pill'" class="channels">
          <div v-for="c in channels" :key="c.label" class="channel" :style="{ '--ink': c.color }">
            <button v-if="c.label === 'GPU' && gpuCount > 1" class="gpu-switch"
                    :title="gpuTitle" @click="cycleGpu">
              <span :key="gpuIndex">GPU {{ gpuIndex + 1 }}</span>
            </button>
            <span v-else :title="c.label === 'GPU' ? gpuTitle : undefined">{{ c.label }}</span>
            <b>{{ c.value }}</b>
            <Sparkline
              v-if="cfg.showSpark" :values="c.values" :max="c.max" :width="104"
              :height="22" color="var(--ink)"
            />
          </div>
        </div>

        <div v-if="cfg.mode === 'pill'" class="bottom">
          <button :title="t('set.widgetMode.card')" @dblclick.stop @click="setMode('card')">
            <svg viewBox="0 0 20 20"><path d="M3 9V4h5m9 7v5h-5M4 15 16 5"/></svg>
          </button>
          <span class="transfer">
            <b><i>↓</i>{{ rates[0] }}</b>
            <b><i>↑</i>{{ rates[1] }}</b>
          </span>
          <button :title="t('set.widgetMode.bar')" @dblclick.stop @click="setMode('bar')">
            <svg viewBox="0 0 20 20"><rect x="2" y="7" width="16" height="6" rx="2"/></svg>
          </button>
        </div>
        <template v-else>
          <div v-for="row in rows" :key="row.key" class="metric" :title="row.title">
            <button v-if="row.key === 'gpu' && gpuCount > 1" class="gpu-switch"
                    :title="gpuTitle" @click="cycleGpu">
              <span :key="gpuIndex">GPU {{ gpuIndex + 1 }}</span>
            </button>
            <span v-else>{{ row.label }}</span>
            <span v-if="row.bar != null" class="track">
              <i :style="{ width: Math.min(100, Math.max(0, row.bar)) + '%', backgroundColor: pctColor(row.bar) }" />
            </span>
            <b>{{ row.value }}</b>
          </div>
        </template>
      </template>
    </div>
    <Transition name="hud">
      <div v-if="showHud" class="opacity-hud" role="status">
        {{ settingsState.data.locale === 'zh' ? '透明度' : 'Opacity' }} <b>{{ Math.round(opacity * 100) }}%</b>
      </div>
    </Transition>
  </WidgetFrame>
</template>

<style scoped>
/* 独立 webview。深浅两套颜色随 theme.palette 更新，不依赖主窗口样式。 */
.widget {
  --ease: cubic-bezier(0.22, 1, 0.36, 1);
  --t-fast: 0.14s;
  --t-med: 0.22s;
  --t-slow: 0.45s;
  --line: color-mix(in srgb, var(--text-1) 18%, transparent);
  --hover: color-mix(in srgb, var(--accent) 12%, transparent);
  --mono: "Cascadia Mono", Consolas, ui-monospace, monospace;
  position: fixed;
  inset: 0;
  overflow: hidden;
  border-radius: 13px;
  box-shadow: inset 0 0 0 1px var(--line), inset 0 1px 0 color-mix(in srgb, var(--panel) 55%, transparent);
  background: color-mix(in srgb, var(--panel) var(--opacity), transparent);
  transition: background-color var(--t-fast) var(--ease), border-radius var(--t-med) var(--ease);
  color: var(--text-1);
  font: 12px/1 "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", sans-serif;
  font-variant-numeric: tabular-nums;
  user-select: none;
  white-space: nowrap;
  cursor: default;
}
.widget * { box-sizing: border-box; }
.widget.pill { border-radius: 24px; }
.widget.bar { border-radius: 9px; }
.face {
  position: absolute;
  top: 0;
  left: 0;
  transition: opacity var(--t-fast) var(--ease);
  animation: reveal var(--t-med) var(--ease);
}
@keyframes reveal {
  from { opacity: 0; transform: scale(0.97); }
  to { opacity: 1; transform: scale(1); }
}
.opacity-hud {
  position: absolute;
  left: 50%;
  top: 50%;
  transform: translate(-50%, -50%);
  border-radius: 20px;
  padding: 5px 9px;
  font-size: 11px;
  font-weight: 600;
  background: color-mix(in srgb, var(--text-1) 93%, transparent);
  color: var(--panel);
  pointer-events: none;
}
.opacity-hud b { margin-left: 3px; }
.hud-enter-active, .hud-leave-active {
  transition: transform var(--t-fast) var(--ease), opacity var(--t-fast) var(--ease);
}
.hud-enter-from, .hud-leave-to {
  opacity: 0;
  transform: translate(-50%, -50%) scale(0.95);
}
.card .face { padding: 8px 13px 10px; }
.pill .face { padding: 7px 10px; display: flex; flex-direction: column; }
b { font-family: var(--mono); font-weight: 600; }
i { display: block; font-style: normal; }
header, .actions, .bottom, .transfer, .readout, .bar .face, .metric {
  display: flex;
  align-items: center;
}
header { height: 22px; gap: 6px; }
strong { font-size: 13px; letter-spacing: 0.15px; }
.pulse, button svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-linecap: round;
  stroke-linejoin: round;
  stroke-width: 1.8;
}
.pulse, .bar-mode svg { width: 18px; height: 18px; color: var(--accent); }
.mascot-ico { width: 18px; height: 18px; object-fit: contain; display: block; flex: 0 0 auto; }
.status {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--text-3);
}
.status.live { background: var(--green); animation: breathe 2.6s var(--ease) infinite; }
@keyframes breathe { 50% { opacity: 0.42; } }
.status.busy, .status.hot {
  color: var(--orange);
  background: currentColor;
  animation: alert-pulse 1.45s var(--ease) infinite;
}
.status.hot { color: var(--red); animation-duration: 1.1s; }
@keyframes alert-pulse {
  from { box-shadow: 0 0 0 0 color-mix(in srgb, currentColor 55%, transparent); }
  to { box-shadow: 0 0 0 5px color-mix(in srgb, currentColor 0%, transparent); }
}
.profile {
  padding: 3px 6px;
  border-radius: 5px;
  background: var(--hover);
  color: var(--accent);
  font-size: 10px;
  font-weight: 600;
}
.actions { margin-left: auto; }
.actions, .bottom button {
  opacity: 0;
  transition: opacity var(--t-fast) var(--ease);
}
.widget:is(:hover, :focus-within) :is(.actions, .bottom button) { opacity: 1; }
button {
  display: grid;
  place-items: center;
  width: 22px;
  height: 22px;
  padding: 0;
  border: 0;
  background: transparent;
  border-radius: 6px;
  color: var(--text-2);
  cursor: pointer;
  transition: background var(--t-fast), color var(--t-fast), transform var(--t-fast) var(--ease);
}
button:hover, button:focus-visible { background: var(--hover); color: var(--accent); }
button:focus-visible { outline: 1px solid var(--accent); }
button:active { transform: scale(0.96); }
.hide:hover { color: var(--red); background: color-mix(in srgb, var(--red) 12%, transparent); }

.channels {
  display: grid;
  grid-template-columns: 1fr 1fr;
  align-items: stretch;
  column-gap: 6px;
}
.card .channels { height: 54px; padding: 5px 0; }
.channel {
  position: relative;
  display: flex;
  justify-content: space-between;
  align-items: flex-start;
  padding: 6px 8px 0;
  border-radius: 7px;
  background: color-mix(in srgb, var(--ink) 7%, transparent);
  isolation: isolate;
  overflow: hidden;
}
.channel span {
  color: var(--ink);
  font-size: 10px;
  font-weight: 700;
  line-height: 13px;
  letter-spacing: 0.4px;
}
.channel b { font-size: 12px; line-height: 13px; }
.gpu-switch {
  display: flex;
  width: auto;
  height: 17px;
  margin: -2px 0 0 -3px;
  padding: 0 3px;
  gap: 3px;
  color: var(--teal);
  font: 600 11px/1 var(--mono);
  border-radius: 4px;
}
.gpu-switch::after {
  content: "";
  width: 4px;
  height: 4px;
  border: solid currentColor;
  border-width: 1px 1px 0 0;
  transform: rotate(45deg);
}
.gpu-switch span { animation: switch-gpu var(--t-med) var(--ease); }
@keyframes switch-gpu {
  from { opacity: 0.4; transform: translateX(-3px); }
}
.metric .gpu-switch { margin-top: 0; margin-right: auto; }
.channel .spark { position: absolute; inset: auto 0 1px; width: 100%; height: 22px; z-index: -1; }
.pill .channels { flex: 1; column-gap: 0; }
.pill .channel { padding: 5px 12px 0; background: transparent; border-radius: 0; }
.pill .channel + .channel { box-shadow: inset 1px 0 var(--line); }
.pill .spark { left: 8%; width: 84%; }
.bottom { justify-content: space-between; height: 22px; }
.transfer { gap: 12px; }
.transfer b { display: flex; gap: 2px; font-size: 11px; }
.transfer i { color: var(--green); }
.transfer b + b i { color: var(--accent); }
.metric { height: 23px; gap: 10px; }
.metric > span:first-child { color: var(--text-2); font-weight: 500; font-size: 11.5px; margin-right: auto; }
.metric b { min-width: 41px; text-align: right; white-space: pre; }
.track { width: 42px; height: 4px; border-radius: 2px; background: var(--line); }
.track i {
  height: 100%;
  border-radius: inherit;
  background-image: linear-gradient(100deg, transparent 30%, color-mix(in srgb, var(--panel) 30%, transparent) 76%, transparent);
  transition: width var(--t-slow) var(--ease), background-color var(--t-slow) var(--ease);
}

.bar .face { padding: 0 9px; gap: var(--bar-gap); }
.bar .face > * { flex: none; position: relative; }
.bar-mode { width: 20px; }
.readout {
  justify-content: space-between;
  color: var(--text-2);
  font: 700 10px/1 var(--mono);
}
.readout b { font-size: 12px; color: var(--text-1); transition: color var(--t-med) var(--ease); }
.bar .transfer { gap: 0; justify-content: space-between; }
.bar .transfer b { width: 45px; justify-content: space-between; }
.bar .face > span + span::before {
  content: "";
  position: absolute;
  left: calc(var(--bar-gap) / -2);
  height: 10px;
  width: 1px;
  background: var(--line);
}

.widget[data-edge] { border-radius: 6px; }
.widget[data-edge] .face, .widget[data-edge] .opacity-hud { opacity: 0; pointer-events: none; animation: none; }
.widget[data-edge]::after {
  content: "";
  position: absolute;
  top: 50%;
  transform: translateY(-50%);
  height: min(36px, 60%);
  width: 3px;
  border-radius: 3px;
  background: var(--accent);
  box-shadow: 0 0 6px color-mix(in srgb, var(--accent) 50%, transparent);
  animation: edge-glow 2.8s var(--ease) infinite;
}
@keyframes edge-glow {
  50% { opacity: 0.55; transform: translateY(-50%) scaleY(0.84); }
}
.widget[data-edge="left"]::after { right: 3px; }
.widget[data-edge="right"]::after { left: 3px; }
@media (prefers-reduced-motion: reduce) {
  .widget, .widget *, .widget[data-edge]::after { transition: none !important; animation: none !important; }
}
</style>
