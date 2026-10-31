<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { NetSample, Sample, StaticInfo } from "../types";
import { store } from "../store";
import { makeLineOption } from "../charts";
import { palette } from "../theme";
import { fmtBytes, fmtMhz, fmtSpeed, fmtUptime, pctColor } from "../utils";
import { t } from "../i18n";
import LineChart from "./LineChart.vue";
import Seg from "./Seg.vue";

const RANGES = [
  { points: 60, label: "60 秒" },
  { points: 600, label: "10 分钟" },
  { points: 3600, label: "1 小时" },
];
const rangeOptions = computed(() =>
  RANGES.map((r) => ({ value: r.points, label: t(`ov.range.${r.points}`) }))
);
const range = ref<number>(60);

const staticInfo = ref<StaticInfo | null>(null);
onMounted(async () => {
  try {
    staticInfo.value = await invoke<StaticInfo>("get_system_static");
  } catch {
    staticInfo.value = null;
  }
});

const win = computed<Sample[]>(() => store.history.slice(-range.value));

function line(points: Sample[], pick: (s: Sample) => number): [number, number][] {
  return points.map((s) => [s.ts, Math.round(pick(s) * 10) / 10]);
}

const cpu = computed(() => store.latest?.cpuTotal ?? 0);
const cores = computed(() => store.latest?.cpuCores ?? []);

const cpuOption = computed(() =>
  makeLineOption(
    [{ name: "CPU", color: palette.value.blue, area: true, data: line(win.value, (s) => s.cpuTotal) }],
    { yMax: 100, fmt: (v) => `${v.toFixed(0)}%` }
  )
);

const memPct = computed(() => {
  const s = store.latest;
  if (!s || s.memTotal === 0) return 0;
  return (s.memUsed / s.memTotal) * 100;
});

const swapText = computed(() => {
  const s = store.latest;
  if (!s || s.swapTotal === 0) return "未启用";
  return `${fmtBytes(s.swapUsed)} / ${fmtBytes(s.swapTotal)}`;
});

const gpu = computed(() => store.latest?.gpu ?? null);
const gpuUtilOption = computed(() => {
  if (!gpu.value) return makeLineOption([], { yMax: 100 });
  return makeLineOption(
    [{ name: "GPU", color: palette.value.teal, area: true, data: line(win.value, (s) => s.gpu?.util ?? 0) }],
    { yMax: 100, small: true, fmt: (v) => `${v.toFixed(0)}%` }
  );
});
const gpuMemPct = computed(() => {
  const g = gpu.value;
  if (!g || g.memTotal === 0) return 0;
  return (g.memUsed / g.memTotal) * 100;
});

const nets = computed<NetSample[]>(() => store.latest?.nets ?? []);
const mainNet = computed<NetSample | null>(() => {
  const list = nets.value.filter((n) => n.totalRx + n.totalTx > 0);
  if (list.length === 0) return nets.value[0] ?? null;
  return list.reduce((a, b) => (a.rxBps + a.txBps >= b.rxBps + b.txBps ? a : b));
});
const netOption = computed(() => {
  const name = mainNet.value?.name ?? "";
  return makeLineOption(
    [
      { name: "下载", color: palette.value.green, data: line(win.value, (s) => s.nets.find((n) => n.name === name)?.rxBps ?? 0) },
      { name: "上传", color: palette.value.blue, data: line(win.value, (s) => s.nets.find((n) => n.name === name)?.txBps ?? 0) },
    ],
    { fmt: fmtSpeed }
  );
});

const diskOption = computed(() =>
  makeLineOption(
    [
      { name: "读取", color: palette.value.orange, data: line(win.value, (s) => s.diskReadBps) },
      { name: "写入", color: palette.value.pink, dashed: true, data: line(win.value, (s) => s.diskWriteBps) },
    ],
    { fmt: fmtSpeed }
  )
);

const disks = computed(() => store.latest?.disks ?? []);
function diskUsedPct(total: number, free: number): number {
  if (total <= 0) return 0;
  return ((total - free) / total) * 100;
}

const temps = computed(() => store.latest?.temps ?? []);
</script>

