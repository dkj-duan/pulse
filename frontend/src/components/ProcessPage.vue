<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { Menu, MenuItem } from "@tauri-apps/api/menu";
import type { ProcInfo } from "../types";
import { store } from "../store";
import { fmtBytes, fmtSpeed, pctColor } from "../utils";
import { t } from "../i18n";
import Seg from "./Seg.vue";

type SortKey = "cpu" | "mem" | "disk" | "net";

const SORTS: { key: SortKey; label: string }[] = [
  { key: "cpu", label: "CPU" },
  { key: "mem", label: "内存" },
  { key: "disk", label: "磁盘" },
  { key: "net", label: "网络" },
];
const sortOptions = computed(() => SORTS.map((s) => ({ value: s.key, label: t(`proc.sort.${s.key}`) })));

/* 每进程网速:管理员走 ETW(全量),普通权限仅统计 TCP */
const etwActive = ref(false);
const netAvail = ref(true);

const procs = ref<ProcInfo[]>([]);
const sortBy = ref<SortKey>("cpu");
const search = ref("");
const confirmPid = ref<number | null>(null);
const error = ref("");
/* 已被暂停的进程（NtSuspendProcess，前端记账用于菜单文案与标记） */
const suspended = ref(new Set<number>());

/* 行右键菜单：打开文件位置 / 暂停恢复 / 结束进程 / 结束进程树 */
async function showMenu(e: MouseEvent, row: Row): Promise<void> {
  e.preventDefault();
  const items = [];
  if (row.p.path) {
    items.push(
      await MenuItem.new({
        text: t("common.openLocation"),
        action: () => {
          void invoke("open_file_location", { path: row.p.path }).catch((err) => (error.value = String(err)));
        },
      })
    );
  }
  const isSus = suspended.value.has(row.p.pid);
  items.push(
    await MenuItem.new({
      text: isSus ? t("common.resume") : t("common.pause"),
      action: () => {
        void invoke(isSus ? "resume_process" : "suspend_process", { pid: row.p.pid })
          .then(() => {
            const next = new Set(suspended.value);
            if (isSus) next.delete(row.p.pid);
            else next.add(row.p.pid);
            suspended.value = next;
          })
          .catch((err) => (error.value = String(err)));
      },
    })
  );
  items.push(
    await MenuItem.new({
      text: t("common.kill"),
      action: () => {
        confirmPid.value = row.p.pid;
      },
    })
  );
  items.push(
    await MenuItem.new({
      text: t("common.killTree"),
      action: () => {
        void invoke("kill_process_tree", { pid: row.p.pid })
          .then(() => refresh())
          .catch((err) => (error.value = String(err)));
      },
    })
  );
  const menu = await Menu.new({ items });
  void menu.popup();
}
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
  void invoke<boolean>("nettrace_available")
    .then((v) => (etwActive.value = v))
    .catch(() => {});
  loadConns();
  connTimer = setInterval(loadConns, 5000);
});
let connTimer: ReturnType<typeof setInterval> | null = null;
const connPorts = ref(new Map<number, Set<number>>()); // 端口 -> 占用它的 pid 集合
const procPorts = ref(new Map<number, number[]>()); // pid -> 端口列表(监听在前,供端口列显示)

async function loadConns(): Promise<void> {
  try {
    const conns = await invoke<
      { pid: number; local: string; remote: string; state: string }[]
    >("get_netstat_connections");
    const map = new Map<number, Set<number>>();
    const byPid = new Map<number, Set<number>>();
    const listening = new Map<number, Set<number>>();
    for (const c of conns) {
      const localPort = Number(c.local.split(":").pop());
      const remotePort = Number(c.remote.split(":").pop());
      for (const port of [localPort, remotePort]) {
        if (!port) continue;
        let set = map.get(port);
        if (!set) {
          set = new Set();
          map.set(port, set);
        }
        set.add(c.pid);
        let ps = byPid.get(c.pid);
        if (!ps) {
          ps = new Set();
          byPid.set(c.pid, ps);
        }
        ps.add(port);
      }
      if (c.state === "LISTENING" && localPort) {
        let ls = listening.get(c.pid);
        if (!ls) {
          ls = new Set();
          listening.set(c.pid, ls);
        }
        ls.add(localPort);
      }
    }
    connPorts.value = map;
    const merged = new Map<number, number[]>();
    for (const [pid, ps] of byPid) {
      const ls = listening.get(pid);
      merged.set(pid, [
        ...([...(ls ?? [])].sort((a, b) => a - b)),
        ...([...ps].filter((q) => !ls?.has(q)).sort((a, b) => a - b)),
      ]);
    }
    procPorts.value = merged;
  } catch (e) {
    error.value = "连接表加载失败: " + String(e);
  }
}
/* 端口列:最多展示 3 个,余量以 +N 汇总,悬停看全量 */
const PORTS_MAX = 3;

