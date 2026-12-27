<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { AnimatePresence, motion } from "motion-v";
import { i18n, t } from "../i18n";
import {
  drillToProcess, getHistorySince, goPage, latest, live,
  pushToast, settingsState, staticInfo, tick, updateSettings,
} from "../store";
import { palette } from "../theme";
import type { NetSample, OverviewLayout, HistoryPoint } from "../types";
import { fmtBytes, fmtMhz, fmtSpeed, fmtSpeedCompact, fmtUptime, pctColor } from "../utils";
import Seg from "./Seg.vue";
import TelemetryChart, { type ChartSeries } from "./charts/TelemetryChart.vue";
import Sparkline from "./common/Sparkline.vue";

const ranges = computed(() => [60, 600, 3600].map(value => ({ value, label: t(`ov.range.${value}`) })));
const range = ref(60);
const cards = ["gpu", "topProcs", "net", "disk", "temps", "sysinfo"] as const;
const layout = computed(() => settingsState.data.overview);
const visible = (key: typeof cards[number]) => !layout.value.hiddenCards.includes(key);
const popup = ref<HTMLElement>();
const customizing = ref(false);
const saving = ref(false);
const error = ref("");
const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

async function customize(key: typeof cards[number] | "compactCores", checked: boolean) {
  const hidden = new Set(layout.value.hiddenCards);
  let patch: Partial<OverviewLayout>;
  if (key === "compactCores") patch = { compactCores: checked };
  else {
    if (checked) hidden.delete(key);
    else hidden.add(key);
    patch = { hiddenCards: [...hidden] };
  }
  saving.value = true;
  error.value = "";
  try {
    await updateSettings({ overview: patch });
  } catch (e) {
    error.value = String(e);
  } finally {
    saving.value = false;
  }
}
function outside(event: Event) {
  if (!popup.value?.contains(event.target as Node)) customizing.value = false;
}
onMounted(() => document.addEventListener("pointerdown", outside));
onBeforeUnmount(() => document.removeEventListener("pointerdown", outside));

// 采样间隔可变，历史回填也可能已抽稀，时间范围须以时间戳计算。
const samples = computed(() => {
  void tick.value;
  const cutoff = (latest.value?.ts ?? 0) - range.value * 1000;
  return getHistorySince(cutoff);
});
const points = (read: (s: HistoryPoint) => number): [number, number][] =>
  samples.value.map(s => [s.ts, read(s)]);
const percent = (value: number) => `${Math.round(value)}%`;
const ratio = (value: number, total: number) => total > 0 ? 100 * value / total : 0;
const fill = (pct: number) => ({ transform: `scaleX(${Math.min(1, Math.max(0, pct / 100))})`, background: pctColor(pct) });
const cpuSeries = computed<ChartSeries[]>(() => [
  { name: "CPU", color: palette.value.blue, data: points(s => s.cpuTotal), area: true },
]);
const pulse = computed(() => samples.value.slice(-48).map(s => s.cpuTotal));
const memory = computed(() => latest.value ? ratio(latest.value.memUsed, latest.value.memTotal) : 0);
const gpus = computed(() => latest.value?.gpus ?? []);
const gpuIndex = computed(() => gpus.value[settingsState.data.selectedGpuIndex] ? settingsState.data.selectedGpuIndex : 0);
const gpu = computed(() => gpus.value[gpuIndex.value] ?? latest.value?.gpu);
const switchingGpu = ref(false);
async function switchGpu(index: number) {
  const device = gpus.value[index];
  if (!device || switchingGpu.value) return;
  switchingGpu.value = true;
  try {
    await updateSettings({ selectedGpuIndex: index });
    pushToast(t("ov.gpuSwitch"), { kind: "success", detail: device.name });
  } catch (e) {
    pushToast(t("ov.gpuSwitch"), { kind: "error", detail: String(e) });
  } finally {
    switchingGpu.value = false;
  }
}
// 切换时回看同一显卡的历史，避免把上一次选中的设备拼进曲线。
const gpuSeries = computed<ChartSeries[]>(() => {
  const data: [number, number][] = [];
  const index = gpuIndex.value, name = gpu.value?.name;
  for (const s of samples.value) {
    const device = s.gpus[index];
    if (device && device.name === name) data.push([s.ts, device.util]);
  }
  return [{ name: "GPU", color: palette.value.teal, area: true, data }];
});
const diskSeries = computed<ChartSeries[]>(() => [
  { name: t("ov.diskRead"), color: palette.value.orange, data: points(s => s.diskReadBps), area: true },
  { name: t("ov.diskWrite"), color: palette.value.pink, data: points(s => s.diskWriteBps), dashed: true },
]);
const physical = computed(() => latest.value?.diskSource === "pdh");
const volumes = computed(() => latest.value?.disks.map(d => ({
  ...d, used: ratio(d.total - d.free, d.total),
})) ?? []);

