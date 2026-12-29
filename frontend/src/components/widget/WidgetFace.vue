<script setup lang="ts">
import { computed, ref, toRef, watch } from "vue";
import { settingsState, WIDGET_ITEMS } from "../../store/settings";
import type { WidgetConfig, WidgetMode, WidgetTick } from "../../types";
import { t } from "../../i18n";
import { fmtBytes, fmtDurationShort, fmtSpeedCompact, pctColor } from "../../utils";
import Sparkline from "../common/Sparkline.vue";
import mascotLogo from "../../assets/pulse-logo.png";
import { barGap, barSlots, modes, widgetSize, widgetTokens } from "./appearance";

const props = defineProps<{
  cfg: WidgetConfig;
  tick: WidgetTick | null;
  ping?: number | null;
  hz?: number | null;
  showHud?: boolean;
  preview?: boolean;
}>();
const emit = defineEmits<{ mode: [WidgetMode]; gpu: [number]; open: []; hide: [] }>();
const tick = toRef(props, "tick");
const cfg = toRef(props, "cfg");
const scale = computed(() => cfg.value.fontScale);
const size = computed(() => widgetSize(cfg.value));
const tokens = computed(() => ({ ...widgetTokens(cfg.value), "--bar-gap": barGap + "px" }));
const activeProfile = computed(() => settingsState.data.activeProfile);
const nextMode = computed(() => modes[(modes.indexOf(cfg.value.mode) + 1) % modes.length]);
const setMode = (mode: WidgetMode) => emit("mode", mode);

const CAPACITY = 48;
const cpuHist: number[] = [];
const gpuHist: number[] = [];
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
function cycleGpu() {
  if (gpuCount.value > 1) emit("gpu", (gpuIndex.value + 1) % gpuCount.value);
}
// 同型号显卡也要分开记录。
watch(gpuIndex, () => { gpuPoints = 0; });

watch(tick, (next, previous) => {
  if (!next || previous?.ts === next.ts) return;
  // 无独显数据时，第二条百分比曲线复用为内存。切换来源时不拼接两种读数。
  if (previous?.gpuName !== next.gpuName ||
      (previous?.gpuUtil == null) !== (next.gpuUtil == null)) gpuPoints = 0;
  gpuPoints = Math.min(CAPACITY, gpuPoints + 1);
  cpuHist[cursor] = next.cpuTotal;
  gpuHist[cursor] = next.gpuUtil ?? next.memPct;
  cursor = (cursor + 1) % CAPACITY;
}, { immediate: true });

function ordered(series: number[], count = series.length) {
  if (!cfg.value.showSpark || !count) return [];
  const start = (cursor - count + CAPACITY) % CAPACITY;
  return start < cursor ? series.slice(start, cursor) : series.slice(start).concat(series.slice(0, cursor));
}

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

const memoryRing = ref(false);
const rings = computed(() => {
  const s = tick.value;
  const mem = memoryRing.value || s?.gpuUtil == null;
  return [
    { label: "CPU", value: s?.cpuTotal, color: "var(--accent)" },
    { label: mem ? "MEM" : "GPU", value: mem ? s?.memPct : s?.gpuUtil, color: "var(--teal)" },
  ];
});
const channels = computed(() => rings.value.map((c, i) => ({
  ...c, value: percent(c.value), values: i ? ordered(gpuHist, gpuPoints) : ordered(cpuHist),
})));
// A shared 25-point scale step makes idle load readable while preserving
// the ratio between both channels. The gauges always use a full 0–100 scale.
const chartMax = computed(() => {
  const [cpu, second] = channels.value;
  return Math.ceil(Math.max(25, ...cpu.values, ...second.values) / 25) * 25;
});
watch(() => cfg.value.mode, () => { memoryRing.value = false; });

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
    ping: { value: props.ping == null ? missing : `${Math.round(props.ping)} ms`, title: cfg.value.pingHost },
    hz: { value: props.hz == null ? missing : `${Math.round(props.hz)} Hz` },
    uptime: { value: s ? fmtDurationShort(s.uptimeSecs) : missing },
    procs: { value: s ? String(s.procCount) : missing },
    battery: { ...meter(s?.battery?.percent), title: s?.battery ?
      t(s.battery.acOnline ? "ov.ac" : "ov.onBattery") : undefined },
  };
});
const rows = computed(() => items.value.map((key) => ({
  key, label: t(labels.get(key)!), ...cells.value[key],
})));

const barMetrics = computed(() => cfg.value.barItems.map((key) => {
  const [label, width] = barSlots[key];
  const { value, bar, title } = cells.value[key];
  return {
    key, label, width, title: title ?? t(labels.get(key)!),
    value: value.replace(" ", ""),
    color: bar != null && (key === "cpu" || key === "mem") ? pctColor(bar) : undefined,
  };
}));

</script>

