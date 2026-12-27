<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import type { AlertEntry, HistorySummary, MinuteStat, SpikeSnapshot } from "../types";
import { i18n, t } from "../i18n";
import { drillToProcess } from "../store/navigation";
import { pushToast } from "../store/toast";
import { palette } from "../theme";
import { fmtBytes, fmtClock, fmtDateTime, fmtSpeed, fmtSpeedCompact, pctColor } from "../utils";
import TelemetryChart, { type ChartMarker, type ChartSeries } from "./charts/TelemetryChart.vue";
import DangerDialog from "./common/DangerDialog.vue";
import Seg from "./Seg.vue";
import TrafficCard from "./TrafficCard.vue";

const zh = computed(() => i18n.locale === "zh");
const days = { "24h": 1, "7d": 7, "14d": 14 };
type Range = keyof typeof days;
const range = ref<Range>("24h");
const options = computed(() => (Object.keys(days) as Range[]).map(value => ({
  value, label: t("hist.range." + value),
})));
const stats = shallowRef<MinuteStat[]>([]);
const summary = shallowRef<HistorySummary>();
const spikes = shallowRef<SpikeSnapshot[]>([]);
const alerts = shallowRef<AlertEntry[]>([]);
const selectedTs = ref<number>();
const selected = computed(() => spikes.value.find(s => s.ts === selectedTs.value));
const loading = ref(false);
const error = ref("");
const reportFormats = [
  { format: "html", label: "hist.exportReportHtml" },
  { format: "md", label: "hist.exportReportMd" },
] as const;
type ExportFormat = "csv" | "html" | "md";
const exporting = ref<ExportFormat>();
const clearing = ref(false);
const clearDialog = ref(false);
const spikesOpen = ref(true);
const alertsOpen = ref(true);
const panel = ref<HTMLElement>();
const limit = 50;
const spikePage = ref(0);
const visibleSpikes = computed(() => spikes.value.slice(spikePage.value * limit, (spikePage.value + 1) * limit));
let request = 0;
let logRevision = 0;
let timer: number;

function bounds() {
  const endMs = Date.now();
  return { startMs: endMs - days[range.value] * 86_400_000, endMs };
}

async function refresh() {
  if (document.hidden) return;
  const id = ++request;
  const revision = logRevision;
  const windowMs = bounds();
  loading.value = true;
  try {
    const [points, totals, events, log] = await Promise.all([
      invoke<MinuteStat[]>("get_history_range", windowMs),
      invoke<HistorySummary>("get_history_summary", { startMs: windowMs.startMs }),
      invoke<SpikeSnapshot[]>("get_spike_snapshots", windowMs),
      invoke<AlertEntry[]>("get_alert_log", { limit: 200 }),
    ]);
    if (id !== request) return;
    stats.value = points;
    summary.value = totals;
    spikes.value = events;
    spikePage.value = Math.min(spikePage.value, Math.max(0, Math.ceil(events.length / limit) - 1));
    if (logRevision === revision) alerts.value = log;
    if (!selected.value) selectedTs.value = undefined;
  } catch (e) {
    if (id === request) error.value = String(e);
  } finally {
    if (id === request) loading.value = false;
  }
}

watch(range, () => {
  stats.value = [];
  summary.value = undefined;
  spikes.value = [];
  selectedTs.value = undefined;
  spikePage.value = 0;
  error.value = "";
  void refresh();
});
onMounted(() => {
  void refresh();
  timer = window.setInterval(refresh, 60_000);
  document.addEventListener("visibilitychange", refresh);
});
onBeforeUnmount(() => {
  request++;
  window.clearInterval(timer);
  document.removeEventListener("visibilitychange", refresh);
});