const adapter = ref("");
const nets = computed(() => latest.value?.nets ?? []);
watch(nets, list => {
  if (!list.some(n => n.name === adapter.value)) adapter.value = "";
});
const active = computed(() => nets.value.reduce<NetSample | null>((best, n) => {
  const speed = n.rxBps + n.txBps;
  if (!speed && !n.totalRx && !n.totalTx) return best;
  return !best || speed > best.rxBps + best.txBps ? n : best;
}, null));

function traffic(list: (HistoryPoint["nets"][number] & Partial<NetSample>)[], name = "") {
  let rx = 0, tx = 0, received = 0, sent = 0;
  for (const n of list) {
    if (name && name !== n.name) continue;
    rx += n.rxBps;
    tx += n.txBps;
    received += n.totalRx ?? 0;
    sent += n.totalTx ?? 0;
  }
  return { rx, tx, received, sent };
}
const allNet = computed(() => traffic(nets.value));
const selectedNet = computed(() => traffic(nets.value, adapter.value));
const netSeries = computed<ChartSeries[]>(() => {
  const down: [number, number][] = [], up: [number, number][] = [];
  for (const s of samples.value) {
    const { rx, tx } = traffic(s.nets, adapter.value);
    down.push([s.ts, rx]);
    up.push([s.ts, tx]);
  }
  return [
    { name: t("ov.netDown"), color: palette.value.green, data: down, area: true },
    { name: t("ov.netUp"), color: palette.value.blue, data: up },
  ];
});
const fans = computed(() => latest.value?.fans ?? []);
const fanDuration = (rpm: number) => Math.min(3, Math.max(.35, 2400 / Math.max(300, rpm))) + "s";
const sensorHint = computed(() => !latest.value?.temps.length && !fans.value.length && !latest.value?.battery);
const host = computed(() => visible("sysinfo") && staticInfo.value);
</script>