<template>
  <div class="page rise">
    <header class="toolbar">
      <h1>{{ t("ov.title") }}</h1>
      <span class="t-sub">
        {{ staticInfo ? `${staticInfo.cpuBrand} · ${staticInfo.logicalCores} ${t("ov.threads")}` : t("ov.title") }}
      </span>
      <div class="t-right">
        <span class="live" :class="{ on: store.live }">
          <i class="dot"></i>{{ store.live ? t("ov.live") : t("ov.connecting") }}
        </span>
        <Seg v-model="range" :options="rangeOptions" />
      </div>
    </header>

    <div class="page-body">
      <div class="grid">
        <!-- CPU -->
        <section class="card s8">
          <div class="p-head">
            <h3>CPU</h3>
            <span class="chip mono">{{ fmtMhz(store.latest?.cpuFreqMhz ?? 0) }}</span>
            <span class="p-val mono" :style="{ color: pctColor(cpu) }">{{ cpu.toFixed(1) }}%</span>
          </div>
          <LineChart :option="cpuOption" height="128px" />
          <div class="core-grid">
            <div
              v-for="(u, i) in cores"
              :key="i"
              class="core-cell"
              :title="`核心 ${i} · ${u.toFixed(0)}%`"
            >
              <div class="core-bar">
                <div class="core-fill" :style="{ height: `${Math.min(100, u)}%`, background: pctColor(u) }"></div>
              </div>
              <span class="core-label mono">{{ i }}</span>
            </div>
          </div>
        </section>

        <!-- 内存 -->
        <section class="card s4">
          <div class="p-head">
            <h3>{{ t("ov.mem") }}</h3>
            <span class="p-val mono" :style="{ color: pctColor(memPct) }">{{ memPct.toFixed(1) }}%</span>
          </div>
          <div class="mem-bar">
            <div class="mem-bar-fill" :style="{ width: `${memPct}%`, background: pctColor(memPct) }"></div>
          </div>
          <div class="facts">
            <div class="fact"><span>{{ t("ov.memUsed") }}</span><b class="mono">{{ fmtBytes(store.latest?.memUsed ?? 0) }}</b></div>
            <div class="fact"><span>{{ t("ov.memTotal") }}</span><b class="mono">{{ fmtBytes(store.latest?.memTotal ?? 0) }}</b></div>
            <div class="fact"><span>{{ t("ov.commit") }}</span><b class="mono">{{ swapText }}</b></div>
          </div>
        </section>

        <!-- GPU -->
        <section class="card s4">
          <div class="p-head">
            <h3>{{ t("ov.gpu") }}</h3>
            <span v-if="gpu" class="p-val mono" :style="{ color: pctColor(gpu.util) }">{{ gpu.util }}%</span>
          </div>
          <template v-if="gpu">
            <p class="p-sub" :title="gpu.name">{{ gpu.name }}</p>
            <LineChart :option="gpuUtilOption" height="64px" />
            <div class="vram">
              <div class="vram-track">
                <div class="vram-fill" :style="{ width: `${gpuMemPct}%`, background: palette.teal }"></div>
              </div>
              <span class="vram-text mono">{{ fmtBytes(gpu.memUsed) }} / {{ fmtBytes(gpu.memTotal) }}</span>
            </div>
            <div class="facts cols">
              <div class="fact"><span>{{ t("ov.temp") }}</span><b class="mono" :style="{ color: pctColor(gpu.temp) }">{{ gpu.temp }}°C</b></div>
              <div class="fact"><span>{{ t("ov.power") }}</span><b class="mono">{{ gpu.powerWatts.toFixed(1) }} W</b></div>
            </div>
          </template>
          <div v-else class="empty-hint">
            {{ t("ov.gpuMissing") }}<br />
            <small>{{ t("ov.gpuMissingHint") }}</small>
          </div>
        </section>

        <!-- 网络 -->
        <section class="card s4">
          <div class="p-head">
            <h3>{{ t("ov.net") }}</h3>
            <span class="p-val mono">
              <em class="c-green">{{ t("ov.netDown") }} {{ fmtSpeed(mainNet?.rxBps ?? 0) }}</em>
              <em class="c-blue">{{ t("ov.netUp") }} {{ fmtSpeed(mainNet?.txBps ?? 0) }}</em>
            </span>
          </div>
          <p class="p-sub" :title="nets.map((n) => n.name).join('\n')">{{ mainNet?.name ?? t("ov.noAdapter") }}</p>
          <LineChart :option="netOption" height="96px" />
        </section>

        <!-- 磁盘 -->
        <section class="card s4">
          <div class="p-head">
            <h3>{{ t("ov.disk") }}</h3>
            <span class="p-val mono">
              <em class="c-orange">{{ fmtSpeed(store.latest?.diskReadBps ?? 0) }}</em>
              <em class="c-red">{{ fmtSpeed(store.latest?.diskWriteBps ?? 0) }}</em>
            </span>
          </div>
          <p class="p-sub">{{ t("ov.diskNote") }}</p>
          <LineChart :option="diskOption" height="72px" />
          <div class="part-list">
            <div v-for="d in disks" :key="d.mount" class="part">
              <span class="part-mount mono">{{ d.mount }}</span>
              <div class="part-track">
                <div
                  class="part-fill"
                  :style="{ width: `${diskUsedPct(d.total, d.free)}%`, background: pctColor(diskUsedPct(d.total, d.free)) }"
                ></div>
              </div>
              <span class="part-size mono">{{ fmtBytes(d.total - d.free) }} / {{ fmtBytes(d.total) }}</span>
            </div>
          </div>
        </section>

        <!-- 系统信息 -->
        <section class="card s12">
          <div class="p-head">
            <h3>{{ t("ov.sysinfo") }}</h3>
            <span v-if="temps.length > 0" class="chip-row">
              <span
                v-for="t in temps.slice(0, 4)"
                :key="t.label"
                class="chip mono"
                :style="{ color: pctColor(t.celsius) }"
              >{{ t.label }} {{ t.celsius.toFixed(0) }}°C</span>
            </span>
          </div>
          <div class="sys-grid">
            <div class="fact"><span>{{ t("ov.hostname") }}</span><b>{{ staticInfo?.hostName ?? "—" }}</b></div>
            <div class="fact"><span>{{ t("ov.os") }}</span><b>{{ staticInfo?.os ?? "—" }}</b></div>
            <div class="fact"><span>{{ t("ov.kernel") }}</span><b class="mono">{{ staticInfo?.kernel ?? "—" }}</b></div>
            <div class="fact"><span>{{ t("ov.cores") }}</span><b class="mono">{{ staticInfo ? `${staticInfo.physicalCores || "?"} 核 / ${staticInfo.logicalCores} 线程` : "—" }}</b></div>
            <div class="fact wide"><span>{{ t("ov.cpuBrand") }}</span><b :title="staticInfo?.cpuBrand">{{ staticInfo?.cpuBrand ?? "—" }}</b></div>
            <div v-if="gpu" class="fact wide"><span>{{ t("ov.gpuBrand") }}</span><b :title="gpu.name">{{ gpu.name }}<i class="dim"> · {{ fmtBytes(gpu.memTotal) }} {{ t("ov.vram") }}</i></b></div>
            <div class="fact"><span>{{ t("common.uptime") }}</span><b>{{ fmtUptime(store.latest?.uptimeSecs ?? 0) }}</b></div>
            <div class="fact"><span>{{ t("ov.procs") }}</span><b class="mono">{{ store.latest?.procCount ?? "—" }}</b></div>
            <div v-if="store.latest?.battery" class="fact">
              <span>电池</span>
              <b class="mono">{{ store.latest.battery.percent }}% · {{ store.latest.battery.acOnline ? t("ov.acOn") : t("ov.acOff") }}</b>
            </div>
          </div>
        </section>
      </div>
    </div>
  </div>
