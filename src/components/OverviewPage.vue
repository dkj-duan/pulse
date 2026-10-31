<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { NetSample, Sample, StaticInfo } from "../types";
import { store } from "../store";
import { makeGaugeOption, makeLineOption } from "../charts";
import { palette } from "../theme";
import { fmtBytes, fmtMhz, fmtSpeed, fmtUptime, pctColor } from "../utils";
import LineChart from "./LineChart.vue";

const RANGES = [
  { points: 60, label: "60 秒" },
  { points: 600, label: "10 分钟" },
  { points: 3600, label: "1 小时" },
];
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
    [{ name: "CPU 使用率", color: palette.value.blue, area: true, data: line(win.value, (s) => s.cpuTotal) }],
    { yMax: 100, fmt: (v) => `${v.toFixed(0)}%` }
  )
);

const memPct = computed(() => {
  const s = store.latest;
  if (!s || s.memTotal === 0) return 0;
  return (s.memUsed / s.memTotal) * 100;
});
const memOption = computed(() => makeGaugeOption(memPct.value, pctColor(memPct.value), "内存"));

const swapText = computed(() => {
  const s = store.latest;
  if (!s || s.swapTotal === 0) return "未启用";
  return `${fmtBytes(s.swapUsed)} / ${fmtBytes(s.swapTotal)}`;
});

const gpu = computed(() => store.latest?.gpu ?? null);
const gpuUtilOption = computed(() => {
  if (!gpu.value) return makeLineOption([], { yMax: 100 });
  return makeLineOption(
    [{ name: "GPU 利用率", color: palette.value.purple, area: true, data: line(win.value, (s) => s.gpu?.util ?? 0) }],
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
      { name: "下载", color: palette.value.green, area: true, data: line(win.value, (s) => s.nets.find((n) => n.name === name)?.rxBps ?? 0) },
      { name: "上传", color: palette.value.blue, data: line(win.value, (s) => s.nets.find((n) => n.name === name)?.txBps ?? 0) },
    ],
    { fmt: fmtSpeed }
  );
});