<template>
  <div class="page">
    <header class="toolbar">
      <h1>{{ t("ov.title") }}</h1>
      <span v-if="staticInfo" class="t-sub" :title="staticInfo.cpuBrand">{{ staticInfo.cpuBrand }}</span>
      <span v-if="staticInfo" class="t-sub mono count">{{ staticInfo.physicalCores }} {{ t("ov.cores", { n: staticInfo.logicalCores }) }}</span>
      <div class="t-right">
        <span class="live" :class="{ on: live }"><i />{{ t(live ? "ov.live" : "ov.connecting") }}</span>
        <Seg v-model="range" class="mono" :options="ranges" />
        <div ref="popup" class="popup" @keydown.esc="customizing = false">
          <button class="btn" :class="{ 'is-active': customizing }" :aria-expanded="customizing" @click="customizing = !customizing">
            <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.7">
              <rect x="1.5" y="2" width="13" height="12" rx="2" /><path d="M7 2v12m0-7h7" />
            </svg>
            {{ t("ov.customize") }}
          </button>
          <AnimatePresence>
            <motion.div v-if="customizing" key="layout" class="choices"
              :initial="{ opacity: 0, scale: .95, y: -5 }" :animate="{ opacity: 1, scale: 1, y: 0 }"
              :exit="{ opacity: 0, scale: .98, y: -3 }"
              :transition="reduceMotion ? { duration: 0 } : { type: 'spring', stiffness: 470, damping: 32 }">
              <label v-for="key in cards" :key="key">
                <input type="checkbox" :disabled="saving" :checked="visible(key)"
                  @change="customize(key, ($event.target as HTMLInputElement).checked)" />
                {{ t('ov.card.' + key) }}
              </label>
              <label>
                <input type="checkbox" :disabled="saving" :checked="layout.compactCores"
                  @change="customize('compactCores', ($event.target as HTMLInputElement).checked)" />
                {{ t("ov.compactCores") }}
              </label>
            </motion.div>
          </AnimatePresence>
        </div>
      </div>
    </header>
    <div class="page-body">
      <div v-if="error" class="err-banner" role="alert">{{ error }}<button class="btn" @click="error = ''">{{ t('common.close') }}</button></div>
      <div v-if="!latest" class="card empty">{{ t("ov.connecting") }}</div>
      <div v-else class="bento rise">
        <div class="card metrics">
          <div class="kpi">
            <div class="line">CPU <span class="mono">{{ fmtMhz(latest.cpuFreqMhz) }}</span></div>
            <div class="line">
              <strong class="mono" :style="{ color: pctColor(latest.cpuTotal) }">{{ latest.cpuTotal.toFixed(1) }}%</strong>
              <Sparkline class="pulse" :values="pulse" :width="90" :height="27" />
            </div>
            <div class="bar-track"><div class="bar-fill" :style="fill(latest.cpuTotal)" /></div>
          </div>
          <div class="kpi">
            <div class="line">{{ t("ov.mem") }} <span class="mono">{{ fmtBytes(latest.memUsed) }} / {{ fmtBytes(latest.memTotal) }}</span></div>
            <div class="line">
              <strong class="mono" :style="{ color: pctColor(memory) }">{{ memory.toFixed(1) }}%</strong>
              <span v-if="latest.swapTotal" class="commit">{{ t("ov.commit") }}<br><span class="mono">{{ fmtBytes(latest.swapUsed) }} / {{ fmtBytes(latest.swapTotal) }}</span></span>
            </div>
            <div class="bar-track"><div class="bar-fill" :style="fill(memory)" /></div>
          </div>
          <button class="kpi" @click="goPage('netstat')">
            <span class="line">{{ t("ov.net") }} ↗ <span class="clip" :title="active?.name">{{ active?.name || t("ov.noAdapter") }}</span></span>
            <strong class="mono rate"><span class="down">↓</span> {{ fmtSpeed(allNet.rx) }}</strong>
            <span class="mono"><span class="up">↑</span> {{ fmtSpeed(allNet.tx) }}</span>
          </button>
          <button class="kpi" @click="drillToProcess({ sortBy: 'disk' })">
            <span class="line">{{ t("ov.disk") }} ↗
              <span class="badge mono" :title="t('ov.diskActive')" v-if="physical">PDH · {{ percent(latest.diskActivePct) }}</span>
              <span v-else class="badge">{{ t("ov.diskProc") }}</span>
            </span>
            <strong class="mono rate"><span class="read">R</span> {{ fmtSpeed(latest.diskReadBps) }}</strong>
            <span class="mono"><span :style="{ color: palette.pink }">W</span> {{ fmtSpeed(latest.diskWriteBps) }}</span>
          </button>
        </div>

        <section class="card processor">
          <h2>CPU <span class="t-sub">{{ t("ov.cpuBrand") }}</span><b class="mono">{{ latest.cpuTotal.toFixed(1) }}%</b></h2>
          <TelemetryChart :series="cpuSeries" :revision="tick" :y-max="100" :height="150" :fmt="percent" />
          <div class="cores mono" :style="{ '--columns': Math.min(8, latest.cpuCores.length || 1) }" :class="{ compact: layout.compactCores }">
            <div v-for="(value, index) in latest.cpuCores" :key="index" :title="`CPU ${index} · ${value.toFixed(1)}%`">
              <div v-if="!layout.compactCores" class="line"><span>{{ index }}</span>{{ percent(value) }}</div>
              <div class="bar-track"><div class="bar-fill" :style="fill(value)" /></div>
            </div>
          </div>
        </section>

        <section v-if="visible('gpu')" class="card graphics">
          <h2>GPU <span v-if="gpu" class="badge mono">{{ gpu.source.toUpperCase() }}</span>
            <label v-if="gpus.length > 1" class="gpu-picker mono" :title="t('ov.gpuSwitch')">
              #{{ gpuIndex }} ▾
              <select :value="gpuIndex" :aria-label="t('ov.gpuSwitch')" :disabled="switchingGpu"
                @change="switchGpu(Number(($event.target as HTMLSelectElement).value))">
                <option v-for="(device, idx) in gpus" :key="idx" :value="idx">#{{ idx }} · {{ device.name }}</option>
              </select>
            </label>
            <b v-if="gpu" class="mono">{{ gpu.util.toFixed(1) }}%</b>
          </h2>
          <template v-if="gpu">
            <div :key="gpuIndex" class="clip device" :title="gpu.name">{{ gpu.name }}</div>
            <TelemetryChart :series="gpuSeries" :revision="tick" :y-max="100" :height="127" :fmt="percent" />
            <div v-if="gpu.memTotal > 0" class="volume">
              <div class="line">{{ t("ov.vram") }}<span class="mono">{{ fmtBytes(gpu.memUsed) }} / {{ fmtBytes(gpu.memTotal) }}</span></div>
              <div class="bar-track"><div class="bar-fill" :style="fill(ratio(gpu.memUsed, gpu.memTotal))" /></div>
            </div>
            <div v-if="gpu.temp || gpu.powerWatts || gpu.fanPct != null" class="thermal">
              <span v-if="gpu.temp">{{ t("ov.temp") }} <b class="mono">{{ gpu.temp }}°C</b></span>
              <span v-if="gpu.powerWatts">{{ t("ov.power") }} <b class="mono">{{ gpu.powerWatts.toFixed(1) }} W</b></span>
              <span v-if="gpu.fanPct != null">{{ t("ov.fan") }} <b class="mono">{{ percent(gpu.fanPct) }}</b></span>
            </div>
          </template>
          <div v-else class="empty">
            <svg viewBox="0 0 40 32" width="40" fill="none" stroke="currentColor" stroke-width="1.7">
              <rect x="4" y="4" width="33" height="21" rx="3"/><circle cx="16" cy="14" r="6"/><path d="M25 11h8m-8 6h8M11 28h16"/>
            </svg>
            {{ i18n.locale === 'en' ? 'GPU telemetry unavailable' : '暂未获取到显卡数据' }}
          </div>
        </section>

        <section v-if="visible('topProcs')" class="card hotspots">
          <h2>{{ t("ov.topProcs") }}<button class="btn sm ghost" @click="goPage('process')">{{ t("ov.viewAllProcs") }} →</button></h2>
          <div class="hotspots-body">
            <table>
              <thead>
                <tr><th>{{ t("proc.col.name") }}</th><th>CPU</th><th>{{ t("ov.mem") }}</th><th>{{ t("ov.disk") }}</th><th>{{ t("ov.net") }}</th></tr>
              </thead>
              <tbody>
                <tr v-for="p in latest.topProcs.slice(0, 5)" :key="p.pid" class="mono" tabindex="0"
                  @click="drillToProcess({ pid: p.pid })" @keydown.enter="drillToProcess({ pid: p.pid })">
                  <td :title="`${p.name} · PID ${p.pid}`">{{ p.display || p.name }}</td>
                  <td :style="{ color: pctColor(p.cpu) }">{{ p.cpu.toFixed(1) }}%</td>
                  <td>{{ fmtBytes(p.mem) }}</td>
                  <td :title="fmtSpeed(p.diskBps)">{{ fmtSpeedCompact(p.diskBps) }}</td>
                  <td :title="fmtSpeed(p.netBps)">{{ fmtSpeedCompact(p.netBps) }}</td>
                </tr>
              </tbody>
            </table>
            <div v-if="!latest.topProcs.length" class="empty">{{ t("common.none") }}</div>
          </div>
        </section>

        <section v-if="host || visible('temps')" class="card system" :class="{ minimal: !host && sensorHint }">
          <template v-if="host">
            <h2>{{ t("ov.sysinfo") }}<span class="badge" :class="{ accent: host.isAdmin }">{{ t(host.isAdmin ? 'common.admin' : 'common.standard') }}</span></h2>
            <dl>
              <dt>{{ t("ov.hostname") }}</dt><dd class="clip" :title="host.hostName">{{ host.hostName }}</dd>
              <dt>{{ t("ov.os") }}</dt><dd class="clip" :title="host.os">{{ host.os }}</dd>
              <dt>{{ t("ov.kernel") }}</dt><dd class="clip mono" :title="host.kernel">{{ host.kernel }}</dd>
              <dt>CPU</dt><dd class="clip" :title="host.cpuBrand">{{ host.cpuBrand }}</dd>
              <dt>{{ t("common.uptime") }}</dt><dd class="mono">{{ fmtUptime(latest.uptimeSecs) }}</dd>
              <dt>{{ t("ov.procs") }}</dt><dd class="mono">{{ latest.procCount }}</dd>
            </dl>
          </template>
          <template v-if="visible('temps')">
            <div v-if="latest.sensorSource === 'hwinfo' || latest.cpuPowerWatts != null" class="line power">
              <span v-if="latest.sensorSource === 'hwinfo'" class="badge green" :title="t('ov.sensorHwinfo')">HWiNFO</span>
              <template v-if="latest.cpuPowerWatts != null">
                <span>{{ t("ov.cpuPower") }}</span><b class="mono">{{ latest.cpuPowerWatts.toFixed(1) }} W</b>
              </template>
            </div>
            <div v-if="latest.battery" class="line battery">
              {{ t("ov.battery") }} · {{ t(latest.battery.acOnline ? 'ov.ac' : 'ov.onBattery') }}
              <b class="mono">{{ percent(latest.battery.percent) }}</b>
            </div>
            <div v-if="latest.temps.length" class="sensors" :aria-label="t('ov.temps')">
              <div v-for="(sensor, index) in latest.temps" :key="index" class="line">
                <span class="clip" :title="sensor.label">{{ sensor.label }}</span><b class="mono">{{ sensor.celsius.toFixed(1) }}°C</b>
              </div>
            </div>
            <div v-if="fans.length" class="sensors fans" :aria-label="t('ov.fans')">
              <div v-for="(fan, index) in fans" :key="index" class="fan">
                <svg class="spin-fan" width="22" height="22" viewBox="0 0 24 24" aria-hidden="true"
                  :style="{ '--fan-dur': fanDuration(fan.rpm), animationPlayState: fan.rpm > 0 ? 'running' : 'paused' }">
                  <path v-for="n in 5" :key="n" :transform="`rotate(${72*n} 12 12)`" d="M11 9C8 4 12 1 16 2Q20 4 16 6L13 9Z"/>
                  <circle cx="12" cy="12" r="2.4"/>
                </svg>
                <span class="clip" :title="fan.label">{{ fan.label }}</span>
                <b class="mono">{{ fan.rpm }} RPM</b>
              </div>
            </div>
            <div v-if="sensorHint" class="t-sub hint" :title="t('ov.sensorHint')">{{ t("ov.sensorHint") }}</div>
          </template>
        </section>

        <section v-if="visible('net')" class="card io network">
          <h2>{{ t("ov.card.net") }}<span class="t-sub" :title="adapter">{{ adapter || t("common.all") }}</span></h2>
          <TelemetryChart :series="netSeries" :revision="tick" :height="132" :fmt="fmtSpeedCompact" />
          <div class="line totals">
            <span>{{ t("hist.traffic") }}</span>
            <b class="mono down">↓ {{ fmtBytes(selectedNet.received) }}</b>
            <b class="mono up">↑ {{ fmtBytes(selectedNet.sent) }}</b>
          </div>
          <div v-if="nets.length" class="adapters">
            <button v-for="n in [{ name: '', rxBps: allNet.rx, txBps: allNet.tx }, ...nets]" :key="n.name"
              :aria-pressed="adapter === n.name" @click="adapter = n.name">
              <span class="clip" :title="n.name">{{ n.name || t("common.all") }}</span>
              <span class="mono">↓ {{ fmtSpeed(n.rxBps) }}</span><span class="mono">↑ {{ fmtSpeed(n.txBps) }}</span>
            </button>
          </div>
          <div v-else class="empty">{{ t("ov.noAdapter") }}</div>
        </section>

        <section v-if="visible('disk')" class="card io disk">
          <h2>{{ t("ov.card.disk") }}<span class="badge">{{ t(physical ? "ov.diskPdh" : "ov.diskProc") }}</span></h2>
          <TelemetryChart :series="diskSeries" :revision="tick" :height="132" :fmt="fmtSpeedCompact" />
          <div v-if="physical" class="line totals">{{ t("ov.diskActive") }}<b class="mono">{{ latest.diskActivePct.toFixed(1) }}%</b></div>
          <div class="volumes">
            <div v-for="d in volumes" :key="d.mount" class="volume">
              <div class="line">
                <b class="mono clip" :title="d.mount">{{ d.mount }}</b><span class="clip">{{ d.fs }} · {{ d.kind }}</span>
                <span class="space">{{ t('ov.memAvail') }} <span class="mono">{{ fmtBytes(d.free) }} / {{ fmtBytes(d.total) }}</span></span>
              </div>
              <div class="bar-track" :title="percent(d.used)"><div class="bar-fill" :style="fill(d.used)" /></div>
              <div v-if="d.diskInstance || d.readBps > 0 || d.writeBps > 0 || d.activePct > 0"
                class="disk-io mono" :title="[d.diskInstance, t('ov.diskActive') + ' ' + percent(d.activePct)].filter(Boolean).join(' · ')">
                <span class="read">R {{ fmtSpeedCompact(d.readBps) }}</span> ·
                <span class="up">W {{ fmtSpeedCompact(d.writeBps) }}</span>
                <div class="activity" :class="{ 'pulse-dot': d.activePct > 60 }" :style="{ color: pctColor(d.activePct) }">
                  <div class="bar-fill" :style="fill(d.activePct)" />
                </div>
                {{ percent(d.activePct) }}
              </div>
            </div>
          </div>
        </section>
      </div>
    </div>
  </div>
