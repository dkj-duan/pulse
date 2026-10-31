<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { ProcInfo } from "../types";
import { store } from "../store";
import { fmtBytes, fmtSpeed, pctColor } from "../utils";

type SortKey = "cpu" | "mem" | "disk";

const SORTS: { key: SortKey; label: string }[] = [
  { key: "cpu", label: "CPU" },
  { key: "mem", label: "内存" },
  { key: "disk", label: "磁盘" },
];

const procs = ref<ProcInfo[]>([]);
const sortBy = ref<SortKey>("cpu");
const search = ref("");
const confirmPid = ref<number | null>(null);
const error = ref("");
const iconCache = reactive(new Map<string, string | null>());
const expanded = ref(new Set<number>());
let timer: ReturnType<typeof setInterval> | null = null;

async function refresh(): Promise<void> {
  if (typeof document !== "undefined" && document.hidden) return;
  try {
    procs.value = await invoke<ProcInfo[]>("get_processes", {
      sortBy: sortBy.value,
      desc: true,
    });
    error.value = "";
  } catch (e) {
    error.value = String(e);
  }
}

onMounted(() => {
  refresh();
  timer = setInterval(refresh, 2000);
});
onBeforeUnmount(() => {
  if (timer) clearInterval(timer);
});

function toggle(pid: number): void {
  const next = new Set(expanded.value);
  if (next.has(pid)) next.delete(pid);
  else next.add(pid);
  expanded.value = next;
}

/* ---------------- 占用值指数平滑：让排序不再随采样抖动 ---------------- */

interface Vals {
  cpu: number;
  mem: number;
  disk: number;
}

const ownSmooth = ref(new Map<number, Vals>());

watch(procs, (list) => {
  const m = new Map(ownSmooth.value);
  for (const p of list) {
    const cur: Vals = { cpu: p.cpu, mem: p.mem, disk: p.diskRead + p.diskWrite };
    const prev = m.get(p.pid);
    m.set(
      p.pid,
      prev
        ? {
            cpu: prev.cpu * 0.6 + cur.cpu * 0.4,
            mem: prev.mem * 0.6 + cur.mem * 0.4,
            disk: prev.disk * 0.6 + cur.disk * 0.4,
          }
        : cur
    );
  }
  if (m.size > 3000) {
    const keep = new Set(list.map((p) => p.pid));
    for (const k of [...m.keys()]) if (!keep.has(k)) m.delete(k);
  }
  ownSmooth.value = m;
});

/* ---------------- 树结构 + 子树聚合（原始值） ---------------- */

const tree = computed(() => {
  const byid = new Map<number, ProcInfo>();
  for (const p of procs.value) byid.set(p.pid, p);
  const kids = new Map<number, ProcInfo[]>();
  for (const p of procs.value) {
    if (p.parentPid != null && p.parentPid !== p.pid && byid.has(p.parentPid)) {
      const arr = kids.get(p.parentPid) ?? [];
      arr.push(p);
      kids.set(p.parentPid, arr);
    }
  }
  // 子树聚合（含进程数），带环保护
  const agg = new Map<number, { cpu: number; mem: number; disk: number; size: number }>();
  const inProgress = new Set<number>();
  const calc = (p: ProcInfo): { cpu: number; mem: number; disk: number; size: number } => {
    const cached = agg.get(p.pid);
    if (cached) return cached;
    if (inProgress.has(p.pid)) return { cpu: p.cpu, mem: p.mem, disk: p.diskRead + p.diskWrite, size: 1 };
    inProgress.add(p.pid);
    let cpu = p.cpu;
    let mem = p.mem;
    let disk = p.diskRead + p.diskWrite;
    let size = 1;
    for (const c of kids.get(p.pid) ?? []) {
      const t = calc(c);
      cpu += t.cpu;
      mem += t.mem;
      disk += t.disk;
      size += t.size;
    }
    inProgress.delete(p.pid);
    const v = { cpu, mem, disk, size };
    agg.set(p.pid, v);
    return v;
  };
  for (const p of procs.value) calc(p);
  return { byid, kids, agg };
});

/* ---------------- 应用 = 拥有可见窗口、且祖先没有窗口进程的进程 ---------------- */

const appRoots = computed<ProcInfo[]>(() => {
  const { byid } = tree.value;
  const win = new Set(procs.value.filter((p) => p.hasWindow).map((p) => p.pid));
  const roots: ProcInfo[] = [];
  for (const p of procs.value) {
    if (!win.has(p.pid)) continue;
    let cur = p.parentPid;
    let ancestorIsApp = false;
    const seen = new Set<number>();
    while (cur != null && byid.has(cur) && !seen.has(cur)) {
      seen.add(cur);
      if (win.has(cur)) {
        ancestorIsApp = true;
        break;
      }
      cur = byid.get(cur)!.parentPid;
    }
    if (!ancestorIsApp) roots.push(p);
  }
  return roots;
});

