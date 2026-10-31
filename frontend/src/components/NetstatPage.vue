<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { ConnInfo, ProcInfo } from "../types";
import { t } from "../i18n";
import Seg from "./Seg.vue";

const conns = ref<ConnInfo[]>([]);
const procMap = ref(new Map<number, ProcInfo>());
const iconMap = ref(new Map<string, string | null>());
const search = ref("");
const establishedOnly = ref(false);
const viewMode = ref<"list" | "grouped">("list");

interface ProcGroup {
  pid: number;
  name: string;
  total: number;
  tcp: number;
  udp: number;
  established: number;
  remotes: number;
}

const grouped = computed<ProcGroup[]>(() => {
  const map = new Map<number, ProcGroup>();
  const remotesBy = new Map<number, Set<string>>();
  for (const c of conns.value) {
    let g = map.get(c.pid);
    if (!g) {
      g = {
        pid: c.pid,
        name: procName(c.pid),
        total: 0,
        tcp: 0,
        udp: 0,
        established: 0,
        remotes: 0,
      };
      map.set(c.pid, g);
      remotesBy.set(c.pid, new Set());
    }
    g.total += 1;
    if (c.protocol.startsWith("TCP")) g.tcp += 1;
    else g.udp += 1;
    if (c.state === "ESTABLISHED") g.established += 1;
    if (c.remote) remotesBy.get(c.pid)!.add(c.remote);
  }
  for (const [pid, set] of remotesBy) {
    const g = map.get(pid);
    if (g) g.remotes = set.size;
  }
  return [...map.values()];
});

const groupedSorted = computed(() =>
  [...grouped.value].sort((a, b) => b.total - a.total).slice(0, 200)
);
let timer: ReturnType<typeof setInterval> | null = null;

async function loadProcs(): Promise<void> {
  try {
    const list = await invoke<ProcInfo[]>("get_processes", { sortBy: "pid", desc: false });
    const map = new Map<number, ProcInfo>();
    for (const p of list) map.set(p.pid, p);
    procMap.value = map;
    // 为连接里出现的进程批量取图标
    const paths = new Set<string>();
    for (const c of conns.value) {
      const path = map.get(c.pid)?.path;
      if (path && !iconMap.value.has(path)) paths.add(path);
    }
    if (paths.size > 0) {
      try {
        const res = await invoke<Record<string, string | null>>("get_icons", {
          paths: [...paths],
        });
        for (const [k, v] of Object.entries(res)) iconMap.value.set(k, v ?? null);
      } catch {
        // 图标失败不阻塞
      }
    }
  } catch {
    // 忽略
  }
}

async function refresh(): Promise<void> {
  if (typeof document !== "undefined" && document.hidden) return;
  try {
    conns.value = await invoke<ConnInfo[]>("get_netstat_connections");
  } catch {
    // 忽略
  }
}

onMounted(async () => {
  refresh();
  await loadProcs();
  timer = setInterval(() => {
    refresh();
    void loadProcs();
  }, 3000);
});
onBeforeUnmount(() => {
  if (timer) clearInterval(timer);
});

function procName(pid: number): string {
  return procMap.value.get(pid)?.name ?? `PID ${pid}`;
}
function procIcon(pid: number): string | null {
  const path = procMap.value.get(pid)?.path;
  return (path && iconMap.value.get(path)) || null;
}

const rows = computed(() => {
  const q = search.value.trim().toLowerCase();
  return conns.value.filter((c) => {
    if (establishedOnly.value && c.protocol.startsWith("TCP") && c.state !== "ESTABLISHED") {
      return false;
    }
    if (!q) return true;
    return (
      c.local.toLowerCase().includes(q) ||
      c.remote.toLowerCase().includes(q) ||
      c.state.toLowerCase().includes(q) ||
      c.protocol.toLowerCase().includes(q) ||
      procName(c.pid).toLowerCase().includes(q)
    );
  });
});

const establishedCount = computed(
  () => conns.value.filter((c) => c.state === "ESTABLISHED").length
);

function stateColor(state: string): string {
  if (state === "ESTABLISHED") return "#42c878";
  if (state === "LISTENING") return "#4da3ff";
  if (state === "TIME_WAIT" || state === "CLOSE_WAIT") return "#e0a23c";
  return "#626c76";
}
</script>