</template>

<style scoped>
.live {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 11.5px;
  color: var(--text-3);
}
.live .dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--text-3);
  transition: background 0.2s;
}
.live.on {
  color: var(--text-2);
}
.live.on .dot {
  background: var(--green);
}

.grid {
  display: grid;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  gap: 10px;
}
.s4 { grid-column: span 4; }
.s8 { grid-column: span 8; }
.s12 { grid-column: span 12; }

/* 面板头：标签在左，数值在右，中段留给元信息 */
.p-head {
  display: flex;
  align-items: baseline;
  gap: 10px;
  margin-bottom: 8px;
}
.p-head h3 {
  margin: 0;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-2);
}
.p-val {
  margin-left: auto;
  font-size: 24px;
  font-weight: 600;
  letter-spacing: -0.5px;
  line-height: 1;
  display: flex;
  align-items: baseline;
  gap: 12px;
}
.p-val em {
  font-style: normal;
  font-size: 13.5px;
  font-weight: 600;
  letter-spacing: 0;
}
.chip {
  font-size: 10.5px;
  color: var(--text-2);
  background: var(--bg-inset);
  border: 1px solid var(--line);
  border-radius: 4px;
  padding: 1.5px 7px;
  white-space: nowrap;
}
.chip-row {
  margin-left: auto;
  display: flex;
  gap: 6px;
}

