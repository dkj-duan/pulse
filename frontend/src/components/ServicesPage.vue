<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { t } from "../i18n";
import Seg from "./Seg.vue";

interface ServiceInfo {
  name: string;
  display: string;
  state: string;
  running: boolean;
  pid: number;
  startType: string;
}

const FILTERS = [
  { value: "all", label: "全部" },
  { value: "running", label: "运行中" },
  { value: "stopped", label: "已停止" },
];
// 模板内 label 经 t() 映射,见下方 filterOptions

const services = ref<ServiceInfo[]>([]);
const search = ref("");
const filter = ref<string>("all");
const error = ref("");
const pending = ref<string | null>(null);
let timer: ReturnType<typeof setInterval> | null = null;

async function refresh(): Promise<void> {
  try {
    services.value = await invoke<ServiceInfo[]>("get_services");
    error.value = "";
  } catch (e) {
    error.value = String(e);
  }
}

onMounted(() => {
  refresh();
  timer = setInterval(refresh, 5000);
});
onBeforeUnmount(() => {
  if (timer) clearInterval(timer);
});

async function act(s: ServiceInfo, action: "start" | "stop"): Promise<void> {
  if (pending.value) return;
  pending.value = s.name;
  error.value = "";
  try {
    await invoke("control_service", { name: s.name, action });
    await refresh();
  } catch (e) {
    error.value = String(e);
  } finally {
    pending.value = null;
  }
}

const runningCount = computed(() => services.value.filter((s) => s.running).length);

const filterOptions = computed(() =>
  FILTERS.map((f) => ({
    value: f.value,
    label:
      f.value === "running"
        ? t("svc.state.running")
        : f.value === "stopped"
          ? t("svc.state.stopped")
          : t("net.filter.all"),
  }))
);

const filtered = computed(() => {
  const q = search.value.trim().toLowerCase();
  return services.value.filter((s) => {
    if (filter.value === "running" && !s.running) return false;
    if (filter.value === "stopped" && s.running) return false;
    if (!q) return true;
    return s.name.toLowerCase().includes(q) || s.display.toLowerCase().includes(q);
  });
});

function stateColor(s: ServiceInfo): string {
  if (s.state === "运行中") return "#42c878";
  if (s.state === "已停止") return "#626c76";
  return "#e0a23c";
}
</script>

<template>
  <div class="page rise">
    <header class="toolbar">
      <h1>{{ t("svc.title") }}</h1>
      <span class="t-sub">{{ runningCount }} {{ t("svc.count") }} · {{ t("svc.adminNote") }}</span>
      <div class="t-right">
        <input v-model="search" class="search" type="text" :placeholder="t('svc.search')" />
        <Seg v-model="filter" :options="filterOptions" />
      </div>
    </header>

    <div class="page-body table-page">
      <div v-if="error" class="error">{{ error }}</div>

      <div class="table-card">
        <div class="group-head">
          <svg viewBox="0 0 24 24" class="g-icon">
            <path d="M4 4 h16 v6 h-16 z M4 14 h16 v6 h-16 z" fill="none" stroke="currentColor" stroke-width="1.7" />
            <path d="M6.8 7 h0.01 M6.8 17 h0.01" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
          </svg>
          <span class="g-title">{{ t("svc.group") }}</span>
          <span class="g-count mono">{{ services.length }}</span>
        </div>
        <table>
          <thead>
            <tr>
              <th>服务</th>
              <th class="st">状态</th>
              <th class="st">启动类型</th>
              <th class="num">PID</th>
              <th class="op">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="s in filtered.slice(0, 400)" :key="s.name">
              <td class="name" :title="s.name">
                {{ s.display || s.name }}
                <small class="s-name mono">{{ s.name }}</small>
              </td>
              <td class="st">
                <span class="state" :style="{ color: stateColor(s) }">{{ t(`svc.state.${s.state}`) }}</span>
              </td>
              <td class="st">
                <span class="src-badge">{{ t(`svc.start.${s.startType}`) }}</span>
              </td>
              <td class="num mono">{{ s.running ? s.pid : "—" }}</td>
              <td class="op">
                <template v-if="pending === s.name">
                  <span class="pending">{{ t("svc.pending") }}</span>
                </template>
                <template v-else>
                  <button v-if="s.running" class="btn" @click="act(s, 'stop')">{{ t("svc.stop") }}</button>
                  <button v-else class="btn" @click="act(s, 'start')">{{ t("svc.start") }}</button>
                </template>
              </td>
            </tr>
            <tr v-if="filtered.length === 0">
              <td colspan="5" class="none">{{ t("svc.none") }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>
  </div>
</template>

<style scoped>
.error {
  background: color-mix(in srgb, var(--red) 10%, var(--bg-panel));
  border: 1px solid color-mix(in srgb, var(--red) 35%, var(--line));
  color: var(--red);
  border-radius: 6px;
  padding: 7px 12px;
  font-size: 12px;
  margin-bottom: 10px;
}
.table-page {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.page {
  height: 100%;
  display: flex;
  flex-direction: column;
}
.table-card {
  flex: 1 1 auto;
  min-height: 0;
  background: var(--bg-panel);
  border: 1px solid var(--line);
  border-radius: 8px;
  overflow-x: hidden;
  overflow-y: auto;
}
.group-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--line);
}
.g-icon {
  width: 14px;
  height: 14px;
  color: var(--text-3);
}
.g-title {
  font-size: 12.5px;
  font-weight: 600;
}
.g-count {
  font-size: 11px;
  color: var(--text-3);
}
table {
  width: 100%;
  table-layout: fixed;
  border-collapse: collapse;
  font-size: 12px;
}
thead th:nth-child(1) {
  width: 46%;
}
thead th:nth-child(2) {
  width: 12%;
}
thead th:nth-child(3) {
  width: 12%;
}
thead th:nth-child(4) {
  width: 12%;
}
thead th:nth-child(5) {
  width: 18%;
}
thead th {
  position: sticky;
  top: 0;
  background: var(--bg-inset);
  color: var(--text-3);
  font-weight: 600;
  font-size: 10.5px;
  letter-spacing: 0.6px;
  text-align: left;
  padding: 6px 12px;
  border-bottom: 1px solid var(--line);
  z-index: 1;
}
tbody td {
  padding: 4px 12px;
  border-bottom: 1px solid var(--line);
  color: var(--text-1);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
tbody tr:last-child td {
  border-bottom: none;
}
tbody tr:hover {
  background: var(--bg-hover);
}
.s-name {
  display: block;
  font-size: 10px;
  color: var(--text-3);
  overflow: hidden;
  text-overflow: ellipsis;
}
.state {
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
}
.src-badge {
  font-family: var(--font-mono);
  font-size: 10px;
  border-radius: 3px;
  padding: 1.5px 7px;
  background: var(--bg-inset);
  color: var(--text-2);
  border: 1px solid var(--line);
}
.num,
th.num {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.op,
th.op {
  text-align: right;
  white-space: nowrap;
  width: 96px;
}
.pending {
  color: var(--text-3);
  font-size: 11.5px;
}
.none {
  text-align: center;
  color: var(--text-3);
  padding: 44px 0 !important;
}
</style>