<template>
  <div class="widget" :class="[`is-${cfg.mode}`, cfg.surface, { preview }]"
       :style="tokens">
    <div :key="cfg.mode" class="face"
         :style="{ zoom: scale, width: size.width / scale + 'px', height: size.height / scale + 'px' }">
      <template v-if="cfg.mode === 'bar'">
        <button class="bar-mode" :title="t('w.cycleMode')" @dblclick.stop @click="setMode(nextMode)">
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

      <template v-else-if="cfg.mode === 'ring'">
        <div class="dials">
          <component v-for="(dial, index) in rings" :key="index"
            :is="index && tick?.gpuUtil != null ? 'button' : 'div'"
            class="dial" :style="{ '--ink': dial.color }"
            :title="index && tick?.gpuUtil != null ? t('w.toggleRing') : undefined"
            @click="index && tick?.gpuUtil != null && (memoryRing = !memoryRing)">
            <svg viewBox="0 0 68 68" aria-hidden="true">
              <circle cx="34" cy="34" r="30" class="rail" />
              <circle cx="34" cy="34" r="30" pathLength="100" stroke-dasharray="100"
                :stroke-dashoffset="100 - Math.min(100, Math.max(0, dial.value ?? 0))"
                :opacity="dial.value ? 1 : 0" class="arc" />
            </svg>
            <b>{{ dial.value == null ? missing : Math.round(dial.value) }}<span v-if="dial.value != null">%</span></b>
            <span>{{ dial.label }}</span>
          </component>
        </div>
        <button class="cycle" :title="t('w.cycleMode')" @click="setMode(nextMode)">
          <svg viewBox="0 0 20 20"><rect x="2" y="5" width="16" height="10" rx="3"/><path d="M10 5v10"/></svg>
        </button>
        <div class="strip">
          <span v-if="tick?.gpuTemp">GPU <b>{{ Math.round(tick.gpuTemp) }}°</b></span>
          <span v-else-if="tick && rings[1].label === 'MEM'">MEM <b>{{ fmtBytes(tick.memUsed).replace(" ", "") }}</b></span>
          <span v-else>MEM <b>{{ percent(tick?.memPct) }}</b></span>
          <span class="transfer">
            <b><i>↓</i>{{ compact[0] }}</b>
            <b><i>↑</i>{{ compact[1] }}</b>
          </span>
        </div>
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
            <button :title="t('w.openMain')" @click="emit('open')">
              <svg viewBox="0 0 20 20"><path d="M8 4H4a1 1 0 0 0-1 1v11h12v-5M11 3h6v6m0-6-8 8"/></svg>
            </button>
            <button class="hide" :title="t('w.hide')" @click="emit('hide')">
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
              v-if="cfg.showSpark" :values="c.values" :max="chartMax" :width="104" preserveAspectRatio="none"
              :height="22" color="var(--ink)"
            />
          </div>
        </div>

        <div v-if="cfg.mode === 'pill'" class="bottom">
          <button :title="t('set.widgetMode.card')" @dblclick.stop @click="setMode('card')">
            <svg viewBox="0 0 20 20"><path d="M3 9V4h5m9 7v5h-5M4 15 16 5"/></svg>
          </button>
          <span class="transfer">
            <b><i>↓</i>{{ compact[0] }}</b>
            <b><i>↑</i>{{ compact[1] }}</b>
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
        {{ t("w.opacity") }} <b>{{ Math.round(cfg.opacity * 100) }}%</b>
      </div>
    </Transition>
  </div>
</template>

