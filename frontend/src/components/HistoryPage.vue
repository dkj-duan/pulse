<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch, watchEffect } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import type { HistorySummary, MinuteStat } from "../types";
import { makeLineOption } from "../charts";
import { palette } from "../theme";
import { fmtBytes, fmtSpeed } from "../utils";
import { t } from "../i18n";
import LineChart from "./LineChart.vue";
import Seg from "./Seg.vue";
import TrafficCard from "./TrafficCard.vue";

type RangeKey = "24h" | "7d";
const RANGES: { key: RangeKey; label: string; hours: number }[] = [
  { key: "24h", label: "24 小时", hours: 24 },
  { key: "7d", label: "7 天", hours: 168 },
];
const rangeOptions = computed(() =>
  RANGES.map((r) => ({ value: r.key, label: t(`hist.range.${r.key}`) }))
);
const range = ref<RangeKey>("24h");
const stats = ref<MinuteStat[]>([]);
const summary = ref<HistorySummary | null>(null);
let timer: ReturnType<typeof setInterval> | null = null;

/* 导出当前区间为 CSV */
const exporting = ref(false);
const exportLabel = ref("");
watchEffect(() => { if (!exporting.value && exportLabel.value === "") exportLabel.value = t("hist.export"); });
const exportHint = ref("");

async function exportCsv(): Promise<void> {
  if (exporting.value) return;
  exporting.value = true;
  exportLabel.value = t("hist.exporting");
  try {
    const path = await save({
      title: "导出历史数据",
      defaultPath: `Pulse历史数据_${range.value}_${new Date().toLocaleDateString("sv-SE")}.csv`,
      filters: [{ name: "CSV 表格", extensions: ["csv"] }],
    });
    if (!path) return;
    const hours = RANGES.find((r) => r.key === range.value)?.hours ?? 24;
    const end = Date.now();
    const n = await invoke<number>("export_history_csv", {
      path,
      startMs: end - hours * 3_600_000,
      endMs: end,
    });
    exportHint.value = "";
    exportLabel.value = t("hist.exported", { n });
  } catch (e) {
    exportLabel.value = t("hist.exportFail");
    exportHint.value = String(e);
  } finally {
    exporting.value = false;
    setTimeout(() => {
      exportLabel.value = "导出 CSV";
      exportHint.value = "";
    }, 4500);
  }
}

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

const statRows = computed(() => [
  { label: t("hist.stat.avgCpu"), val: `${(summary.value?.avgCpu ?? 0).toFixed(1)}%` },
  { label: t("hist.stat.maxCpu"), val: `${(summary.value?.maxCpu ?? 0).toFixed(1)}%` },
  { label: t("hist.stat.avgMem"), val: `${(summary.value?.avgMem ?? 0).toFixed(1)}%` },
  { label: t("hist.stat.maxMem"), val: `${(summary.value?.maxMem ?? 0).toFixed(1)}%` },
  { label: t("hist.stat.rx"), val: fmtBytes(summary.value?.rxTotal ?? 0) },
  { label: t("hist.stat.tx"), val: fmtBytes(summary.value?.txTotal ?? 0) },
]);

/* 历史图低频刷新（60s），入场与更新动画安全（每秒图必须保持关闭） */
const cpuOption = computed(() =>
  makeLineOption(
    [
      {
        name: t("hist.legend.cpuAvg"),
        color: palette.value.blue,
        area: true,
        data: stats.value.map((s) => [s.ts, Math.round(s.cpuAvg * 10) / 10] as [number, number]),
      },
      {
        name: t("hist.legend.cpuMax"),
        color: palette.value.orange,
        dashed: true,
        data: stats.value.map((s) => [s.ts, Math.round(s.cpuMax * 10) / 10] as [number, number]),
      },
    ],
    { yMax: 100, fmt: (v) => `${v.toFixed(0)}%`, animate: true }
  )
);

const memOption = computed(() =>
  makeLineOption(
    [
      {
        name: t("hist.legend.mem"),
        color: palette.value.green,
        area: true,
        data: stats.value.map((s) => [s.ts, Math.round(s.memAvg * 10) / 10] as [number, number]),
      },
    ],
    { yMax: 100, fmt: (v) => `${v.toFixed(0)}%`, animate: true }
  )
);