async function exportFile(format: ExportFormat) {
  if (exporting.value) return;
  exporting.value = format;
  const windowMs = bounds();
  const date = new Date().toLocaleDateString("sv-SE");
  try {
    const path = await save({
      title: t(format === "csv" ? "hist.export" : format === "html" ? "cmd.exportHtml" : "cmd.exportMd"),
      defaultPath: format === "csv" ? `Pulse_${range.value}_${date}.csv` : `pulse-report-${date}.${format}`,
      filters: [{ name: format === "md" ? "Markdown" : format.toUpperCase(), extensions: [format] }],
    });
    if (!path) return;
    if (format === "csv") {
      const n = await invoke<number>("export_history_csv", { path, ...windowMs });
      pushToast(t("hist.exported", { n }), { kind: "success", detail: path });
    } else {
      await invoke("export_diagnostic_report", { path, format });
      pushToast(t("hist.reportSaved"), { kind: "success", detail: path });
    }
  } catch (e) {
    pushToast(String(e), { kind: "error" });
  } finally {
    exporting.value = undefined;
  }
}
async function clearLog() {
  clearing.value = true;
  try {
    await invoke("clear_alert_log");
    logRevision++;
    alerts.value = [];
  } catch (e) {
    error.value = String(e);
  } finally {
    clearing.value = false;
    clearDialog.value = false;
  }
}

const percent = (value: number) => value.toFixed(1) + "%";
const kpis = computed(() => {
  const s = summary.value;
  return (["avgCpu", "maxCpu", "avgMem", "maxMem"] as const).map(key => ({
    label: t("hist." + key),
    value: s?.minutes ? percent(s[key]) : "—",
    color: s?.minutes ? pctColor(s[key]) : undefined,
  }));
});

function line(field: keyof MinuteStat, name: string, color: string): ChartSeries {
  const data: [number, number][] = [];
  for (const point of stats.value) {
    const value = point[field];
    if (value != null) data.push([point.ts, value]);
  }
  // 最后一个分钟均值覆盖至该分钟结束，也让首条样本可见。
  const last = data[data.length - 1];
  if (last) data.push([last[0] + 59_999, last[1]]);
  return { name, color, data, area: true };
}
const utilization = computed(() => [
  line("cpuAvg", t("hist.avgCpu"), palette.value.accent),
  line("memAvg", t("hist.avgMem"), palette.value.green),
]);
const disk = computed(() => [
  line("diskRAvg", t("ov.diskRead"), palette.value.accent),
  line("diskWAvg", t("ov.diskWrite"), palette.value.orange),
]);
const network = computed(() => [
  line("netRxAvg", t("ov.netDown"), palette.value.green),
  line("netTxAvg", t("ov.netUp"), palette.value.accent),
]);
const gpu = computed(() => [
  line("gpuAvg", zh.value ? "GPU 均值" : "Avg GPU", palette.value.teal),
  { ...line("gpuMax", zh.value ? "GPU 峰值" : "Peak GPU", palette.value.orange), dashed: true, area: false },
]);

function time(ts: number) {
  return new Date(ts).getFullYear() + "-" + fmtDateTime(ts).slice(0, 5) + " " + fmtClock(ts);
}
function kindLabel(kind: string) {
  if (kind === "gpu_temp") return t("w.item.temp");
  if (!["cpu", "mem", "disk", "net", "alert"].includes(kind)) return kind;
  return t("hist.spikeKind." + kind);
}
function danger(kind: string) { return kind === "cpu" || kind === "alert"; }

const markers = computed<ChartMarker[]>(() => {
  if (!stats.value.length) return [];
  const start = stats.value[0].ts;
  const end = stats.value[stats.value.length - 1].ts + 59_999;
  return spikes.value.map(s => ({
    // 正在采集的分钟尚未入库，暂贴在趋势图边缘，快照始终用真实时间。
    ts: Math.max(start, Math.min(s.ts, end)),
    value: s.kind === "cpu" || s.kind === "mem" ? s.value : undefined,
    label: fmtClock(s.ts) + " · " + s.summary,
    color: danger(s.kind) ? palette.value.red : palette.value.orange,
    payload: s.ts,
  }));
});
async function select(ts: number) {
  const index = spikes.value.findIndex(s => s.ts === ts);
  if (index < 0) return;
  const alreadyOpen = !!selected.value;
  spikesOpen.value = true;
  selectedTs.value = ts;
  spikePage.value = Math.floor(index / limit);
  await nextTick();
  document.getElementById("event-" + ts)?.scrollIntoView({ block: "nearest" });
  if (alreadyOpen) revealPanel();
}
function revealPanel() {
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  panel.value?.scrollIntoView({ block: "nearest", behavior: reduced ? "auto" : "smooth" });
}
function onMarker(marker: ChartMarker) {
  if (typeof marker.payload === "number") void select(marker.payload);
}
</script>