<style scoped>
/* 独立 webview 与设置预览共享主题，不依赖主窗口的全局样式。 */
.widget {
  --ease: cubic-bezier(0.22, 1, 0.36, 1);
  --t-fast: 0.14s;
  --t-med: 0.22s;
  --t-slow: 0.45s;
  --text-2: color-mix(in srgb, var(--text-1) 84%, var(--panel));
  --text-3: color-mix(in srgb, var(--text-1) 66%, var(--panel));
  --line: color-mix(in srgb, var(--text-1) 18%, transparent);
  --hover: color-mix(in srgb, var(--accent) 12%, transparent);
  --mono: "Cascadia Mono", Consolas, ui-monospace, monospace;
  position: absolute;
  inset: 0;
  overflow: hidden;
  border-radius: var(--radius);
  transition: color var(--t-med) var(--ease);
  color: var(--text-1);
  font: 12px/1 "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", sans-serif;
  font-variant-numeric: tabular-nums;
  user-select: none;
  white-space: nowrap;
  cursor: default;
}
.widget * { box-sizing: border-box; }
/* 底色和高光合成后统一调节不透明度，读数和操作按钮保持清晰。 */
.widget::before {
  content: "";
  position: absolute;
  inset: 0;
  border-radius: inherit;
  pointer-events: none;
  background-color: var(--panel);
  box-shadow: inset 0 0 0 1px var(--line), inset 0 1px 0 color-mix(in srgb, var(--text-1) 12%, transparent);
  opacity: var(--opacity);
  transition: background-color var(--t-med) var(--ease);
}
.widget.glass::before, .widget.frosted::before {
  background-image: linear-gradient(137deg, color-mix(in srgb, white var(--shine), transparent), transparent 52%,
    color-mix(in srgb, var(--accent) 5%, transparent));
}
.widget.frosted::before { box-shadow: inset 0 0 0 1px var(--line); }
.widget.preview { pointer-events: none; }
.widget.preview.glass { backdrop-filter: blur(13px); }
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
.is-card .face { padding: 10px 14px 12px; }
.is-pill .face { padding: 8px 20px; display: flex; flex-direction: column; }
b { font-family: var(--mono); font-weight: 600; }
i { display: block; font-style: normal; }
header, .actions, .bottom, .transfer, .readout, .is-bar .face, .metric {
  display: flex;
  align-items: center;
}
header { height: 22px; gap: 6px; }
strong { font-size: 13px; letter-spacing: 0.15px; }
button svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-linecap: round;
  stroke-linejoin: round;
  stroke-width: 1.8;
}
.mascot-ico { filter: drop-shadow(0 0 3px color-mix(in srgb, var(--accent) 36%, transparent)); width: 20px; height: 20px; object-fit: contain; display: block; flex: 0 0 auto; }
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
  max-width: 74px;
  overflow: hidden;
  text-overflow: ellipsis;
  background: var(--hover);
  color: var(--accent);
  font-size: 10px;
  font-weight: 600;
}
.actions { margin-left: auto; }
.actions, .bottom button, .cycle {
  opacity: 0;
  transition: opacity var(--t-fast) var(--ease), background var(--t-fast) var(--ease);
}
.widget:is(:hover, :has(:focus-visible)) :is(.actions, .bottom button, .cycle) { opacity: 1; }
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
.is-card .channels { height: 62px; padding: 8px 0 6px; }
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
  font-size: 10.5px;
  font-weight: 700;
  line-height: 13px;
  letter-spacing: 0.4px;
}
.channel b { font-size: 13px; line-height: 13px; }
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
.is-pill .channels { flex: 1; column-gap: 0; }
.is-pill .channel { padding: 5px 9px 0; background: transparent; border-radius: 0; }
.is-pill .channel + .channel { box-shadow: inset 1px 0 var(--line); }
.is-pill .spark { left: 8%; width: 84%; }
.bottom { justify-content: space-between; height: 22px; padding: 0 9px; }
.bottom .transfer { gap: 8px; }
.transfer { gap: 12px; }
.transfer b { display: flex; gap: 2px; font-size: 11px; }
.transfer i { color: var(--green); }
.transfer b + b i { color: var(--accent); }
.metric { height: 23px; gap: 10px; }
.metric > span:first-child { color: var(--text-2); font-weight: 500; font-size: 11.5px; margin-right: auto; }
.metric b { min-width: 41px; text-align: right; white-space: pre; }
.track { width: 112px; height: 4px; border-radius: 2px; background: var(--line); }
.track i {
  height: 100%;
  border-radius: inherit;
  background-image: linear-gradient(100deg, transparent 30%, color-mix(in srgb, var(--panel) 30%, transparent) 76%, transparent);
  transition: width var(--t-slow) var(--ease), background-color var(--t-slow) var(--ease);
}

.is-bar .face { padding: 0 9px; gap: var(--bar-gap); }
.is-bar .face > * { flex: none; position: relative; }
.bar-mode { width: 20px; }
.readout {
  justify-content: space-between;
  color: var(--text-2);
  font: 700 10px/1 var(--mono);
}
.readout b { font-size: 12px; color: var(--text-1); transition: color var(--t-med) var(--ease); }
.is-bar .transfer { gap: 0; justify-content: space-between; }
.is-bar .transfer b { width: 45px; justify-content: center; }
.is-bar .face > span + span::before {
  content: "";
  position: absolute;
  left: calc(var(--bar-gap) / -2 - 1.5px);
  height: 3px;
  width: 3px;
  border-radius: 50%;
  background: var(--line);
}

.dials { height: 77px; display: flex; align-items: center; justify-content: space-evenly; }
.dial {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2px;
  width: 66px;
  height: 66px;
  border-radius: 50%;
  color: var(--text-1);
}
button.dial:hover { color: var(--text-1); }
.dial svg { position: absolute; inset: 0; width: 100%; height: 100%; stroke-width: 4; transform: rotate(-90deg); fill: none; }
.rail { stroke: var(--line); }
.arc { stroke: var(--ink); stroke-linecap: round; transition: stroke-dashoffset var(--t-slow) var(--ease), opacity var(--t-med); }
.dial b { font-size: 18px; line-height: 18px; margin-top: 3px; }
.dial b span { font-size: 11px; margin-left: 1px; }
.dial > span { font: 700 10px/1 var(--mono); letter-spacing: 0.75px; color: var(--ink); }
.cycle { position: absolute; top: 5px; right: 5px; }
.strip {
  border-top: 1px solid var(--line);
  display: flex;
  height: 27px;
  align-items: center;
  justify-content: space-between;
  padding: 0 15px;
  font: 600 10px/1 var(--mono);
  color: var(--text-2);
}
.strip b { color: var(--text-1); font-size: 11px; }
.strip .transfer { gap: 9px; }
@media (prefers-reduced-motion: reduce) {
  .widget, .widget::before, .widget * { transition: none !important; animation: none !important; }
}
</style>