<template>
  <div class="page rise">
    <header class="toolbar">
      <h1>{{ t("net.title") }}</h1>
      <span class="t-sub">{{ t("net.establishedOf", { n: establishedCount }) }}</span>
      <div class="t-right">
        <input v-model="search" class="search" type="text" :placeholder="t('net.search')" />
        <Seg
          :model-value="viewMode === 'grouped' ? 'grouped' : establishedOnly ? 'established' : 'all'"
          :options="[
            { value: 'all', label: '全部' },
            { value: 'established', label: '仅已建立' },
            { value: 'grouped', label: '按进程' },
          ]"
          @update:model-value="
            (v) => {
              if (v === 'grouped') viewMode = 'grouped';
              else {
                viewMode = 'list';
                establishedOnly = v === 'established';
              }
            }
          "
        />
      </div>
    </header>

    <div class="page-body table-page">
    <div class="table-card">
      <div class="group-head">
        <svg viewBox="0 0 24 24" class="g-icon">
          <circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="1.7" />
          <path d="M3 12 h18 M12 3 c2.8 3.2 2.8 14.8 0 18 c-2.8 -3.2 -2.8 -14.8 0 -18" fill="none" stroke="currentColor" stroke-width="1.7" />
        </svg>
        <span class="g-title">{{ t("net.group") }}</span>
        <span class="g-count mono">{{ conns.length }}</span>
      </div>
      <table v-if="viewMode === 'grouped'">
        <thead>
          <tr>
            <th>{{ t("net.col.proc") }}</th>
            <th class="num">{{ t("net.col.conns") }}</th>
            <th class="num">{{ t("net.col.tcp") }}</th>
            <th class="num">{{ t("net.col.udp") }}</th>
            <th class="num">{{ t("net.col.est") }}</th>
            <th class="num">{{ t("net.col.peers") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="g in groupedSorted" :key="g.pid" @click="search = g.name" :title="t('net.clickFilter')">
            <td class="name">
              <img v-if="procIcon(g.pid)" class="proc-icon" :src="procIcon(g.pid) ?? ''" alt="" draggable="false" />
              <span v-else class="proc-icon placeholder">{{ (g.name[0] ?? "?").toUpperCase() }}</span>
              {{ g.name }}
            </td>
            <td class="num mono strong-num">{{ g.total }}</td>
            <td class="num mono">{{ g.tcp }}</td>
            <td class="num mono">{{ g.udp }}</td>
            <td class="num mono">{{ g.established || "—" }}</td>
            <td class="num mono">{{ g.remotes || "—" }}</td>
          </tr>
          <tr v-if="groupedSorted.length === 0">
            <td colspan="6" class="none">{{ t("net.none") }}</td>
          </tr>
        </tbody>
      </table>
      <table v-else>
        <thead>
          <tr>
            <th>{{ t("net.col.proc") }}</th>
            <th class="num">{{ t("net.col.pid") }}</th>
            <th>{{ t("net.col.proto") }}</th>
            <th>{{ t("net.col.local") }}</th>
            <th>{{ t("net.col.remote") }}</th>
            <th>{{ t("net.col.state") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="(c, i) in rows.slice(0, 400)" :key="`${c.protocol}-${c.local}-${c.remote}-${c.pid}-${i}`">
            <td class="name" :title="procName(c.pid)">
              <img v-if="procIcon(c.pid)" class="proc-icon" :src="procIcon(c.pid) ?? ''" alt="" draggable="false" />
              <span v-else class="proc-icon placeholder">{{ (procName(c.pid)[0] ?? "?").toUpperCase() }}</span>
              {{ procName(c.pid) }}
            </td>
            <td class="num mono">{{ c.pid }}</td>
            <td>
              <span class="proto" :class="c.protocol.startsWith('TCP') ? 'tcp' : 'udp'">{{ c.protocol }}</span>
            </td>
            <td class="mono addr">{{ c.local }}</td>
            <td class="mono addr">{{ c.remote }}</td>
            <td>
              <span class="state" :style="{ color: stateColor(c.state) }">{{ c.state }}</span>
            </td>
          </tr>
          <tr v-if="rows.length === 0">
            <td colspan="6" class="none">{{ t("net.none") }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="viewMode === 'list' && rows.length > 400" class="more">{{ t("net.more") }}</div>
    </div>
  </div>
</template>

<style scoped>
/* 表格页：flex 列撑满剩余高度，滚动只发生在表格卡内部 */
.page {
  height: 100%;
  display: flex;
  flex-direction: column;
}
.table-page {
  flex: 1;
  min-height: 0;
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
  width: 19%;
}
thead th:nth-child(2) {
  width: 7%;
}
thead th:nth-child(3) {
  width: 8%;
}
thead th:nth-child(4) {
  width: 26%;
}
thead th:nth-child(5) {
  width: 26%;
}
thead th:nth-child(6) {
  width: 14%;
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
td.name {
  font-weight: 500;
}
.proc-icon {
  display: inline-block;
  width: 14px;
  height: 14px;
  border-radius: 3px;
  object-fit: contain;
  vertical-align: -2.5px;
  margin-right: 7px;
}
.proc-icon.placeholder {
  text-align: center;
  background: var(--bg-inset);
  color: var(--text-2);
  font-size: 8.5px;
  font-weight: 600;
  line-height: 14px;
}
.proto {
  font-family: var(--font-mono);
  font-size: 10.5px;
  border-radius: 3px;
  padding: 1px 6px;
  font-weight: 600;
}
.proto.tcp {
  color: var(--accent);
  background: var(--accent-soft);
}
.proto.udp {
  color: var(--text-2);
  background: var(--bg-inset);
  border: 1px solid var(--line);
}
.mono {
  font-family: var(--font-mono);
  font-size: 11.5px;
}
.addr {
  font-variant-numeric: tabular-nums;
}
.state {
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
}
.num,
th.num {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.strong-num {
  font-weight: 600;
  color: var(--text-1);
}
tbody tr.cursor {
  cursor: default;
}
.none {
  text-align: center;
  color: var(--text-3);
  padding: 44px 0 !important;
}
.more {
  text-align: center;
  color: var(--text-3);
  font-size: 11.5px;
  padding-top: 8px;
}
</style>