const diskOption = computed(() =>
  makeLineOption(
    [
      { name: "读取", color: palette.value.orange, area: true, data: line(win.value, (s) => s.diskReadBps) },
      { name: "写入", color: palette.value.pink, data: line(win.value, (s) => s.diskWriteBps) },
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
    <div class="page-head">
      <div>
        <h1>概览</h1>
        <p class="sub">{{ staticInfo ? `${staticInfo.cpuBrand} · ${staticInfo.logicalCores} 线程` : "系统实时监控" }}</p>
      </div>
      <div class="page-head-right">
        <div class="live" :class="{ on: store.live }">
          <span class="dot"></span>{{ store.live ? "实时" : "连接中" }}
        </div>
        <div class="seg">
          <button
            v-for="r in RANGES"
            :key="r.points"
            :class="{ active: range === r.points }"
            @click="range = r.points"
          >
            {{ r.label }}
          </button>
        </div>
      </div>
    </div>

    <div class="grid">
      <section class="card span2">
        <div class="card-head">
          <h3>CPU</h3>
          <span class="badge">{{ fmtMhz(store.latest?.cpuFreqMhz ?? 0) }}</span>
          <span class="big-num" :style="{ color: pctColor(cpu) }">{{ cpu.toFixed(1) }}%</span>
        </div>
        <LineChart :option="cpuOption" height="150px" />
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
            <span class="core-label">{{ i }}</span>
          </div>
        </div>
      </section>

      <section class="card">
        <div class="card-head">
          <h3>内存</h3>
          <span class="big-num" :style="{ color: pctColor(memPct) }">{{ memPct.toFixed(1) }}%</span>
        </div>
        <div class="mem-layout">
          <LineChart :option="memOption" height="150px" class="mem-gauge" />
          <div class="facts">
            <div class="fact"><span>已用</span><b>{{ fmtBytes(store.latest?.memUsed ?? 0) }}</b></div>
            <div class="fact"><span>总量</span><b>{{ fmtBytes(store.latest?.memTotal ?? 0) }}</b></div>
            <div class="fact"><span>提交内存</span><b>{{ swapText }}</b></div>
          </div>
        </div>
      </section>

      <section class="card">
        <div class="card-head">
          <h3>GPU</h3>
          <span v-if="gpu" class="badge">{{ gpu.name }}</span>
          <span v-if="gpu" class="big-num" :style="{ color: pctColor(gpu.util) }">{{ gpu.util }}%</span>
        </div>
        <template v-if="gpu">
          <LineChart :option="gpuUtilOption" height="84px" />
          <div class="bar-track">
            <div class="bar-fill" :style="{ width: `${gpuMemPct}%`, background: palette.purple }"></div>
          </div>
          <div class="facts row">
            <div class="fact"><span>显存</span><b>{{ fmtBytes(gpu.memUsed) }} / {{ fmtBytes(gpu.memTotal) }}</b></div>
            <div class="fact"><span>温度</span><b :style="{ color: pctColor(gpu.temp) }">{{ gpu.temp }}°C</b></div>
            <div class="fact"><span>功耗</span><b>{{ gpu.powerWatts.toFixed(1) }} W</b></div>
          </div>
        </template>
        <div v-else class="empty-hint">
          未检测到 NVIDIA GPU 数据。<br />
          <small>GPU 监控依赖 NVIDIA 驱动的 NVML 接口</small>
        </div>
      </section>

      <section class="card">
        <div class="card-head">
          <h3>网络</h3>
          <span class="badge" :title="nets.map((n) => n.name).join('\n')">{{ mainNet?.name ?? "无活动网卡" }}</span>
        </div>
        <div class="facts row">
          <div class="fact"><span>↓ 下载</span><b class="c-green">{{ fmtSpeed(mainNet?.rxBps ?? 0) }}</b></div>
          <div class="fact"><span>↑ 上传</span><b class="c-blue">{{ fmtSpeed(mainNet?.txBps ?? 0) }}</b></div>
        </div>
        <LineChart :option="netOption" height="126px" />
      </section>

      <section class="card">
        <div class="card-head">
          <h3>磁盘</h3>
        </div>
        <div class="facts row">
          <div class="fact"><span>读取</span><b class="c-orange">{{ fmtSpeed(store.latest?.diskReadBps ?? 0) }}</b></div>
          <div class="fact"><span>写入</span><b class="c-pink">{{ fmtSpeed(store.latest?.diskWriteBps ?? 0) }}</b></div>
        </div>
        <LineChart :option="diskOption" height="96px" />
        <div class="part-list">
          <div v-for="d in disks" :key="d.mount" class="part">
            <span class="part-mount">{{ d.mount }}</span>
            <div class="bar-track slim">
              <div
                class="bar-fill"
                :style="{ width: `${diskUsedPct(d.total, d.free)}%`, background: pctColor(diskUsedPct(d.total, d.free)) }"
              ></div>
            </div>
            <span class="part-size">{{ fmtBytes(d.total - d.free) }} / {{ fmtBytes(d.total) }}</span>
          </div>
        </div>
      </section>

      <section class="card sys-card">
        <div class="card-head"><h3>系统信息</h3></div>
        <div class="sys-grid">
          <div class="fact"><span>主机名</span><b>{{ staticInfo?.hostName ?? "—" }}</b></div>
          <div class="fact"><span>操作系统</span><b>{{ staticInfo?.os ?? "—" }}</b></div>
          <div class="fact"><span>内核版本</span><b>{{ staticInfo?.kernel ?? "—" }}</b></div>
          <div class="fact"><span>处理器</span><b>{{ staticInfo?.cpuBrand ?? "—" }}</b></div>
          <div class="fact">
            <span>核心</span>
            <b>{{ staticInfo ? `${staticInfo.physicalCores || "?"} 核 / ${staticInfo.logicalCores} 线程` : "—" }}</b>
          </div>
          <div class="fact"><span>运行时间</span><b>{{ fmtUptime(store.latest?.uptimeSecs ?? 0) }}</b></div>
          <div class="fact"><span>进程数</span><b>{{ store.latest?.procCount ?? "—" }}</b></div>
          <div class="fact" v-if="temps.length > 0">
            <span>温度</span>
            <b>
              <span
                v-for="t in temps.slice(0, 4)"
                :key="t.label"
                class="temp-chip"
                :style="{ color: pctColor(t.celsius) }"
              >{{ t.label }} {{ t.celsius.toFixed(0) }}°C</span>
            </b>
          </div>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.live {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--text-3);
}
.live .dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--text-3);
  transition: background 0.2s;
}
.live.on {
  color: var(--text-2);
}
.live.on .dot {
  background: var(--green);
  box-shadow: 0 0 6px color-mix(in srgb, var(--green) 60%, transparent);
}

.grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 14px;
}
.span2 {
  grid-column: span 2;
}
.card-head {
  display: flex;
  align-items: baseline;
  gap: 10px;
  margin-bottom: 10px;
}
.card-head h3 {
  margin: 0;
  font-size: 13px;
  font-weight: 600;
  color: var(--text-2);
}
.big-num {
  margin-left: auto;
  font-size: 24px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.3px;
}
.badge {
  font-size: 11px;
  color: var(--text-2);
  background: var(--bg-inset);
  border-radius: 20px;
  padding: 2.5px 9px;
  max-width: 40%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.core-grid {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 14px;
}
.core-cell {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
}
.core-bar {
  width: 14px;
  height: 42px;
  background: var(--bg-inset);
  border-radius: 4px;
  display: flex;
  align-items: flex-end;
  overflow: hidden;
}
.core-fill {
  width: 100%;
  border-radius: 4px 4px 0 0;
  transition: height 0.6s linear;
}
.core-label {
  font-size: 9px;
  color: var(--text-3);
}

.mem-layout {
  display: flex;
  align-items: center;
  gap: 8px;
}
.mem-gauge {
  flex: 0 0 55%;
}
.facts {
  display: flex;
  flex-direction: column;
  gap: 8px;
  font-size: 12px;
  min-width: 0;
}
.facts.row {
  flex-direction: row;
  flex-wrap: wrap;
  gap: 18px;
  margin: 2px 0 8px;
}
.fact {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  color: var(--text-2);
  white-space: nowrap;
}
.fact b {
  color: var(--text-1);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.bar-track {
  height: 7px;
  background: var(--bg-inset);
  border-radius: 4px;
  overflow: hidden;
  margin: 10px 0;
}
.bar-track.slim {
  margin: 0;
  height: 6px;
}
.bar-fill {
  height: 100%;
  border-radius: 4px;
  background: var(--accent);
  transition: width 0.6s linear;
}

.part-list {
  display: flex;
  flex-direction: column;
  gap: 9px;
  margin-top: 12px;
}
.part {
  display: grid;
  grid-template-columns: 60px 1fr auto;
  align-items: center;
  gap: 10px;
  font-size: 11px;
}
.part-mount {
  color: var(--text-1);
  font-weight: 600;
}
.part-size {
  color: var(--text-2);
  font-variant-numeric: tabular-nums;
}

.empty-hint {
  color: var(--text-2);
  font-size: 13px;
  text-align: center;
  padding: 38px 0;
  line-height: 1.9;
}
.empty-hint small {
  color: var(--text-3);
}

.sys-card {
  grid-column: span 3;
}
.sys-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px 28px;
  margin-top: 2px;
}
.temp-chip {
  display: inline-block;
  background: var(--bg-inset);
  border-radius: 20px;
  padding: 2px 9px;
  margin-left: 6px;
  font-size: 11px;
}
.c-green { color: var(--green) !important; }
.c-blue { color: var(--accent) !important; }
.c-orange { color: var(--orange) !important; }
.c-pink { color: var(--red) !important; }
</style>