const appMembers = computed(() => {
  const { kids } = tree.value;
  const members = new Set<number>();
  const walk = (pid: number): void => {
    if (members.has(pid)) return;
    members.add(pid);
    for (const c of kids.get(pid) ?? []) walk(c.pid);
  };
  for (const root of appRoots.value) walk(root.pid);
  return members;
});

/* 应用分组聚合值的平滑（排序稳定） */
const appSmooth = ref(new Map<number, Vals>());

watch([appRoots, tree], () => {
  const { agg } = tree.value;
  const m = new Map(appSmooth.value);
  for (const root of appRoots.value) {
    const raw = agg.get(root.pid) ?? { cpu: root.cpu, mem: root.mem, disk: root.diskRead + root.diskWrite, size: 1 };
    const prev = m.get(root.pid);
    m.set(
      root.pid,
      prev
        ? {
            cpu: prev.cpu * 0.6 + raw.cpu * 0.4,
            mem: prev.mem * 0.6 + raw.mem * 0.4,
            disk: prev.disk * 0.6 + raw.disk * 0.4,
          }
        : { cpu: raw.cpu, mem: raw.mem, disk: raw.disk }
    );
  }
  if (m.size > 500) {
    const keep = new Set(appRoots.value.map((r) => r.pid));
    for (const k of [...m.keys()]) if (!keep.has(k)) m.delete(k);
  }
  appSmooth.value = m;
});

/* ---------------- 行构建 ---------------- */

interface Row {
  p: ProcInfo;
  depth: number;
  childCount: number;
  isApp: boolean;
  groupSize: number;
  display: Vals;
}

const searching = computed(() => search.value.trim().length > 0);

function ownVals(p: ProcInfo): Vals {
  return ownSmooth.value.get(p.pid) ?? { cpu: p.cpu, mem: p.mem, disk: p.diskRead + p.diskWrite };
}

const sortValOf = (d: Vals): number =>
  sortBy.value === "cpu" ? d.cpu : sortBy.value === "mem" ? d.mem : d.disk;

const appRows = computed<Row[]>(() => {
  const { kids, agg } = tree.value;
  const sorted = [...appRoots.value].sort((a, b) => {
    const da = appSmooth.value.get(a.pid);
    const db = appSmooth.value.get(b.pid);
    return (db?.[sortBy.value] ?? 0) - (da?.[sortBy.value] ?? 0);
  });
  const rows: Row[] = [];
  for (const root of sorted) {
    const d =
      appSmooth.value.get(root.pid) ??
      ({ cpu: root.cpu, mem: root.mem, disk: root.diskRead + root.diskWrite } as Vals);
    const size = agg.get(root.pid)?.size ?? 1;
    rows.push({ p: root, depth: 0, childCount: size - 1, isApp: true, groupSize: size, display: d });
    if (expanded.value.has(root.pid)) {
      const walk = (pid: number, depth: number): void => {
        for (const c of kids.get(pid) ?? []) {
          rows.push({
            p: c,
            depth,
            childCount: (kids.get(c.pid) ?? []).length,
            isApp: false,
            groupSize: 1,
            display: ownVals(c),
          });
          walk(c.pid, depth + 1);
        }
      };
      walk(root.pid, 1);
    }
  }
  return rows;
});

const bgRows = computed<Row[]>(() => {
  const { kids } = tree.value;
  const members = appMembers.value;
  const inBg = procs.value.filter((p) => !members.has(p.pid));
  const bgSet = new Set(inBg.map((p) => p.pid));
  const roots = inBg.filter((p) => p.parentPid == null || !bgSet.has(p.parentPid));
  const sorter = (a: ProcInfo, b: ProcInfo): number =>
    sortValOf(ownVals(b)) - sortValOf(ownVals(a));
  roots.sort(sorter);
  const rows: Row[] = [];
  const walk = (p: ProcInfo, depth: number): void => {
    const kk = (kids.get(p.pid) ?? []).filter((c) => bgSet.has(c.pid)).sort(sorter);
    rows.push({ p, depth, childCount: kk.length, isApp: false, groupSize: 1, display: ownVals(p) });
    if (kk.length && expanded.value.has(p.pid)) {
      for (const c of kk) walk(c, depth + 1);
    }
  };
  for (const r of roots) walk(r, 0);
  return rows;
});