<template>
  <div class="page">
    <header class="toolbar">
      <h1>{{ t("hist.title") }}</h1>
      <div class="t-right">
        <Seg v-model="range" class="mono" :options="options" />
        <button class="btn" :disabled="loading" @click="refresh">{{ t("common.refresh") }}</button>
        <button class="btn subtle" :disabled="!!exporting" :aria-busy="exporting === 'csv'" @click="exportFile('csv')">
          {{ t("hist.export") }}
        </button>
        <div class="report-actions">
          <button v-for="item in reportFormats" :key="item.format" class="btn subtle"
            :disabled="!!exporting" :aria-busy="exporting === item.format" @click="exportFile(item.format)">
            {{ t(item.label) }}
          </button>
        </div>
      </div>
    </header>
    <div class="page-body rise">
      <div v-if="error" class="err-banner" role="alert">
        {{ error }} <button class="btn" @click="error = ''">{{ t("common.close") }}</button>
      </div>
      <div class="kpis">
        <div v-for="k in kpis" :key="k.label" class="card">
          <span>{{ k.label }}</span>
          <b class="mono" :style="{ color: k.color }">{{ k.value }}</b>
        </div>
        <div class="card">
          <span>{{ t("hist.traffic") }}</span>
          <div v-if="summary" class="totals mono">
            <span>↓ {{ fmtBytes(summary.rxTotal) }}</span>
            <span>↑ {{ fmtBytes(summary.txTotal) }}</span>
          </div>
          <b v-else>—</b>
        </div>
        <div class="card">
          <span>{{ t("hist.samples") }}</span>
          <b class="mono">{{ summary ? t("hist.minutes", { n: summary.minutes }) : "—" }}</b>
          <div class="bar-track">
            <div class="bar-fill" :style="{ transform: `scaleX(${Math.min(1, (summary?.minutes ?? 0) / (days[range] * 1440))})` }"></div>
          </div>
        </div>
      </div>

      <section class="card">
        <h2>{{ t("hist.cpuMem") }}</h2>
        <TelemetryChart v-if="stats.length" :series="utilization" :height="182" :y-max="100"
          time-mode="datetime" :fmt="percent" :markers="markers" @select-marker="onMarker" />
        <p v-else class="empty">{{ loading ? "…" : t("hist.noData") }}</p>
      </section>

      <template v-if="stats.length">
        <section class="card twin">
          <h2>{{ t("proc.col.disk") }}</h2>
          <TelemetryChart :series="disk" time-mode="datetime" :fmt="fmtSpeedCompact" />
        </section>
        <section class="card twin">
          <h2>{{ t("ov.card.net") }}</h2>
          <TelemetryChart :series="network" time-mode="datetime" :fmt="fmtSpeedCompact" />
        </section>
        <section v-if="gpu[0].data.length" class="card">
          <h2>{{ t("ov.gpu") }}</h2>
          <TelemetryChart :series="gpu" :y-max="100" time-mode="datetime" :fmt="percent" />
        </section>
        <TrafficCard :stats="stats" :mode="range" />
      </template>

      <section class="card">
        <div class="head">
          <h2>
            <button class="btn ghost sm fold" :aria-expanded="spikesOpen" @click="spikesOpen = !spikesOpen">
              <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true">
                <path d="m3 6 5 5 5-5" />
              </svg>
              {{ t("hist.spikes") }}
            </button>
          </h2>
          <span class="badge mono">{{ spikes.length }}</span>
          <span v-if="spikes.length" class="t-sub">{{ t("hist.spikeHint") }}</span>
          <div v-if="spikesOpen && spikes.length > limit" class="t-right mono">
            <button class="btn sm icon-only" :disabled="!spikePage" @click="spikePage--">‹</button>
            {{ spikePage + 1 }} / {{ Math.ceil(spikes.length / limit) }}
            <button class="btn sm icon-only" :disabled="(spikePage + 1) * limit >= spikes.length" @click="spikePage++">›</button>
          </div>
        </div>
        <Transition name="expand">
          <div v-show="spikesOpen">
            <div v-if="spikes.length" class="events">
              <button v-for="s in visibleSpikes" :id="'event-' + s.ts" :key="s.ts" class="event"
                :aria-pressed="s.ts === selectedTs" @click="select(s.ts)">
                <time class="mono">{{ time(s.ts) }}</time>
                <span class="badge" :class="danger(s.kind) ? 'red' : 'orange'">{{ kindLabel(s.kind) }}</span>
                <span class="summary mono" :title="s.summary">{{ s.summary }}</span>
                <span>{{ s.ts === selectedTs ? "●" : "›" }}</span>
              </button>
            </div>
            <p v-else class="empty">{{ loading ? "…" : t("hist.noSpikes") }}</p>

            <Transition name="expand" @after-enter="revealPanel">
              <div v-if="selected" ref="panel" class="snapshot-wrap" aria-live="polite">
                <div class="snapshot-clip">
                  <div :key="selected.ts" class="snapshot">
                    <div class="head">
                      <h2>{{ zh ? "尖峰归因快照" : "Spike snapshot" }} · <span class="mono">Top 5</span></h2>
                      <span class="badge accent">{{ kindLabel(selected.kind) }}</span>
                      <time class="mono">{{ time(selected.ts) }}</time>
                      <button class="btn sm ghost t-right" @click="selectedTs = undefined">{{ t("common.close") }}</button>
                    </div>
                    <p class="mono selectable">{{ selected.summary }}</p>
                    <div class="table-card">
                      <table>
                        <thead><tr>
                          <th>{{ t("proc.col.name") }}</th>
                          <th style="width: 11%">PID</th>
                          <th style="width: 12%">CPU</th>
                          <th style="width: 15%">{{ t("ov.mem") }}</th>
                          <th style="width: 17%">{{ t("proc.col.disk") }}</th>
                          <th style="width: 17%">{{ t("ov.net") }}</th>
                        </tr></thead>
                        <tbody>
                          <tr v-for="p in selected.topProcs.slice(0, 5)" :key="p.pid" class="mono"
                            :title="t('net.jumpProc') + ' · ' + p.name" @click="drillToProcess({ pid: p.pid })">
                            <td>
                              <button class="inspect" :aria-label="t('net.jumpProc') + ' · ' + p.name + ' · PID ' + p.pid">
                                <span>{{ p.name }}</span><span aria-hidden="true">↗</span>
                              </button>
                            </td>
                            <td>{{ p.pid }}</td>
                            <td :style="{ color: pctColor(p.cpu) }">{{ percent(p.cpu) }}</td>
                            <td>{{ fmtBytes(p.mem) }}</td>
                            <td>{{ fmtSpeed(p.diskBps) }}</td>
                            <td>{{ fmtSpeed(p.netBps) }}</td>
                          </tr>
                        </tbody>
                      </table>
                      <p v-if="!selected.topProcs.length" class="empty">{{ t("common.none") }}</p>
                    </div>
                  </div>
                </div>
              </div>
            </Transition>
          </div>
        </Transition>
      </section>

      <section class="card">
        <div class="head">
          <h2>
            <button class="btn ghost sm fold" :aria-expanded="alertsOpen" @click="alertsOpen = !alertsOpen">
              <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true">
                <path d="m3 6 5 5 5-5" />
              </svg>
              {{ t("hist.alerts") }}
            </button>
          </h2>
          <span class="t-sub mono">{{ zh ? "最近 200 条 · 全部时段" : "Last 200 · All periods" }}</span>
          <button class="btn sm danger t-right" :disabled="!alerts.length || clearing" @click="clearDialog = true">
            {{ t("common.clear") }}
          </button>
        </div>
        <Transition name="expand">
          <div v-show="alertsOpen">
            <div v-if="alerts.length" class="events">
              <div v-for="entry in alerts" :key="entry.ts" class="event">
                <time class="mono">{{ time(entry.ts) }}</time>
                <span class="badge orange">{{ entry.rule }}</span>
                <span class="summary selectable mono" :title="entry.message">{{ entry.message }}</span>
              </div>
            </div>
            <p v-else class="empty">{{ t("hist.noAlerts") }}</p>
          </div>
        </Transition>
      </section>
    </div>
    <DangerDialog v-if="clearDialog" :title="t('hist.alerts')" :confirm-label="t('common.clear')"
      :busy="clearing" @cancel="clearDialog = false" @confirm="clearLog">
      {{ zh ? "清空全部时段的告警日志？此操作无法撤销。" : "Clear all alert logs? This cannot be undone." }}
    </DangerDialog>
  </div>
