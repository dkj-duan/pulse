<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { HistorySummary, MinuteStat } from "../types";
import { makeLineOption } from "../charts";
import { palette } from "../theme";
import { fmtBytes, fmtSpeed } from "../utils";
import LineChart from "./LineChart.vue";

type RangeKey = "24h" | "7d";
const RANGES: { key: RangeKey; label: string; hours: number }[] = [
  { key: "24h", label: "24 小时", hours: 24 },
  { key: "7d", label: "7 天", hours: 168 },
];
const range = ref<RangeKey>("24h");
const stats = ref<MinuteStat[]>([]);
const summary = ref<HistorySummary | null>(null);
let timer: ReturnType<typeof setInterval> | null = null;

async function refresh(): Promise<void> {
  if (typeof document !== "undefined" && document.hidden) return;
  const hours = RANGES.find((r) => r.key === range.value)?.hours ?? 24;
  const end = Date.now();
  const start = end - hours * 3_600_000;
  try {
    stats.value = await invoke<MinuteStat[]>("get_history_range", {
      startMs: start,
      endMs: end,
    });
    summary.value = await invoke<HistorySummary>("get_history_summary", {
      startMs: start,
    });
  } catch {
    // 数据库未就绪时忽略
  }
}

onMounted(() => {
  refresh();
  timer = setInterval(refresh, 60_000);
});
onBeforeUnmount(() => {
  if (timer) clearInterval(timer);
});
watch(range, refresh);

const cpuOption = computed(() =>
  makeLineOption(
    [
      {
        name: "CPU 均值",
        color: palette.value.blue,
        area: true,
        data: stats.value.map((s) => [s.ts, Math.round(s.cpuAvg * 10) / 10] as [number, number]),
      },
      {
        name: "CPU 峰值",
        color: palette.value.orange,
        data: stats.value.map((s) => [s.ts, Math.round(s.cpuMax * 10) / 10] as [number, number]),
      },
    ],
    { yMax: 100, fmt: (v) => `${v.toFixed(0)}%` }
  )
);

const memOption = computed(() =>
  makeLineOption(
    [
      {
        name: "内存使用率",
        color: palette.value.green,
        area: true,
        data: stats.value.map((s) => [s.ts, Math.round(s.memAvg * 10) / 10] as [number, number]),
      },
    ],
    { yMax: 100, fmt: (v) => `${v.toFixed(0)}%` }
  )
);

const hasGpu = computed(() => stats.value.some((s) => s.gpuAvg != null));
const gpuOption = computed(() =>
  makeLineOption(
    [
      {
        name: "GPU 利用率",
        color: palette.value.purple,
        area: true,
        data: stats.value
          .filter((s) => s.gpuAvg != null)
          .map((s) => [s.ts, Math.round((s.gpuAvg ?? 0) * 10) / 10] as [number, number]),
      },
    ],
    { yMax: 100, small: true, fmt: (v) => `${v.toFixed(0)}%` }
  )
);

const netOption = computed(() =>
  makeLineOption(
    [
      {
        name: "下载",
        color: palette.value.green,
        area: true,
        data: stats.value.map((s) => [s.ts, Math.round(s.netRxAvg)] as [number, number]),
      },
      {
        name: "上传",
        color: palette.value.blue,
        data: stats.value.map((s) => [s.ts, Math.round(s.netTxAvg)] as [number, number]),
      },
    ],
    { fmt: fmtSpeed }
  )
);
</script>

<template>
  <div class="page rise">
    <div class="page-head">
      <div>
        <h1>历史</h1>
        <p class="sub">分钟级采样，本地 SQLite 存储 · 应用未运行时段没有数据</p>
      </div>
      <div class="page-head-right">
        <div class="seg">
          <button
            v-for="r in RANGES"
            :key="r.key"
            :class="{ active: range === r.key }"
            @click="range = r.key"
          >
            {{ r.label }}
          </button>
        </div>
      </div>
    </div>

    <div class="stats">
      <div class="stat-card">
        <span class="s-label">平均 CPU</span>
        <b class="s-val">{{ (summary?.avgCpu ?? 0).toFixed(1) }}%</b>
      </div>
      <div class="stat-card">
        <span class="s-label">CPU 峰值</span>
        <b class="s-val">{{ (summary?.maxCpu ?? 0).toFixed(1) }}%</b>
      </div>
      <div class="stat-card">
        <span class="s-label">平均内存</span>
        <b class="s-val">{{ (summary?.avgMem ?? 0).toFixed(1) }}%</b>
      </div>
      <div class="stat-card">
        <span class="s-label">内存峰值</span>
        <b class="s-val">{{ (summary?.maxMem ?? 0).toFixed(1) }}%</b>
      </div>
      <div class="stat-card">
        <span class="s-label">下载总量</span>
        <b class="s-val">{{ fmtBytes(summary?.rxTotal ?? 0) }}</b>
      </div>
      <div class="stat-card">
        <span class="s-label">上传总量</span>
        <b class="s-val">{{ fmtBytes(summary?.txTotal ?? 0) }}</b>
      </div>
    </div>

    <section class="card">
      <div class="card-head"><h3>CPU</h3></div>
      <LineChart :option="cpuOption" height="200px" />
    </section>

    <section class="card">
      <div class="card-head"><h3>内存</h3></div>
      <LineChart :option="memOption" height="180px" />
    </section>

    <section v-if="hasGpu" class="card">
      <div class="card-head"><h3>GPU</h3></div>
      <LineChart :option="gpuOption" height="160px" />
    </section>

    <section class="card">
      <div class="card-head"><h3>网络</h3></div>
      <LineChart :option="netOption" height="180px" />
    </section>
  </div>
</template>

<style scoped>
.stats {
  display: grid;
  grid-template-columns: repeat(6, minmax(0, 1fr));
  gap: 12px;
  margin-bottom: 14px;
}
.stat-card {
  background: var(--bg-card);
  border: 1px solid var(--border-card);
  border-radius: 12px;
  box-shadow: var(--shadow-card);
  padding: 12px 16px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.s-label {
  font-size: 11px;
  color: var(--text-2);
}
.s-val {
  font-size: 18px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
}
.card {
  background: var(--bg-card);
  border: 1px solid var(--border-card);
  border-radius: 14px;
  box-shadow: var(--shadow-card);
  padding: 14px 16px;
  margin-bottom: 14px;
}
.card-head {
  display: flex;
  align-items: baseline;
  margin-bottom: 6px;
}
.card-head h3 {
  margin: 0;
  font-size: 13px;
  font-weight: 600;
  color: var(--text-2);
}
@media (max-width: 1400px) {
  .stats {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}
</style>