/* 元信息行：GPU/网卡全名放这里，宽度足够不截断，超长用 title 提示 */
.p-sub {
  margin: -2px 0 8px;
  font-size: 11.5px;
  color: var(--text-3);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 内存：大数值 + 横条 + 四项事实（可换行，不截断） */
.mem-bar {
  height: 6px;
  background: var(--bg-inset);
  border-radius: 3px;
  overflow: hidden;
  margin: 4px 0 12px;
}
.mem-bar-fill {
  height: 100%;
  border-radius: 3px;
  transition: width 0.4s var(--ease);
}
.facts {
  display: grid;
  grid-template-columns: 1fr;
  gap: 7px;
  font-size: 12px;
  min-width: 0;
}
.facts.cols {
  grid-template-columns: 1fr 1fr;
  margin-top: 10px;
}
.fact {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: 12px;
  color: var(--text-3);
  min-width: 0;
}
.fact span {
  flex: 0 0 auto;
}
.fact b {
  color: var(--text-1);
  font-weight: 500;
  font-size: 12px;
  text-align: right;
  /* 数据字段不静默截断：放不下就换行 */
  white-space: normal;
  overflow-wrap: anywhere;
  min-width: 0;
}

/* 每核占用：细密柱列 */
.core-grid {
  display: flex;
  flex-wrap: wrap;
  gap: 7px;
  margin-top: 12px;
}
.core-cell {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 3px;
}
.core-bar {
  width: 12px;
  height: 34px;
  background: var(--bg-inset);
  border-radius: 2px;
  display: flex;
  align-items: flex-end;
  overflow: hidden;
}
.core-fill {
  width: 100%;
  border-radius: 2px 2px 0 0;
  transition: height 0.4s var(--ease);
}
.core-label {
  font-size: 8.5px;
  color: var(--text-3);
  line-height: 1;
}

/* GPU 显存条 */
.vram {
  display: flex;
  align-items: center;
  gap: 10px;
  margin: 8px 0 2px;
}
.vram-track {
  flex: 1;
  height: 5px;
  background: var(--bg-inset);
  border-radius: 2px;
  overflow: hidden;
}
.vram-fill {
  height: 100%;
  border-radius: 2px;
  transition: width 0.4s var(--ease);
}
.vram-text {
  flex: 0 0 auto;
  font-size: 11px;
  color: var(--text-2);
}

/* 分区列表：三列网格，值右对齐可完整展示 */
.part-list {
  display: flex;
  flex-direction: column;
  gap: 7px;
  margin-top: 10px;
}
.part {
  display: grid;
  grid-template-columns: 26px 1fr auto;
  align-items: center;
  gap: 8px;
  font-size: 11px;
}
.part-mount {
  color: var(--text-1);
  font-weight: 600;
}
.part-track {
  height: 5px;
  background: var(--bg-inset);
  border-radius: 2px;
  overflow: hidden;
}
.part-fill {
  height: 100%;
  border-radius: 2px;
  transition: width 0.4s var(--ease);
}
.part-size {
  color: var(--text-2);
  white-space: nowrap;
}

.sys-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 8px 26px;
  margin-top: 2px;
}
/* 长字段（处理器/显卡）占两列，一行正好两组，不留空位 */
.sys-grid .fact.wide {
  grid-column: span 2;
}
.sys-grid .fact b {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.sys-grid .fact .dim {
  font-style: normal;
  color: var(--text-3);
}

.c-green { color: var(--green) !important; }
.c-blue { color: var(--accent) !important; }
.c-orange { color: var(--orange) !important; }
.c-red { color: var(--red) !important; }

.empty-hint {
  color: var(--text-2);
  font-size: 12.5px;
  text-align: center;
  padding: 34px 0;
  line-height: 1.9;
}
.empty-hint small {
  color: var(--text-3);
}

@media (max-width: 1180px) {
  .s8 { grid-column: span 12; }
  .s4 { grid-column: span 6; }
  .sys-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
}
</style>