const searchRows = computed<Row[]>(() => {
  const q = search.value.trim().toLowerCase();
  if (!q) return [];
  return procs.value
    .filter((p) => p.name.toLowerCase().includes(q) || String(p.pid).includes(q))
    .map((p) => ({
      p,
      depth: 0,
      childCount: (tree.value.kids.get(p.pid) ?? []).length,
      isApp: false,
      groupSize: 1,
      display: ownVals(p),
    }));
});

const rows = computed<Row[]>(() => (searching.value ? searchRows.value : appRows.value));
const bgVisible = computed(() => !searching.value);

/* ---------------- 图标懒加载 ---------------- */

watch(rows, async (r) => {
  const missing: string[] = [];
  for (const row of r) {
    const path = row.p.path;
    if (path && !iconCache.has(path) && !missing.includes(path)) missing.push(path);
  }
  if (missing.length === 0) return;
  for (const m of missing) iconCache.set(m, null);
  try {
    const res = await invoke<Record<string, string | null>>("get_icons", { paths: missing });
    for (const [k, v] of Object.entries(res)) iconCache.set(k, v ?? null);
  } catch {
    for (const m of missing) iconCache.set(m, null);
  }
});

const visibleRows = computed(() => rows.value.slice(0, 400));

/* ---------------- 其他 ---------------- */

const totals = computed(() => ({
  cpu: store.latest?.cpuTotal ?? 0,
  mem: store.latest?.memUsed ?? 0,
  disk: store.latest?.diskReadBps ?? 0,
}));

async function kill(pid: number): Promise<void> {
  try {
    const ok = await invoke<boolean>("kill_process", { pid });
    if (!ok) error.value = `结束进程 ${pid} 失败（可能权限不足）`;
  } catch (e) {
    error.value = String(e);
  } finally {
    confirmPid.value = null;
    refresh();
  }
}

function tint(t: number): string {
  const p = Math.max(0, Math.min(1, t)) * 34;
  return `color-mix(in srgb, var(--accent) ${p.toFixed(0)}%, transparent)`;
}

function heatCpu(v: number): string {
  return tint(v / 60);
}
function heatMem(bytes: number): string {
  const total = store.latest?.memTotal ?? 1;
  return tint(bytes / total);
}
function heatDisk(v: number): string {
  return tint(v / 2_000_000);
}
</script>