const hasGpu = computed(() => stats.value.some((s) => s.gpuAvg != null));
const gpuOption = computed(() =>
  makeLineOption(
    [
      {
        name: t("hist.legend.gpu"),
        color: palette.value.teal,
        area: true,
        data: stats.value
          .filter((s) => s.gpuAvg != null)
          .map((s) => [s.ts, Math.round((s.gpuAvg ?? 0) * 10) / 10] as [number, number]),
      },
    ],
    { yMax: 100, small: true, fmt: (v) => `${v.toFixed(0)}%`, animate: true }
  )
);

const netOption = computed(() =>
  makeLineOption(
    [
      {
        name: t("hist.legend.down"),
        color: palette.value.green,
        data: stats.value.map((s) => [s.ts, Math.round(s.netRxAvg)] as [number, number]),
      },
      {
        name: t("hist.legend.up"),
        color: palette.value.blue,
        dashed: true,
        data: stats.value.map((s) => [s.ts, Math.round(s.netTxAvg)] as [number, number]),
      },
    ],
    { fmt: fmtSpeed, animate: true }
  )
);
</script>

<template>
  <div class="page rise">
    <header class="toolbar">
      <h1>{{ t("hist.title") }}</h1>
      <span class="t-sub">{{ t("hist.sub") }}</span>
      <div class="t-right">
        <button
          class="btn"
          :disabled="exporting"
          :title="exportHint || t('hist.exportTip')"
          @click="exportCsv"
        >
          {{ exportLabel || t("hist.export") }}
        </button>
        <Seg v-model="range" :options="rangeOptions" />
      </div>
    </header>

    <div class="page-body">
      <TrafficCard :stats="stats" :mode="range" />

      <!-- 摘要：一条统计带，六格，发丝线分格 -->
      <div class="statstrip">
        <div v-for="s in statRows" :key="s.label" class="stat">
          <span class="s-label">{{ s.label }}</span>
          <b class="s-val mono">
            <Transition name="val" mode="out-in">
              <span :key="s.val">{{ s.val }}</span>
            </Transition>
          </b>
        </div>
      </div>

      <section class="card">
        <div class="card-head"><h3>{{ t("hist.card.cpu") }}</h3></div>
        <LineChart :option="cpuOption" height="190px" />
      </section>

      <section class="card">
        <div class="card-head"><h3>{{ t("hist.card.mem") }}</h3></div>
        <LineChart :option="memOption" height="170px" />
      </section>

      <section v-if="hasGpu" class="card">
        <div class="card-head"><h3>{{ t("hist.card.gpu") }}</h3></div>
        <LineChart :option="gpuOption" height="150px" />
      </section>

      <section class="card">
        <div class="card-head"><h3>{{ t("hist.card.net") }}</h3></div>
        <LineChart :option="netOption" height="170px" />
      </section>
    </div>
  </div>
</template>

<style scoped>
/* 统计带：单面板六格，值右对齐 */
.statstrip {
  display: grid;
  grid-template-columns: repeat(6, minmax(0, 1fr));
  background: var(--bg-panel);
  border: 1px solid var(--line);
  border-radius: 8px;
  margin-bottom: 10px;
}
.stat {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 10px 14px;
  border-left: 1px solid var(--line);
  min-width: 0;
}
.stat:first-child {
  border-left: none;
}
.s-label {
  font-size: 10.5px;
  color: var(--text-3);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.s-val {
  font-size: 15px;
  font-weight: 600;
  min-height: 20px;
  display: flex;
  align-items: center;
}
.s-val span {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
/* 数值变化：旧值上移淡出、新值下落补位（60s 一次，克制） */
.val-enter-active,
.val-leave-active {
  transition: opacity 0.15s ease, transform 0.15s ease;
}
.val-enter-from {
  opacity: 0;
  transform: translateY(4px);
}
.val-leave-to {
  opacity: 0;
  transform: translateY(-3px);
}

.card {
  margin-bottom: 10px;
}
.card-head {
  display: flex;
  align-items: baseline;
  margin-bottom: 6px;
}
.card-head h3 {
  margin: 0;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-2);
}
@media (max-width: 1180px) {
  .statstrip {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .stat:nth-child(n + 4) {
    border-top: 1px solid var(--line);
  }
  .stat:nth-child(4) {
    border-left: none;
  }
}
</style>
