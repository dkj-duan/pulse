<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { ConnInfo, ProcInfo } from "../types";

const conns = ref<ConnInfo[]>([]);
const procMap = ref(new Map<number, ProcInfo>());
const iconMap = ref(new Map<string, string | null>());
const search = ref("");
const establishedOnly = ref(false);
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
  if (state === "ESTABLISHED") return "#34c759";
  if (state === "LISTENING") return "#007aff";
  if (state === "TIME_WAIT" || state === "CLOSE_WAIT") return "#ff9f0a";
  return "#8e8e93";
}
</script>

<template>
  <div class="page rise">
    <div class="page-head">
      <div>
        <h1>网络连接</h1>
        <p class="sub">每 3 秒刷新 · 长地址自动省略显示</p>
      </div>
      <div class="page-head-right">
        <input v-model="search" class="search" type="text" placeholder="搜索 IP / 端口 / 进程 / 状态…" />
        <div class="seg">
          <button :class="{ active: !establishedOnly }" @click="establishedOnly = false">全部</button>
          <button :class="{ active: establishedOnly }" @click="establishedOnly = true">仅已建立</button>
        </div>
      </div>
    </div>

    <div class="table-card">
      <div class="group-head">
        <svg viewBox="0 0 24 24" class="g-icon">
          <circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="1.7" />
          <path d="M3 12 h18 M12 3 c2.8 3.2 2.8 14.8 0 18 c-2.8 -3.2 -2.8 -14.8 0 -18" fill="none" stroke="currentColor" stroke-width="1.7" />
        </svg>
        <span class="g-title">连接</span>
        <span class="g-count">{{ conns.length }}</span>
        <span class="g-sub">{{ establishedCount }} 个已建立 · 每 3 秒刷新</span>
      </div>
      <table>
        <thead>
          <tr>
            <th>进程</th>
            <th class="num">PID</th>
            <th>协议</th>
            <th>本地地址</th>
            <th>远程地址</th>
            <th>状态</th>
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
            <td colspan="6" class="none">没有匹配的连接</td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="rows.length > 400" class="more">仅显示前 400 条，请用搜索缩小范围</div>
  </div>
</template>

<style scoped>
.search {
  width: 240px;
  background: var(--bg-inset);
  border: 1px solid transparent;
  border-radius: 8px;
  color: var(--text-1);
  font-size: 12.5px;
  font-family: inherit;
  padding: 6px 12px;
  outline: none;
  transition: all 0.15s;
}
.search::placeholder {
  color: var(--text-3);
}
.search:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
  background: var(--bg-card);
}
.table-card {
  background: var(--bg-card);
  border: 1px solid var(--border-card);
  border-radius: 14px;
  box-shadow: var(--shadow-card);
  overflow-x: hidden;
  overflow-y: auto;
  height: calc(100vh - 196px);
}
table {
  width: 100%;
  table-layout: fixed;
  border-collapse: collapse;
  font-size: 12.5px;
}
thead th:nth-child(1) {
  width: 20%;
}
thead th:nth-child(2) {
  width: 8%;
}
thead th:nth-child(3) {
  width: 9%;
}
thead th:nth-child(4) {
  width: 25%;
}
thead th:nth-child(5) {
  width: 25%;
}
thead th:nth-child(6) {
  width: 13%;
}
tbody td {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
thead th {
  position: sticky;
  top: 0;
  background: var(--bg-card);
  color: var(--text-2);
  font-weight: 500;
  font-size: 11.5px;
  text-align: left;
  padding: 11px 16px;
  border-bottom: 1px solid var(--separator);
  z-index: 1;
}
tbody td {
  padding: 6px 16px;
  border-bottom: 1px solid var(--separator);
  color: var(--text-1);
}
tbody tr:last-child td {
  border-bottom: none;
}
tbody tr:hover {
  background: var(--bg-hover);
}
td.name {
  font-weight: 500;
  max-width: 220px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.proc-icon {
  display: inline-block;
  width: 15px;
  height: 15px;
  border-radius: 4px;
  object-fit: contain;
  vertical-align: -3px;
  margin-right: 8px;
}
.proc-icon.placeholder {
  text-align: center;
  background: var(--bg-inset);
  color: var(--text-2);
  font-size: 9px;
  font-weight: 600;
  line-height: 15px;
}
.proto {
  font-size: 11px;
  border-radius: 6px;
  padding: 2px 8px;
  font-weight: 600;
}
.proto.tcp {
  color: var(--accent);
  background: var(--accent-soft);
}
.proto.udp {
  color: var(--purple, #af52de);
  background: color-mix(in srgb, var(--purple, #af52de) 12%, transparent);
}
.mono {
  font-family: ui-monospace, "SF Mono", Consolas, monospace;
  font-size: 11.5px;
}
.addr {
  font-variant-numeric: tabular-nums;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.state {
  font-size: 11.5px;
  font-weight: 600;
}
.num,
th.num {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.none {
  text-align: center;
  color: var(--text-3);
  padding: 44px 0 !important;
}
.more {
  text-align: center;
  color: var(--text-3);
  font-size: 12px;
  padding-top: 10px;
}
</style>