<template>
  <div class="page rise">
    <div class="page-head">
      <div>
        <h1>进程</h1>
        <p class="sub">
          {{ procs.length }} 个进程 · {{ appRows.length }} 个应用 · 点击 ▸ 展开 · 位置变化自动平滑过渡
        </p>
      </div>
      <div class="page-head-right">
        <input v-model="search" class="search" type="text" placeholder="搜索进程名或 PID…" />
        <div class="seg">
          <button
            v-for="s in SORTS"
            :key="s.key"
            :class="{ active: sortBy === s.key }"
            @click="sortBy = s.key"
          >
            {{ s.label }}
          </button>
        </div>
      </div>
    </div>

    <div v-if="error" class="error">{{ error }}</div>

    <section v-if="!searching || searchRows.length > 0" class="group-card">
      <div class="group-head">
        <svg viewBox="0 0 24 24" class="g-icon"><rect x="3" y="4" width="18" height="14" rx="2" fill="none" stroke="currentColor" stroke-width="1.7" /><path d="M9 21 h6" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" /></svg>
        <span class="g-title">{{ searching ? "搜索结果" : "应用" }}</span>
        <span class="g-count">{{ searching ? rows.length : appRows.length }}</span>
      </div>
      <table>
        <thead>
          <tr>
            <th>名称</th>
            <th class="num" :title="`总 CPU ${totals.cpu.toFixed(1)}%`">CPU</th>
            <th class="num" :title="`已用 ${fmtBytes(totals.mem)}`">内存</th>
            <th class="num" :title="`全盘 ${fmtSpeed(totals.disk)}`">磁盘</th>
            <th class="op"></th>
          </tr>
        </thead>
        <TransitionGroup tag="tbody" name="row">
          <tr
            v-for="row in visibleRows"
            :key="row.p.pid"
            :class="{ danger: confirmPid === row.p.pid, app: row.isApp }"
          >
            <td class="name" :title="row.p.path ?? row.p.name">
              <div class="name-cell" :style="{ marginLeft: `${row.depth * 20}px` }">
                <button v-if="row.childCount" class="caret" title="展开 / 折叠" @click="toggle(row.p.pid)">
                  <svg viewBox="0 0 12 12" :class="{ open: expanded.has(row.p.pid) }">
                    <path d="M4 2 L9 6 L4 10" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
                  </svg>
                </button>
                <span v-else class="caret-space"></span>
                <img
                  v-if="row.p.path && iconCache.get(row.p.path)"
                  class="proc-icon"
                  :src="iconCache.get(row.p.path) ?? ''"
                  alt=""
                  draggable="false"
                />
                <span v-else class="proc-icon placeholder">{{ (row.p.name[0] ?? "?").toUpperCase() }}</span>
                <span class="proc-name" :class="{ strong: row.isApp || row.childCount > 0 }">{{ row.p.name }}</span>
                <span v-if="row.isApp && row.groupSize > 1" class="child-count">({{ row.groupSize }})</span>
              </div>
            </td>
            <td class="num">
              <span class="heat" :style="{ background: heatCpu(row.display.cpu), color: pctColor(row.display.cpu) }">
                {{ row.display.cpu.toFixed(1) }}%
              </span>
            </td>
            <td class="num">
              <span class="heat" :style="{ background: heatMem(row.p.mem) }">{{ fmtBytes(row.p.mem) }}</span>
            </td>
            <td class="num">
              <span class="heat" :style="{ background: heatDisk(row.display.disk) }">{{ fmtSpeed(row.display.disk) }}</span>
            </td>
            <td class="op">
              <template v-if="confirmPid === row.p.pid">
                <button class="btn danger" @click="kill(row.p.pid)">确认结束</button>
                <button class="btn" @click="confirmPid = null">取消</button>
              </template>
              <button v-else class="btn" @click="confirmPid = row.p.pid">结束</button>
            </td>
          </tr>
        </TransitionGroup>
      </table>
      <div v-if="visibleRows.length === 0" class="none">没有匹配的进程</div>
    </section>

    <section v-if="bgVisible" class="group-card">
      <div class="group-head">
        <svg viewBox="0 0 24 24" class="g-icon"><path d="M12 3 v4 M12 17 v4 M3 12 h4 M17 12 h4 M5.6 5.6 l2.8 2.8 M15.6 15.6 l2.8 2.8 M18.4 5.6 l-2.8 2.8 M8.4 15.6 l-2.8 2.8" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" /><circle cx="12" cy="12" r="3.2" fill="none" stroke="currentColor" stroke-width="1.7" /></svg>
        <span class="g-title">后台进程</span>
        <span class="g-count">{{ bgRows.length }}</span>
      </div>
      <table>
        <thead>
          <tr>
            <th>名称</th>
            <th class="num">CPU</th>
            <th class="num">内存</th>
            <th class="num">磁盘</th>
            <th class="op"></th>
          </tr>
        </thead>
        <TransitionGroup tag="tbody" name="row">
          <tr
            v-for="row in bgRows.slice(0, 400)"
            :key="row.p.pid"
            :class="{ danger: confirmPid === row.p.pid }"
          >
            <td class="name" :title="row.p.path ?? row.p.name">
              <div class="name-cell" :style="{ marginLeft: `${row.depth * 20}px` }">
                <button v-if="row.childCount" class="caret" title="展开 / 折叠" @click="toggle(row.p.pid)">
                  <svg viewBox="0 0 12 12" :class="{ open: expanded.has(row.p.pid) }">
                    <path d="M4 2 L9 6 L4 10" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
                  </svg>
                </button>
                <span v-else class="caret-space"></span>
                <img
                  v-if="row.p.path && iconCache.get(row.p.path)"
                  class="proc-icon"
                  :src="iconCache.get(row.p.path) ?? ''"
                  alt=""
                  draggable="false"
                />
                <span v-else class="proc-icon placeholder">{{ (row.p.name[0] ?? "?").toUpperCase() }}</span>
                <span class="proc-name" :class="{ strong: row.childCount > 0 }">{{ row.p.name }}</span>
                <span v-if="row.childCount" class="child-count">({{ row.childCount }})</span>
              </div>
            </td>
            <td class="num">
              <span class="heat" :style="{ background: heatCpu(row.display.cpu), color: pctColor(row.display.cpu) }">
                {{ row.display.cpu.toFixed(1) }}%
              </span>
            </td>
            <td class="num">
              <span class="heat" :style="{ background: heatMem(row.p.mem) }">{{ fmtBytes(row.p.mem) }}</span>
            </td>
            <td class="num">
              <span class="heat" :style="{ background: heatDisk(row.display.disk) }">{{ fmtSpeed(row.display.disk) }}</span>
            </td>
            <td class="op">
              <template v-if="confirmPid === row.p.pid">
                <button class="btn danger" @click="kill(row.p.pid)">确认结束</button>
                <button class="btn" @click="confirmPid = null">取消</button>
              </template>
              <button v-else class="btn" @click="confirmPid = row.p.pid">结束</button>
            </td>
          </tr>
        </TransitionGroup>
      </table>
      <div v-if="bgRows.length === 0" class="none">没有后台进程</div>
      <div v-if="bgRows.length > 400" class="more">后台进程过多，仅显示前 400 个</div>
    </section>
  </div>