</template>

<style scoped>
.toolbar .t-right { gap: 7px; }
.report-actions { display: flex; }
.report-actions .btn { color: var(--accent); }
.report-actions .btn:first-child { border-radius: 6px 0 0 6px; }
.report-actions .btn:last-child { border-radius: 0 6px 6px 0; margin-left: -1px; }
.report-actions .btn:hover { z-index: 1; }
.toolbar .btn[aria-busy="true"] { opacity: 1; }
.toolbar .btn[aria-busy="true"]::before { content: ""; width: 10px; height: 10px; border: 2px solid currentColor; border-right-color: transparent; border-radius: 50%; animation: spin-linear calc(var(--t-slow) * 2) linear infinite; }
.page-body { display: grid; grid-template-columns: repeat(12, minmax(0, 1fr)); gap: var(--gap); }
.page-body > * { grid-column: span 12; }
.page-body > .twin { grid-column: span 6; }
.kpis { display: grid; gap: var(--gap); grid-template-columns: repeat(6, minmax(0, 1fr)); }
@media (max-width: 1150px) {
  .kpis { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  .toolbar .btn { padding-inline: 7px; }
}
.kpis .card { padding: 11px 12px; font-size: 11.5px; color: var(--text-2); }
.kpis b { display: block; margin-top: 9px; font-weight: 600; font-size: clamp(15px, 1.4vw, 20px); color: var(--text-1); white-space: nowrap; }
.kpis .bar-track { margin-top: 6px; height: 3px; }
.bar-fill { background: var(--accent); }
.totals { margin-top: 6px; display: grid; gap: 3px; color: var(--accent); font-size: 12px; }
.totals span:first-child { color: var(--green); }
.fold.btn { font: inherit; color: inherit; padding-inline: 3px; margin-left: -3px; }
.fold svg { transition: transform var(--t-fast) var(--ease); }
.fold[aria-expanded="false"] svg { transform: rotate(-90deg); }
.head { display: flex; align-items: center; gap: 9px; }
section > h2 { margin-bottom: 8px; }
h2 { margin: 0; line-height: var(--ctrl-h-sm); font-size: var(--title-card); font-weight: 600; white-space: nowrap; }
.empty { text-align: center; padding: 12px; color: var(--text-3); font-size: 12px; }
.events, .table-card { max-height: 194px; overflow: hidden auto; }
.events { margin-top: 10px; }
.event { display: flex; align-items: center; gap: 12px; width: 100%; padding: 8px; font-size: 12px; font-family: inherit; text-align: left; color: var(--text-1); background: transparent; border: none; border-top: 1px solid var(--line); }
time { flex: none; color: var(--text-2); font-size: 11.5px; }
.event:hover { background: var(--bg-hover); }
.event[aria-pressed="true"] { background: var(--accent-soft); color: var(--accent); }
.summary { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.snapshot-wrap { display: grid; grid-template-rows: 1fr; scroll-margin: 65px 0 15px; }
.snapshot-clip { overflow: hidden; min-height: 0; }
.snapshot { margin-top: 10px; border: 1px solid var(--accent); background: var(--bg-inset); border-radius: 7px; padding: 11px; }
.snapshot tbody tr { cursor: pointer; }
.snapshot tbody tr:hover, .snapshot tbody tr:focus-within { background: var(--accent-soft); }
.inspect { display: flex; gap: 6px; align-items: center; max-width: 100%; padding: 0; border: 0; background: none; font: inherit; color: var(--accent); cursor: pointer; }
.inspect span:first-child { overflow: hidden; text-overflow: ellipsis; }
@media (prefers-reduced-motion: no-preference) {
  .expand-enter-active, .expand-leave-active { transition: transform var(--t-med) var(--ease), opacity var(--t-med) var(--ease); }
  .expand-enter-from, .expand-leave-to { transform: translateY(-6px); opacity: 0; }
  .snapshot { animation: snapshot-in var(--t-med) var(--ease); }
  @keyframes snapshot-in { from { opacity: 0; transform: translateX(10px); } }
}
.snapshot p { overflow-wrap: anywhere; }
table { width: 100%; table-layout: fixed; border-spacing: 0; font-size: 11.5px; }
th, td { padding: 7px 9px; text-align: right; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; border-bottom: 1px solid var(--line); }
th { position: sticky; top: 0; z-index: 1; background: var(--bg-panel); color: var(--text-2); font-weight: 500; }
th:first-child, td:first-child { text-align: left; }
.err-banner { position: sticky; top: 55px; z-index: 3; background: var(--bg-elevated); }
</style>