function portsOf(pid: number): number[] {
  return procPorts.value.get(pid) ?? [];
}

function fmtPorts(pid: number): string {
  const list = portsOf(pid);
  if (list.length === 0) return "";
  const head = list.slice(0, PORTS_MAX).join(", ");
  return list.length > PORTS_MAX ? `${head} +${list.length - PORTS_MAX}` : head;
}

onBeforeUnmount(() => {
  if (connTimer) clearInterval(connTimer);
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
  net: number;
}

const ownSmooth = ref(new Map<number, Vals>());

watch(procs, (list) => {
  const m = new Map(ownSmooth.value);
  for (const p of list) {
    const cur: Vals = {
      cpu: p.cpu,
      mem: p.mem,
      disk: p.diskRead + p.diskWrite,
      net: p.netRx + p.netTx,
    };
    const prev = m.get(p.pid);
    m.set(
      p.pid,
      prev
        ? {
            cpu: prev.cpu * 0.6 + cur.cpu * 0.4,
            mem: prev.mem * 0.6 + cur.mem * 0.4,
            disk: prev.disk * 0.6 + cur.disk * 0.4,
            net: prev.net * 0.6 + cur.net * 0.4,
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

/* 有可见窗口的进程 = 独立应用(任务管理器同规则,不看祖先) */
const windowSet = computed(() => new Set(procs.value.filter((p) => p.hasWindow).map((p) => p.pid)));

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
  const agg = new Map<number, { cpu: number; mem: number; disk: number; net: number; size: number }>();
  const inProgress = new Set<number>();
  const calc = (
    p: ProcInfo
  ): { cpu: number; mem: number; disk: number; net: number; size: number } => {
    const cached = agg.get(p.pid);
    if (cached) return cached;
    if (inProgress.has(p.pid))
      return {
        cpu: p.cpu,
        mem: p.mem,
        disk: p.diskRead + p.diskWrite,
        net: p.netRx + p.netTx,
        size: 1,
      };
    inProgress.add(p.pid);
    let cpu = p.cpu;
    let mem = p.mem;
    let disk = p.diskRead + p.diskWrite;
    let net = p.netRx + p.netTx;
    let size = 1;
    for (const c of kids.get(p.pid) ?? []) {
      const t = calc(c);
      cpu += t.cpu;
      mem += t.mem;
      disk += t.disk;
      net += t.net;
      size += t.size;
    }
    inProgress.delete(p.pid);
    const v = { cpu, mem, disk, net, size };
    agg.set(p.pid, v);
    return v;
  };
  for (const p of procs.value) calc(p);
  return { byid, kids, agg };
});

/* ---------------- 应用 = 拥有可见顶层窗口的进程(任务管理器同规则,不看祖先) ---------------- */

const appRoots = computed<ProcInfo[]>(() => procs.value.filter((p) => p.hasWindow));

const appMembers = computed(() => {
  const { kids } = tree.value;
  const members = new Map<number, number>(); // pid -> 所属应用根
  for (const root of appRoots.value) {
    const walk = (pid: number): void => {
      members.set(pid, root.pid);
      for (const c of kids.get(pid) ?? []) {
        if (windowSet.value.has(c.pid)) continue; // 独立应用,不并入
        walk(c.pid);
      }
    };
    walk(root.pid);
  }
  return members;
});

/* 应用分组聚合值的平滑（排序稳定） */
const appSmooth = ref(new Map<number, Vals>());

watch([appRoots, tree], () => {
  const { agg } = tree.value;
  const m = new Map(appSmooth.value);
  for (const root of appRoots.value) {
    const raw = agg.get(root.pid) ?? {
      cpu: root.cpu,
      mem: root.mem,
      disk: root.diskRead + root.diskWrite,
      net: root.netRx + root.netTx,
      size: 1,
    };
    const prev = m.get(root.pid);
    m.set(
      root.pid,
      prev
        ? {
            cpu: prev.cpu * 0.6 + raw.cpu * 0.4,
            mem: prev.mem * 0.6 + raw.mem * 0.4,
            disk: prev.disk * 0.6 + raw.disk * 0.4,
            net: prev.net * 0.6 + raw.net * 0.4,
          }
        : { cpu: raw.cpu, mem: raw.mem, disk: raw.disk, net: raw.net }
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
  return (
    ownSmooth.value.get(p.pid) ?? {
      cpu: p.cpu,
      mem: p.mem,
      disk: p.diskRead + p.diskWrite,
      net: p.netRx + p.netTx,
    }
  );
}

const sortValOf = (d: Vals): number =>
  sortBy.value === "cpu"
    ? d.cpu
    : sortBy.value === "mem"
      ? d.mem
      : sortBy.value === "net"
        ? d.net
        : d.disk;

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
      ({
        cpu: root.cpu,
        mem: root.mem,
        disk: root.diskRead + root.diskWrite,
        net: root.netRx + root.netTx,
      } as Vals);
    const size = agg.get(root.pid)?.size ?? 1;
    rows.push({ p: root, depth: 0, childCount: size - 1, isApp: true, groupSize: size, display: d });
    if (expanded.value.has(root.pid)) {
      const walk = (pid: number, depth: number): void => {
        for (const c of kids.get(pid) ?? []) {
          if (windowSet.value.has(c.pid)) continue; // 独立应用有自己的分组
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

/* Windows 自身的系统进程(任务管理器单列一组) */
const WINDOWS_PROCS = new Set([
  "system",
  "system idle process",
  "memory compression",
  "registry",
  "secure system",
  "smss.exe",
  "csrss.exe",
  "wininit.exe",
  "winlogon.exe",
  "services.exe",
  "lsass.exe",
  "lsaiso.exe",
  "svchost.exe",
  "dwm.exe",
  "fontdrvhost.exe",
  "sihost.exe",
  "ctfmon.exe",
]);

const windowsRows = computed<Row[]>(() => {
  const members = appMembers.value;
  const list = procs.value.filter(
    (p) => !members.has(p.pid) && WINDOWS_PROCS.has(p.name.toLowerCase())
  );
  const rows: Row[] = list.map((p) => ({
    p,
    depth: 0,
    childCount: (tree.value.kids.get(p.pid) ?? []).length,
    isApp: false,
    groupSize: 1,
    display: ownVals(p),
  }));
  rows.sort((a, b) => sortValOf(b.display) - sortValOf(a.display));
  return rows;
});

const bgRows = computed<Row[]>(() => {
  const { kids } = tree.value;
  const members = appMembers.value;
  const inBg = procs.value.filter(
    (p) => !members.has(p.pid) && !WINDOWS_PROCS.has(p.name.toLowerCase())
  );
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
  // 纯数字 = PID 或端口「精确」匹配;否则按进程名子串匹配
  const isNumeric = /^\d+$/.test(q);
  const qNum = isNumeric ? Number(q) : 0;
  const portPids = isNumeric ? connPorts.value.get(qNum) : undefined; // 占用该端口的 pid 集合
  return procs.value
    .filter((p) => {
      if (isNumeric) {
        // 命中:PID 恰好等于查询值,或该进程占用了查询的端口
        return p.pid === qNum || (portPids != null && portPids.has(p.pid));
      }
      return p.name.toLowerCase().includes(q);
    })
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
</script>

<template>
  <div class="page rise">
    <header class="toolbar">
      <h1>进程</h1>
      <span class="t-sub">{{ procs.length }} · {{ appRows.length }} {{ t("common.app") }}<span v-if="!etwActive"> · {{ t("proc.netHint") }}</span></span>
      <div class="t-right">
        <input v-model="search" class="search" type="text" :placeholder="t('proc.search')" />
        <Seg v-model="sortBy" :options="sortOptions" />
      </div>
    </header>

    <div class="page-body">
    <div v-if="error" class="error">{{ error }}</div>

    <section class="group-card">
      <div class="group-head">
        <svg viewBox="0 0 24 24" class="g-icon"><rect x="3" y="4" width="18" height="14" rx="2" fill="none" stroke="currentColor" stroke-width="1.7" /><path d="M9 21 h6" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" /></svg>
        <span class="g-title">{{ searching ? t("proc.searchResults") : t("proc.apps") }}</span>
        <span class="g-count">{{ searching ? rows.length : appRows.length }}</span>
      </div>
      <table>
        <thead>
          <tr>
            <th>{{ t("common.name") }}</th>
            <th class="num" :title="`总 CPU ${totals.cpu.toFixed(1)}%`">CPU</th>
            <th class="num" :title="`已用 ${fmtBytes(totals.mem)}`">{{ t("proc.col.mem") }}</th>
            <th class="num" :title="`全盘 ${fmtSpeed(totals.disk)}`">{{ t("proc.col.disk") }}</th>
            <th v-if="netAvail" class="num">{{ t("proc.col.net") }}</th>
            <th class="ports">{{ t("proc.col.ports") }}</th>
            <th class="op"></th>
          </tr>
        </thead>
        <TransitionGroup tag="tbody" name="row">
          <tr
            v-for="row in visibleRows"
            :key="row.p.pid"
            :class="{ danger: confirmPid === row.p.pid, app: row.isApp }"
            @contextmenu="showMenu($event, row)"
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
                <span class="proc-name" :class="{ strong: row.isApp || row.childCount > 0 }">{{ (row.isApp && row.p.display) || row.p.name }}</span>
                <span v-if="suspended.has(row.p.pid)" class="paused-tag">{{ t("common.paused") }}</span>
                <span v-if="row.isApp && row.groupSize > 1" class="child-count">({{ row.groupSize }})</span>
              </div>
            </td>
            <td class="num">
              <span class="val mono" :style="{ color: pctColor(row.display.cpu) }">{{ row.display.cpu.toFixed(1) }}</span>
            </td>
            <td class="num"><span class="val mono">{{ fmtBytes(row.p.mem) }}</span></td>
            <td class="num"><span class="val mono">{{ fmtSpeed(row.display.disk) }}</span></td>
            <td v-if="netAvail" class="num"><span class="val mono">{{ fmtSpeed(row.p.netRx + row.p.netTx) }}</span></td>
            <td class="ports" :title="portsOf(row.p.pid).join(', ')">
              <span v-if="portsOf(row.p.pid).length" class="mono">{{ fmtPorts(row.p.pid) }}</span>
              <span v-else class="noport">—</span>
            </td>
            <td class="op">
              <template v-if="confirmPid === row.p.pid">
                <button class="btn danger" @click="kill(row.p.pid)">{{ t("common.killConfirm") }}</button>
                <button class="btn" @click="confirmPid = null">{{ t("common.cancel") }}</button>
              </template>
              <button v-else class="btn" @click="confirmPid = row.p.pid">{{ t("common.kill") }}</button>
            </td>
          </tr>
        </TransitionGroup>
      </table>
      <div v-if="visibleRows.length === 0" class="none">{{ t("proc.none") }}</div>
    </section>

    <section v-if="bgVisible" class="group-card">
      <div class="group-head">
        <svg viewBox="0 0 24 24" class="g-icon"><path d="M12 3 v4 M12 17 v4 M3 12 h4 M17 12 h4 M5.6 5.6 l2.8 2.8 M15.6 15.6 l2.8 2.8 M18.4 5.6 l-2.8 2.8 M8.4 15.6 l-2.8 2.8" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" /><circle cx="12" cy="12" r="3.2" fill="none" stroke="currentColor" stroke-width="1.7" /></svg>
        <span class="g-title">{{ t("common.background") }}</span>
        <span class="g-count">{{ bgRows.length }}</span>
      </div>
      <table>
        <thead>
          <tr>
            <th>{{ t("common.name") }}</th>
            <th class="num">CPU</th>
            <th class="num">{{ t("proc.col.mem") }}</th>
            <th class="num">{{ t("proc.col.disk") }}</th>
            <th v-if="netAvail" class="num">{{ t("proc.col.net") }}</th>
            <th class="ports">{{ t("proc.col.ports") }}</th>
            <th class="op"></th>
          </tr>
        </thead>
        <TransitionGroup tag="tbody" name="row">
          <tr
            v-for="row in bgRows.slice(0, 400)"
            :key="row.p.pid"
            :class="{ danger: confirmPid === row.p.pid }"
            @contextmenu="showMenu($event, row)"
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
                <span v-if="suspended.has(row.p.pid)" class="paused-tag">{{ t("common.paused") }}</span>
                <span v-if="row.childCount" class="child-count">({{ row.childCount }})</span>
              </div>
            </td>
            <td class="num">
              <span class="val mono" :style="{ color: pctColor(row.display.cpu) }">{{ row.display.cpu.toFixed(1) }}</span>
            </td>
            <td class="num"><span class="val mono">{{ fmtBytes(row.p.mem) }}</span></td>
            <td class="num"><span class="val mono">{{ fmtSpeed(row.display.disk) }}</span></td>
            <td v-if="netAvail" class="num"><span class="val mono">{{ fmtSpeed(row.p.netRx + row.p.netTx) }}</span></td>
            <td class="ports" :title="portsOf(row.p.pid).join(', ')">
              <span v-if="portsOf(row.p.pid).length" class="mono">{{ fmtPorts(row.p.pid) }}</span>
              <span v-else class="noport">—</span>
            </td>
            <td class="op">
              <template v-if="confirmPid === row.p.pid">
                <button class="btn danger" @click="kill(row.p.pid)">{{ t("common.killConfirm") }}</button>
                <button class="btn" @click="confirmPid = null">{{ t("common.cancel") }}</button>
              </template>
              <button v-else class="btn" @click="confirmPid = row.p.pid">{{ t("common.kill") }}</button>
            </td>
          </tr>
        </TransitionGroup>
      </table>
      <div v-if="bgRows.length === 0" class="none">{{ t("proc.noneBg") }}</div>
      <div v-if="bgRows.length > 400" class="more">{{ t("proc.more") }}</div>
    </section>

    <section v-if="bgVisible" class="group-card">
      <div class="group-head">
        <svg viewBox="0 0 24 24" class="g-icon"><rect x="3" y="4" width="18" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.7" /><rect x="3" y="13" width="18" height="7" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.7" /></svg>
        <span class="g-title">{{ t("proc.windows") }}</span>
        <span class="g-count">{{ windowsRows.length }}</span>
      </div>
      <table>
        <thead>
          <tr>
            <th>{{ t("common.name") }}</th>
            <th class="num">CPU</th>
            <th class="num">{{ t("proc.col.mem") }}</th>
            <th class="num">{{ t("proc.col.disk") }}</th>
            <th v-if="netAvail" class="num">{{ t("proc.col.net") }}</th>
            <th class="ports">{{ t("proc.col.ports") }}</th>
            <th class="op"></th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="row in windowsRows.slice(0, 400)"
            :key="row.p.pid"
            :class="{ danger: confirmPid === row.p.pid }"
            @contextmenu="showMenu($event, row)"
          >
            <td class="name" :title="row.p.path ?? row.p.name">
              <div class="name-cell">
                <span class="caret-space"></span>
                <img
                  v-if="row.p.path && iconCache.get(row.p.path)"
                  class="proc-icon"
                  :src="iconCache.get(row.p.path) ?? ''"
                  alt=""
                  draggable="false"
                />
                <span v-else class="proc-icon placeholder">{{ (row.p.name[0] ?? "?").toUpperCase() }}</span>
                <span class="proc-name">{{ row.p.name }}</span>
              </div>
            </td>
            <td class="num">
              <span class="val mono" :style="{ color: pctColor(row.display.cpu) }">{{ row.display.cpu.toFixed(1) }}</span>
            </td>
            <td class="num"><span class="val mono">{{ fmtBytes(row.p.mem) }}</span></td>
            <td class="num"><span class="val mono">{{ fmtSpeed(row.display.disk) }}</span></td>
            <td v-if="netAvail" class="num"><span class="val mono">{{ fmtSpeed(row.p.netRx + row.p.netTx) }}</span></td>
            <td class="ports" :title="portsOf(row.p.pid).join(', ')">
              <span v-if="portsOf(row.p.pid).length" class="mono">{{ fmtPorts(row.p.pid) }}</span>
              <span v-else class="noport">—</span>
            </td>
            <td class="op">
              <template v-if="confirmPid === row.p.pid">
                <button class="btn danger" @click="kill(row.p.pid)">{{ t("common.killConfirm") }}</button>
                <button class="btn" @click="confirmPid = null">{{ t("common.cancel") }}</button>
              </template>
              <button v-else class="btn" @click="confirmPid = row.p.pid">{{ t("common.kill") }}</button>
            </td>
          </tr>
          <tr v-if="windowsRows.length === 0">
            <td colspan="7" class="none">{{ t("proc.noneBg") }}</td>
          </tr>
        </tbody>
      </table>
    </section>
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

/* 分组面板：紧凑头 + 表格，实底发丝线 */
.group-card {
  background: var(--bg-panel);
  border: 1px solid var(--line);
  border-radius: 8px;
  margin-bottom: 10px;
  overflow: hidden;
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
  font-family: var(--font-mono);
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}
.ports,
th.ports {
  text-align: right;
  white-space: nowrap;
  color: var(--text-3);
  font-size: 12px;
}
.ports .mono {
  font-family: var(--font-mono);
}
.noport {
  opacity: 0.55;
}
thead th {
  color: var(--text-3);
  font-weight: 600;
  font-size: 10.5px;
  letter-spacing: 0.6px;
  text-align: left;
  padding: 5px 12px;
  border-bottom: 1px solid var(--line);
  background: var(--bg-inset);
}
tbody td {
  padding: 4px 12px;
  border-bottom: 1px solid var(--line);
  color: var(--text-1);
}
tbody tr:last-child td {
  border-bottom: none;
}
tbody tr {
  transition: background var(--t-fast);
}
tbody tr:hover {
  background: var(--bg-hover);
}
tbody tr.app td {
  padding-top: 6px;
  padding-bottom: 6px;
}
tbody tr.danger {
  background: color-mix(in srgb, var(--red) 7%, var(--bg-panel));
}

/* FLIP 行位移：快而稳，不做弹簧 */
.row-move {
  transition: transform 0.28s var(--ease);
}
.row-enter-active {
  transition: opacity 0.2s ease, transform 0.2s var(--ease);
}
.row-enter-from {
  opacity: 0;
  transform: translateX(-6px);
}
.row-leave-active {
  transition: opacity 0.1s ease;
}
.row-leave-to {
  opacity: 0;
}

td.name {
  max-width: 340px;
}
.name-cell {
  display: flex;
  align-items: center;
  gap: 7px;
  min-height: 22px;
  overflow: hidden;
  white-space: nowrap;
}
.caret {
  flex: 0 0 15px;
  width: 15px;
  height: 15px;
  border: none;
  background: transparent;
  color: var(--text-3);
  border-radius: 3px;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: default;
  padding: 0;
  transition: background var(--t-fast), color var(--t-fast);
}
.caret:hover {
  background: var(--bg-active);
  color: var(--text-1);
}
.caret svg {
  width: 9px;
  height: 9px;
  transition: transform 0.15s var(--ease);
}
.caret svg.open {
  transform: rotate(90deg);
}
.caret-space {
  flex: 0 0 15px;
  width: 15px;
}
.proc-icon {
  flex: 0 0 15px;
  width: 15px;
  height: 15px;
  border-radius: 3px;
  object-fit: contain;
}
.proc-icon.placeholder {
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-inset);
  color: var(--text-2);
  font-size: 8.5px;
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
  font-size: 10.5px;
}
.paused-tag {
  flex: 0 0 auto;
  font-size: 9.5px;
  color: var(--orange);
  border: 1px solid color-mix(in srgb, var(--orange) 45%, transparent);
  border-radius: 3px;
  padding: 0.5px 5px;
}
.num,
th.num {
  text-align: right;
  white-space: nowrap;
}
th.num {
  min-width: 78px;
}
.val {
  font-size: 12px;
}
.op,
th.op {
  text-align: right;
  white-space: nowrap;
  width: 92px;
}
.op .btn {
  margin-left: 6px;
}
.none {
  text-align: center;
  color: var(--text-3);
  padding: 30px 0;
  font-size: 12px;
}
.more {
  text-align: center;
  color: var(--text-3);
  font-size: 11.5px;
  padding: 8px 0 10px;
}
</style>