</template>

<style scoped>
.search {
  width: 230px;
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
.error {
  background: color-mix(in srgb, var(--red) 12%, var(--bg-card));
  border: 1px solid color-mix(in srgb, var(--red) 30%, transparent);
  color: var(--red);
  border-radius: 10px;
  padding: 8px 14px;
  font-size: 12px;
  margin-bottom: 12px;
}

.group-card {
  background: var(--bg-card);
  border: 1px solid var(--border-card);
  border-radius: 14px;
  box-shadow: var(--shadow-card);
  margin-bottom: 14px;
  overflow: hidden;
}
.group-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 16px 10px;
}
.g-icon {
  width: 15px;
  height: 15px;
  color: var(--accent);
}
.g-title {
  font-size: 13px;
  font-weight: 700;
}
.g-count {
  font-size: 11px;
  font-weight: 600;
  color: var(--accent);
  background: var(--accent-soft);
  border-radius: 20px;
  padding: 1px 8px;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}
thead th {
  color: var(--text-2);
  font-weight: 500;
  font-size: 11.5px;
  text-align: left;
  padding: 7px 16px;
  border-top: 1px solid var(--separator);
  border-bottom: 1px solid var(--separator);
  background: color-mix(in srgb, var(--bg-inset) 45%, transparent);
}
tbody td {
  padding: 5px 16px;
  border-bottom: 1px solid var(--separator);
  color: var(--text-1);
}
tbody tr:last-child td {
  border-bottom: none;
}
tbody tr {
  transition: background 0.15s;
}
tbody tr:hover {
  background: var(--bg-hover);
}
tbody tr.app td {
  padding-top: 7px;
  padding-bottom: 7px;
}
tbody tr.danger {
  background: color-mix(in srgb, var(--red) 8%, var(--bg-card));
}

/* FLIP 行位移动画 */
.row-move {
  transition: transform 0.55s cubic-bezier(0.22, 1, 0.36, 1);
}
.row-enter-active {
  transition: opacity 0.3s ease, transform 0.3s cubic-bezier(0.22, 1, 0.36, 1);
}
.row-enter-from {
  opacity: 0;
  transform: translateX(-10px);
}
.row-leave-active {
  transition: opacity 0.12s ease;
}
.row-leave-to {
  opacity: 0;
}

td.name {
  max-width: 320px;
}
.name-cell {
  display: flex;
  align-items: center;
  gap: 7px;
  min-height: 24px;
  overflow: hidden;
  white-space: nowrap;
}
.caret {
  flex: 0 0 16px;
  width: 16px;
  height: 16px;
  border: none;
  background: transparent;
  color: var(--text-3);
  border-radius: 4px;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: default;
  padding: 0;
  transition: background 0.15s, color 0.15s;
}
.caret:hover {
  background: var(--bg-active);
  color: var(--text-1);
}
.caret svg {
  width: 10px;
  height: 10px;
  transition: transform 0.2s cubic-bezier(0.22, 1, 0.36, 1);
}
.caret svg.open {
  transform: rotate(90deg);
}
.caret-space {
  flex: 0 0 16px;
  width: 16px;
}
.proc-icon {
  flex: 0 0 16px;
  width: 16px;
  height: 16px;
  border-radius: 4px;
  object-fit: contain;
}
.proc-icon.placeholder {
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-inset);
  color: var(--text-2);
  font-size: 9px;
  font-weight: 600;
}
.proc-name {
  overflow: hidden;
  text-overflow: ellipsis;
}
.proc-name.strong {
  font-weight: 600;
}
.child-count {
  color: var(--text-3);
  font-size: 11px;
}
.num,
th.num {
  text-align: right;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
th.num {
  min-width: 88px;
}
.heat {
  display: inline-block;
  min-width: 74px;
  padding: 3px 8px;
  border-radius: 6px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  transition: background 0.4s ease, color 0.4s ease;
}
.op,
th.op {
  text-align: right;
  white-space: nowrap;
  width: 96px;
}
.op .btn {
  margin-left: 6px;
}
.none {
  text-align: center;
  color: var(--text-3);
  padding: 32px 0;
  font-size: 12.5px;
}
.more {
  text-align: center;
  color: var(--text-3);
  font-size: 12px;
  padding: 10px 0 12px;
}
</style>