</template>

<style scoped>
.count { flex: none; }
.live, .line, h2, .thermal {
  display: flex;
  align-items: center;
  gap: 7px;
}
.live { font-size: 11px; color: var(--text-2); }
.live i { width: 6px; height: 6px; background: currentColor; border-radius: 50%; }
.live.on { color: var(--green); }
@media (prefers-reduced-motion: no-preference) {
  .on i { animation: breathe calc(5 * var(--t-slow)) var(--ease) infinite; }
}
@keyframes breathe {
  50% { opacity: .5; transform: scale(.8); }
}
.popup { position: relative; }
.choices {
  transform-origin: top right;
  position: absolute;
  right: 0;
  top: calc(100% + 7px);
  width: 195px;
  padding: 5px;
  border-radius: 8px;
  border: 1px solid var(--line-strong);
  background: var(--bg-elevated);
  box-shadow: 0 10px 26px color-mix(in srgb, var(--text-1) 10%, transparent);
}
.choices label {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px;
  border-radius: 4px;
  font-size: 12px;
}
.choices label { cursor: pointer; }
.choices input { accent-color: var(--accent); }
.choices label:last-child { border-top: 1px solid var(--line); }
.choices label:hover, tbody tr:hover, .adapters button:hover, button.kpi:hover { background: var(--bg-hover); }
.hotspots-body { min-height: 196px; height: 196px; }
.hotspots thead tr { height: 31px; }
.hotspots tbody tr { height: 33px; }
.hotspots td, .hotspots th { padding-block: 0; }
.hotspots td, .kpi strong, .cores .line { transition: transform var(--t-med) var(--ease); }
.hotspots tr:is(:hover, :focus-visible) td:first-child { color: var(--accent); transform: translateX(3px); }
.bento {
  display: grid;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  gap: var(--gap);
}
/* 每组独立配对，单卡默认占满整行。 */
.bento > * { grid-column: span 12; }
.processor:has(+ .graphics) { grid-column: span 8; }
.processor + .graphics { grid-column: span 4; }
.hotspots:has(+ .system) { grid-column: span 7; }
.hotspots + .system { grid-column: span 5; }
.network:has(+ .disk), .network + .disk { grid-column: span 6; }
.metrics {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  padding: 0;
  overflow: hidden;
}
.kpi {
  font: inherit;
  text-align: left;
  border: none;
  background: transparent;
  padding: 12px clamp(10px, 1.15vw, 20px);
  display: flex;
  flex-direction: column;
  align-items: stretch;
  justify-content: space-between;
  gap: 7px;
  min-width: 0;
  white-space: nowrap;
  font-size: 11.5px;
  color: var(--text-2);
}
.kpi + .kpi { border-left: 1px solid var(--line); }
button.kpi:hover { color: var(--accent); }
.kpi > .line:first-child { min-height: 20px; }
.kpi > .line:nth-child(2) { min-height: 32px; }
button.kpi { cursor: pointer; }
.kpi strong { color: var(--text-1); font-size: clamp(21px, 2vw, 30px); letter-spacing: -.6px; }
.kpi .rate { font-size: clamp(17px, 1.6vw, 24px); }
.commit { font-size: 10px; text-align: right; }
.pulse { max-width: 48%; }
.line { justify-content: space-between; font-size: 11.5px; }
.line > span { color: var(--text-2); font-size: 11px; }
.line > .clip { min-width: 0; }
.line > .space { margin-left: auto; white-space: nowrap; }
.read { color: var(--orange); }
.down { color: var(--green); }
.up { color: var(--accent); }
h2 { min-height: var(--ctrl-h-sm); font-size: var(--title-card); margin: 0 0 8px; font-weight: 600; }
h2 span { font-weight: 400; }
h2 b, h2 button, .system h2 span, .io h2 span { margin-left: auto; }
h2 b { font-size: 16px; }
.cores {
  display: grid;
  grid-template-columns: repeat(var(--columns), minmax(0, 1fr));
  gap: 8px;
  margin-top: 13px;
  max-height: 119px;
  overflow-y: auto;
}
.cores .line { gap: 2px; }
.cores .line, .cores span { font-size: 10px; margin-bottom: 1px; }
.compact { grid-template-columns: repeat(auto-fit, minmax(30px, 1fr)); gap: 5px; }
.compact .bar-track { height: 9px; }
.graphics { display: flex; flex-direction: column; }
.gpu-picker {
  position: relative;
  border-radius: 12px;
  font-size: 11px;
  padding: 2px 8px;
  background: var(--accent-soft);
  color: var(--accent);
  border: 1px solid transparent;
}
.gpu-picker:is(:hover, :focus-within) { border-color: var(--accent); }
.gpu-picker select { position: absolute; inset: 0; width: 100%; opacity: 0; cursor: pointer; }
@media (prefers-reduced-motion: no-preference) {
  .device { animation: switch-device var(--t-med) var(--ease); }
}
@keyframes switch-device { from { opacity: 0; transform: translateX(5px); } }
.device { margin-bottom: 5px; font-size: 12px; color: var(--text-2); }
.thermal { flex-wrap: wrap; justify-content: space-between; margin-top: auto; padding-top: 13px; color: var(--text-2); font-size: 11px; }
.thermal b, .sensors b { color: var(--text-1); }
.empty {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-direction: column;
  gap: 12px;
  color: var(--text-2);
  font-size: 12px;
  min-height: 90px;
}
.empty svg { color: var(--text-3); }
table { table-layout: fixed; width: 100%; border-spacing: 0; font-size: 11.5px; }
th, td, .clip { white-space: nowrap; text-overflow: ellipsis; overflow: hidden; }
th, td { text-align: right; padding: 7px 4px; border-bottom: 1px solid var(--line); }
th { width: 17%; font-size: 11px; font-weight: 500; color: var(--text-2); background: var(--bg-panel); position: sticky; top: 0; z-index: 1; }
th:first-child, td:first-child { width: 32%; text-align: left; font-family: var(--font-ui); }
tbody tr { cursor: pointer; }
tbody tr:last-child td { border-bottom: 0; }
dl {
  margin: 13px 0 0;
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 10px 12px;
  font-size: 12px;
}
dt { color: var(--text-2); }
dd { margin: 0; text-align: right; }
.battery, .sensors { margin-top: 12px; }
.sensors { display: grid; grid-template-columns: repeat(auto-fit, minmax(140px, 1fr)); gap: 8px 15px; max-height: 100px; overflow-y: auto; }
.system.minimal { align-self: flex-start; padding-block: 8px; }
dl + .power, .system > * + .hint { margin-top: 11px; }
.power .badge.green { color: var(--green); }
.power b { white-space: nowrap; }
.hint { white-space: normal; line-height: 1.5; }
.fans { gap: 6px; grid-template-columns: repeat(auto-fit, minmax(125px, 1fr)); }
.fan {
  display: grid;
  grid-template-columns: 22px minmax(0, 1fr);
  gap: 2px 9px;
  padding: 6px 8px;
  border-radius: 6px;
  background: var(--bg-inset);
  color: var(--text-2);
  font-size: 11px;
}
.fan svg { grid-row: span 2; align-self: center; fill: var(--teal); }
.disk-io { display: flex; align-items: center; gap: 6px; margin-top: 5px; font-size: 10.5px; color: var(--text-2); }
.activity { width: 44px; height: 4px; background: var(--line); margin-left: auto; border-radius: 4px; }
.totals { padding: 12px 0 8px; border-bottom: 1px solid var(--line); }
.totals b:first-of-type { margin-left: auto; }
.volumes, .adapters { max-height: 138px; overflow-y: auto; }
.adapters { margin-top: 6px; }
.adapters button {
  width: 100%;
  text-align: left;
  display: grid;
  grid-template-columns: minmax(0,1fr) 100px 100px;
  padding: 6px 7px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--text-2);
  font-size: 11.5px;
  font-family: inherit;
}
.adapters .mono { text-align: right; }
.adapters button[aria-pressed="true"] { color: var(--accent); background: var(--accent-soft); }
.volume { margin-top: 10px; }
.volume .bar-track { margin-top: 6px; }
@media (prefers-reduced-motion: reduce) {
  .kpi:hover, .hotspots tr:is(:hover, :focus-visible) td:first-child { transform: none; }
}
@media (max-width: 1130px) {
  .kpi { padding: 10px; }
  .kpi .commit { font-size: 9px; }
  .hotspots .mono { font-size: 11px; }
  .hotspots th:first-child { width: 27%; }
  .hotspots th:nth-child(2) { width: 13%; }
  .hotspots th:nth-child(n+3) { width: 20%; }
  .kpi .line > span { font-size: 10px; }
  td, th { padding-inline: 2px; }
  .line { gap: 4px; }
}
</style>
