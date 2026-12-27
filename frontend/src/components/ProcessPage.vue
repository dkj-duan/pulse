<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, shallowRef, TransitionGroup, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { Menu, MenuItem } from "@tauri-apps/api/menu";
import { t } from "../i18n";
import { clearProcessDrill, etwAvailable, navState } from "../store";
import type { ProcInfo } from "../types";
import { fmtBytes, fmtSpeed, fmtSpeedCompact, pctColor } from "../utils";
import ProcessInspector from "./process/ProcessInspector.vue";
import SearchField from "./common/SearchField.vue";
import DangerDialog from "./common/DangerDialog.vue";
import Seg from "./Seg.vue";

const metrics = ["cpu", "mem", "disk", "net"] as const;
type Metric = typeof metrics[number];
type Values = Record<Metric, number>;
const sortBy = ref<Metric>("cpu");
const view = ref<"tree" | "flat">("tree");
const sortOptions = computed(() => metrics.map(value => ({ value, label: t("proc.sort." + value) })));
const viewOptions = computed(() => (["tree", "flat"] as const).map(value => ({ value, label: t("proc.view." + value) })));
const search = ref("");
const query = computed(() => search.value.trim().toLowerCase());
const filter = ref<"all" | "leaking">("all");
const filterOptions = computed(() => (["all", "leaking"] as const).map(value => ({ value, label: t("proc.filter." + value) })));
const grouped = computed(() => view.value === "tree" && !query.value && filter.value === "all");
const expanded = reactive(new Set<number>());
const selected = ref<number | null>(null);
const confirm = shallowRef<{ p: ProcInfo; tree: boolean } | null>(null);
const listEl = ref<HTMLElement>();
const error = ref("");
const listError = ref("");
const portError = ref("");
const loaded = ref(false);
const frozen = ref(false);
const growing = (p: ProcInfo) => p.memTrend === "leaking" || p.memTrend === "rising";
const growthLabel = (p: ProcInfo) => t(p.memTrend === "leaking" ? "proc.memLeaking" : "proc.memRising") + " · +" + fmtBytes(p.memGrowthBytes);

interface Entry {
  p: ProcInfo;
  parent?: Entry;
  children: Entry[];
  app: boolean;
  count: number;
  own: Values;
  sum: Values;
  ownEma: Values;
  sumEma: Values;
}

function smooth(now: Values, prev?: Values): Values {
  if (!prev) return now;
  const next = { ...now };
  for (const key of metrics) next[key] = prev[key] * 0.6 + now[key] * 0.4;
  return next;
}

const entries = shallowRef(new Map<number, Entry>());
function sameProcess(a: ProcInfo, b?: ProcInfo) {
  return a.pid === b?.pid && a.name === b.name && a.path === b.path;
}

// 每次快照只建立一次森林。父 PID 可能已被重用，先切断回边，再从根向下确定应用归属。
function snapshot(list: Iterable<ProcInfo>) {
  const map = new Map<number, Entry>();
  for (const p of list) {
    const own = { cpu: p.cpu, mem: p.mem, disk: (p.diskRead ?? 0) + (p.diskWrite ?? 0), net: p.netRx + p.netTx };
    const sum = { ...own };
    map.set(p.pid, { p, children: [], app: false, count: 1, own, sum, ownEma: own, sumEma: sum });
  }
  const ordered: Entry[] = [];
  const seen = new Set<Entry>();
  for (const entry of map.values()) {
    const chain: Entry[] = [];
    let node: Entry | undefined = entry;
    while (node && !seen.has(node)) {
      chain.push(node);
      seen.add(node);
      node = node.p.parentPid == null ? undefined : map.get(node.p.parentPid);
    }
    let parent = node && !chain.includes(node) ? node : undefined;
    for (const child of chain.reverse()) {
      child.app = !!parent?.app || child.p.hasWindow;
      // 无窗口启动器与独立应用分组分开，避免同一进程在两组重复计入。
      if (parent?.app === child.app) {
        child.parent = parent;
        parent.children.push(child);
      }
      ordered.push(child);
      parent = child;
    }
  }
  for (const entry of ordered.reverse()) {
    const { p, parent, sum, own } = entry;
    const prior = entries.value.get(p.pid);
    if (prior && sameProcess(p, prior.p)) {
      entry.ownEma = smooth(own, prior.ownEma);
      entry.sumEma = smooth(sum, prior.sumEma);
    } else {
      expanded.delete(p.pid);
      overrides.delete(p.pid);
    }
    if (parent) {
      parent.count += entry.count;
      for (const key of metrics) parent.sum[key] += sum[key];
    }
  }
  for (const pid of expanded) if (!map.has(pid)) expanded.delete(pid);
  for (const [pid, change] of overrides) {
    const p = map.get(pid)?.p;
    if (!p || change.until < Date.now() || (p.status === "suspended") === change.paused) overrides.delete(pid);
  }
  const pending = confirm.value?.p;
  if (pending && !sameProcess(pending, map.get(pending.pid)?.p)) confirm.value = null;
  // 清除已退出应用的图标，避免长时间切换进程后积攒 data URL。
  if (icons.size > 128) {
    const active = new Set(Array.from(map.values(), e => e.p.path));
    for (const path of icons.keys()) if (!active.has(path)) icons.delete(path);
  }
  entries.value = map;
}

const all = computed(() => [...entries.value.values()]);
const growth = computed(() => {
  const matches = all.value.filter(({ p }) => growing(p));
  return { count: matches.length, alert: matches.some(({ p }) => p.memTrend === "leaking") };
});
const apps = computed(() => all.value.filter(e => e.app && !e.parent));
const background = computed(() => all.value.filter(e => !e.app));
const ports = shallowRef(new Map<number, number[]>());
function matches({ p }: Entry) {
  if (filter.value === "leaking" && !growing(p)) return false;
  const q = query.value;
  if (!q) return true;
  if (/^:?\d+$/.test(q)) {
    const port = Number(q.replace(/^:/, ""));
    return (!q.startsWith(":") && p.pid === port) || ports.value.get(p.pid)?.includes(port);
  }
  return [p.name, p.display, p.path, p.company].some(v => v?.toLowerCase().includes(q));
}

interface Row {
  p: ProcInfo;
  depth: number;
  count: number;
  values: Values;
}
const groups = computed(() => {
  const tree = grouped.value;
  const sort = sortBy.value;
  const score = (entry: Entry) => (tree ? entry.sumEma : entry.ownEma)[sort];
  const compare = (a: Entry, b: Entry) => score(b) - score(a) || a.p.pid - b.p.pid;
  function flatten(roots: Entry[]) {
    const rows: Row[] = [];
    function walk(entry: Entry, depth: number) {
      const { p, count, children, own, sum } = entry;
      rows.push({ p, depth, count: tree ? count : 1, values: tree ? sum : own });
      if (tree && expanded.has(p.pid)) {
        for (const child of [...children].sort(compare)) walk(child, depth + 1);
      }
    }
    for (const root of [...roots].sort(compare)) walk(root, 0);
    return rows;
  }
  if (!tree) return [{ key: "", count: 0, rows: flatten(all.value.filter(matches)), offset: 0 }];
  const appRows = flatten(apps.value);
  return [
    { key: "common.app", count: apps.value.length, rows: appRows, offset: 1 },
    { key: "common.background", count: background.value.length, rows: flatten(background.value.filter(e => !e.parent)), offset: appRows.length + 2 },
  ];
});

// 分组标题与进程行等高，offset 是每组首个进程相对于表体起点的行号。
const rowHeight = 36;
// 分组行和虚拟占位行必须只跨可见列，否则固定布局会为隐藏列保留空白。
const listWidth = ref(0);
const showPorts = computed(() => listWidth.value > 690);
const showPid = computed(() => listWidth.value > 585);
const columnCount = computed(() => 6 + Number(showPorts.value) + Number(showPid.value));
const buffer = 15;
const firstRow = ref(0);
const viewport = ref(0);
const rowCount = computed(() => groups.value.reduce((n, group) => n + group.rows.length, 0));
const virtual = computed(() => rowCount.value > 100);
const visibleGroups = computed(() => groups.value.map(group => {
  if (!virtual.value) return { ...group, before: 0, after: 0 };
  const { rows, offset } = group;
  const first = firstRow.value - offset;
  const start = Math.max(0, Math.min(rows.length, first - buffer));
  const end = Math.max(0, Math.min(rows.length, first + viewport.value + buffer));
  return { ...group, rows: rows.slice(start, end), before: start * rowHeight, after: (rows.length - end) * rowHeight };
}));
function syncScroll() {
  firstRow.value = Math.floor((listEl.value?.scrollTop ?? 0) / rowHeight);
}
let sizeObserver: ResizeObserver;
function toggle(pid: number) {
  if (expanded.has(pid)) expanded.delete(pid);
  else expanded.add(pid);
}

let revealPid: number | null = null;
async function reveal() {
  const pid = revealPid;
  if (pid == null || !entries.value.has(pid)) return;
  let parent = entries.value.get(pid)?.parent;
  while (parent) {
    expanded.add(parent.p.pid);
    parent = parent.parent;
  }
  await nextTick();
  if (pid !== revealPid) return;
  const list = listEl.value;
  if (!list) return;
  for (const group of groups.value) {
    const index = group.rows.findIndex(row => row.p.pid === pid);
    if (index < 0) continue;
    // 离屏行尚未挂载，直接定位到目标行中心，预留吸顶表头。
    list.scrollTop = (group.offset + index + 1) * rowHeight - list.clientHeight / 2;
    syncScroll();
    revealPid = null;
    break;
  }
}
function select(pid: number | null, jump = false) {
  confirm.value = null;
  selected.value = pid;
  revealPid = jump ? pid : null;
  if (jump) void reveal();
}
function parentJump(pid: number) {
  filter.value = "all";
  search.value = "";
  select(pid, true);
}
watch([view, query, sortBy, filter], () => {
  confirm.value = null;
  listEl.value?.scrollTo(0, 0);
  syncScroll();
});
watch(() => navState.processDrill, target => {
  if (!target) return;
  filter.value = "all";
  if (target.sortBy) sortBy.value = target.sortBy;
  search.value = target.search ?? "";
  select(target.pid ?? null, target.pid != null);
  clearProcessDrill();
}, { immediate: true });

// 同一时间最多各有一个请求，最小化到托盘时停止轮询。
let listing = false, connecting = false, disposed = false;
let generation = 0;
function toggleFreeze() {
  if (!loaded.value) return;
  frozen.value = !frozen.value;
  frozenOverrides = frozen.value ? new Map(overrides) : undefined;
  generation++;
  confirm.value = null;
  visibility();
}
function shortcut(event: KeyboardEvent) {
  if (event.code !== "Space" || event.defaultPrevented || event.isComposing ||
      event.ctrlKey || event.altKey || event.metaKey || event.shiftKey || navState.cmdOpen || navState.page !== "process") return;
  const el = event.target;
  if (el instanceof HTMLElement && (el.isContentEditable || el.closest("input, textarea, select, .inspector button"))) return;
  event.preventDefault();
  if (!event.repeat) toggleFreeze();
}
// 与后端 ProcessMetrics 一致。版本不连续时由后端返回完整快照。
type ProcessMetrics = [
  pid: number, cpu: number, mem: number, diskRead: number | null, diskWrite: number | null,
  netRx: number, netTx: number, memTrend: ProcInfo["memTrend"], memGrowthBytes: number,
];
interface ProcessDelta {
  revision: number;
  reset: boolean;
  removed: number[];
  rows: ProcInfo[];
  metrics: ProcessMetrics[];
}
let revision: number | null = null;
const processes = new Map<number, ProcInfo>();
function applyDelta(delta: ProcessDelta) {
  if (delta.reset) processes.clear();
  for (const pid of delta.removed) processes.delete(pid);
  for (const p of delta.rows) processes.set(p.pid, p);
  for (const [pid, cpu, mem, diskRead, diskWrite, netRx, netTx, memTrend, memGrowthBytes] of delta.metrics) {
    const p = processes.get(pid);
    if (!p) { revision = null; return; }
    processes.set(pid, { ...p, cpu, mem, diskRead, diskWrite, netRx, netTx, memTrend, memGrowthBytes });
  }
  revision = delta.revision;
  if (delta.reset || delta.removed.length || delta.rows.length || delta.metrics.length || overrides.size) {
    snapshot(processes.values());
  }
}
async function refresh() {
  if (disposed || document.hidden || frozen.value || listing) return;
  const request = generation;
  listing = true;
  try {
    const data = await invoke<ProcessDelta>("get_process_delta", { since: revision });
    if (disposed || document.hidden || request !== generation) return;
    applyDelta(data);
    listError.value = "";
    loaded.value = true;
    void reveal();
  } catch (e) {
    if (request === generation) listError.value = String(e);
  } finally {
    listing = false;
    if (request !== generation) void refresh();
  }
}
async function loadPorts() {
  if (disposed || document.hidden || frozen.value || connecting) return;
  const request = generation;
  connecting = true;
  try {
    const data = await invoke<[number, number[]][]>("get_process_ports");
    if (disposed || document.hidden || request !== generation) return;
    ports.value = new Map(data);
    portError.value = "";
    void reveal();
  } catch (e) {
    if (request === generation) portError.value = String(e);
  } finally {
    connecting = false;
    if (request !== generation) void loadPorts();
  }
}

// 只向后端索取进入列表视口的图标，合并同一帧内的重复路径。
const icons = reactive(new Map<string, string | null>());
const pendingIcons = new Set<string>();
let observer: IntersectionObserver;
let frame = 0;
function loadIcon(path?: string | null) {
  if (!path || icons.has(path) || disposed || document.hidden) return;
  pendingIcons.add(path);
  if (frame) return;
  frame = requestAnimationFrame(async () => {
    frame = 0;
    if (disposed || document.hidden) return;
    const paths = [...pendingIcons];
    pendingIcons.clear();
    for (const path of paths) icons.set(path, null);
    try {
      const result = await invoke<Record<string, string | null>>("get_icons", { paths });
      for (const path of paths) icons.set(path, result[path] ?? null);
    } catch {
      for (const path of paths) icons.delete(path);
    }
  });
}
const current = computed(() => selected.value == null ? undefined : entries.value.get(selected.value)?.p);
const inspectorIcon = ref<string | null>(null);
watch(() => current.value?.path, async path => {
  inspectorIcon.value = null;
  if (!path) return;
  // 34px 检查器单独取大图，列表只取小图。
  try {
    const result = await invoke<Record<string, string | null>>("get_icons", { paths: [path], large: true });
    if (!disposed && current.value?.path === path) inspectorIcon.value = result[path];
  } catch { loadIcon(path); }
});
const vIcon = {
  mounted(el: HTMLElement) { observer?.observe(el); },
  unmounted(el: HTMLElement) { observer?.unobserve(el); },
};
let listTimer: number | undefined, portTimer: number | undefined;
function visibility() {
  clearInterval(listTimer);
  clearInterval(portTimer);
  if (document.hidden) return;
  loadIcon(current.value?.path);
  for (const path of pendingIcons) loadIcon(path);
  if (frozen.value) return;
  void refresh();
  void loadPorts();
  listTimer = window.setInterval(refresh, 2000);
  portTimer = window.setInterval(loadPorts, 5000);
}
onMounted(() => {
  document.addEventListener("keydown", shortcut);
  sizeObserver = new ResizeObserver(([entry]) => {
    // 表头占一行，向上取整后再覆盖底部不完整的行。
    listWidth.value = entry.contentRect.width;
    viewport.value = Math.ceil(entry.contentRect.height / rowHeight);
    syncScroll();
  });
  if (listEl.value) sizeObserver.observe(listEl.value);
  observer = new IntersectionObserver(changes => {
    for (const change of changes) {
      if (change.isIntersecting) loadIcon((change.target as HTMLElement).dataset.path);
    }
  }, { root: listEl.value, rootMargin: "120px" });
  document.addEventListener("visibilitychange", visibility);
  visibility();
});
onBeforeUnmount(() => {
  disposed = true;
  document.removeEventListener("keydown", shortcut);
  sizeObserver?.disconnect();
  observer?.disconnect();
  cancelAnimationFrame(frame);
  clearInterval(listTimer);
  clearInterval(portTimer);
  document.removeEventListener("visibilitychange", visibility);
  releaseMenu();
});

const busy = reactive(new Set<number>());
const overrides = reactive(new Map<number, { paused: boolean; until: number }>());
let frozenOverrides: ReadonlyMap<number, { paused: boolean }> | undefined;
function suspended(p: ProcInfo) {
  return (frozenOverrides ?? overrides).get(p.pid)?.paused ?? (p.status === "suspended");
}
async function pause(pid: number, paused: boolean) {
  if (busy.has(pid)) return;
  busy.add(pid);
  try {
    await invoke(paused ? "suspend_process" : "resume_process", { pid });
    if (!frozen.value) overrides.set(pid, { paused, until: Date.now() + 4000 });
    void refresh();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.delete(pid);
  }
}
async function end(pid: number, tree: boolean) {
  if (busy.has(pid)) return;
  busy.add(pid);
  confirm.value = null;
  try {
    if (tree) await invoke("kill_process_tree", { pid });
    else if (!await invoke<boolean>("kill_process", { pid })) throw new Error(`${t("common.kill")} · PID ${pid}`);
    if (selected.value === pid) select(null);
    void refresh();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.delete(pid);
  }
}
async function openLocation(path: string) {
  try {
    await invoke("open_file_location", { path });
  } catch (e) {
    error.value = String(e);
  }
}

let menu: Menu | undefined;
let menuItems: MenuItem[] = [];
function releaseMenu() {
  void menu?.close().catch(() => {});
  menu = undefined;
  for (const item of menuItems) void item.close().catch(() => {});
  menuItems = [];
}
async function showMenu(p: ProcInfo) {
  releaseMenu();
  const { pid, path } = p;
  const paused = suspended(p);
  const enabled = !frozen.value && !busy.has(pid) && pid > 0;
  try {
    for (const options of [
      { text: t("common.inspect"), action: () => select(pid) },
      { text: t("common.openLocation"), enabled: !!path, action: () => path && openLocation(path) },
      { text: t(paused ? "common.resume" : "common.pause"), enabled, action: () => pause(pid, !paused) },
      { text: t("common.kill"), enabled, action: () => { confirm.value = { p, tree: false }; } },
      { text: t("common.killTree"), enabled, action: () => { confirm.value = { p, tree: true }; } },
    ]) menuItems.push(await MenuItem.new(options));
    menu = await Menu.new({ items: menuItems });
    if (disposed) releaseMenu();
    else await menu.popup();
  } catch (e) {
    releaseMenu();
    error.value = String(e);
  }
}
</script>

<template>
  <div class="page workbench processes" @keydown.esc="confirm ? confirm = null : select(null)">
    <header class="toolbar">
      <h1>{{ t('proc.title') }}</h1>
      <span class="t-sub mono">{{ t("proc.summary", { apps: apps.length, bg: background.length, total: all.length }) }}</span>
      <span class="badge source" :class="{ green: etwAvailable }" :title="t(etwAvailable ? 'proc.netEtw' : 'proc.netTcp')">{{ t(etwAvailable ? "proc.netEtw" : "proc.netTcp") }}</span>
      <span v-if="query" class="badge mono">{{ rowCount }}</span>
      <div class="t-right">
        <button class="btn freeze" :class="{ 'is-active': frozen }" :disabled="!loaded"
          :aria-pressed="frozen" aria-keyshortcuts="Space" :title="t(frozen ? 'proc.resumeLive' : 'proc.freeze') + ' · Space'"
          @click="toggleFreeze">
          <i v-if="frozen" class="pulse-dot" />
          <svg v-else width="12" height="12" viewBox="0 0 12 12" stroke="currentColor" stroke-width="2"><path d="M4 2v8M8 2v8"/></svg>
          <span v-if="frozen">{{ t('proc.frozen') }} ·</span>
          {{ t(frozen ? "proc.resumeLive" : "proc.freeze") }} <kbd class="kbd">Space</kbd>
        </button>
      </div>
    </header>
    <div class="subbar filters">
      <div class="views">
        <Seg v-model="view" :options="viewOptions" />
        <div class="growth-filter" :class="{ counted: growth.count }">
          <Seg v-model="filter" :options="filterOptions" />
          <span v-if="growth.count" :key="growth.count" class="growth-count mono" :class="{ alert: growth.alert }">{{ growth.count }}</span>
        </div>
      </div>
      <Seg v-model="sortBy" class="sort" :options="sortOptions" />
      <SearchField v-model="search" :placeholder="t('proc.searchPlaceholder')" />
    </div>
    <div class="page-body rise">
      <div v-if="error || listError || portError" role="alert" class="err-banner">
        {{ error || listError || portError }}
        <button v-if="error" class="btn" @click="error = ''">{{ t("common.close") }}</button>
      </div>
      <DangerDialog v-if="confirm" :title="t(confirm.tree ? 'common.killTree' : 'common.kill')"
        :confirm-label="t('common.killConfirm')" :busy="busy.has(confirm.p.pid)"
        @cancel="confirm = null" @confirm="end(confirm.p.pid, confirm.tree)">
        {{ confirm.p.name }} · <span class="mono">PID {{ confirm.p.pid }}</span>
      </DangerDialog>
      <div class="workspace">
        <section ref="listEl" class="card flat table-card" :style="{ '--row-height': rowHeight + 'px' }" @scroll.passive="syncScroll">
          <table>
            <thead>
              <tr>
                <th class="name">{{ t("proc.col.name") }}</th>
                <th v-if="showPid" class="pid">PID</th>
                <th v-for="m in metrics" :key="m" :class="[m, { active: sortBy === m }]" :aria-sort="sortBy === m ? 'descending' : undefined">
                  <button :title="m === 'disk' ? t('proc.diskHint') : undefined" @click="sortBy = m">{{ t('proc.col.' + m) }}{{ sortBy === m ? ' ↓' : '' }}</button>
                </th>
                <th v-if="showPorts" class="ports">{{ t("proc.col.ports") }}</th>
                <th class="actions" :aria-label="t('common.kill')"></th>
              </tr>
            </thead>
            <template v-for="group in visibleGroups" :key="group.key">
              <tbody v-if="group.key">
                <tr><td :colspan="columnCount" class="group">{{ t(group.key) }} <span class="mono">{{ group.count }}</span></td></tr>
              </tbody>
              <component :is="virtual ? 'tbody' : TransitionGroup" v-bind="virtual ? {} : { tag: 'tbody', name: 'row' }">
                <tr v-if="group.before" key="before" aria-hidden="true"><td :colspan="columnCount" class="spacer" :style="{ height: group.before + 'px' }" /></tr>
                <tr v-for="{ p, depth, values, count } in group.rows" :key="p.pid"
                  :data-pid="p.pid" class="item" :class="{ selected: selected === p.pid }"
                  @click="select(p.pid)" @contextmenu.prevent="showMenu(p)">
                  <td class="name">
                    <div class="identity" :style="{ paddingInlineStart: Math.min(4, depth) * 12 + 'px' }">
                      <button v-if="count > 1" class="caret" :aria-expanded="expanded.has(p.pid)" :aria-label="p.name" @click.stop="toggle(p.pid)">
                        <svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8"><path d="m6 3 5 5-5 5" /></svg>
                      </button>
                      <span v-else-if="grouped" class="caret"></span>
                      <span :key="p.path || p.name" v-icon class="icon" :data-path="p.path">
                        <img v-if="p.path && icons.get(p.path)" :src="icons.get(p.path) ?? ''" alt="" draggable="false" />
                        <template v-else>{{ p.name[0]?.toUpperCase() }}</template>
                      </span>
                      <button class="clip proc" :title="[p.name, 'PID ' + p.pid, p.company, p.path].filter(Boolean).join(' · ')" :class="{ parent: count > 1 }">
                        {{ p.display || p.name }}
                      </button>
                      <span v-if="count > 1" class="mono size">{{ count }}</span>
                      <span v-if="suspended(p)" class="badge orange">{{ t("common.paused") }}</span>
                    </div>
                  </td>
                  <td v-if="showPid" class="mono pid">{{ p.pid }}</td>
                  <td class="mono cpu" :class="{ sorted: sortBy === 'cpu' }" :style="{ color: pctColor(values.cpu) }">{{ values.cpu.toFixed(1) }}%</td>
                  <td class="mono mem" :class="{ sorted: sortBy === 'mem' }" :title="growing(p) ? growthLabel(p) : undefined">
                    <span>{{ fmtBytes(values.mem) }}</span>
                    <span v-if="growing(p)" class="trend" :class="{ alert: p.memTrend === 'leaking' }">
                      <i class="pulse-dot" />↗ +{{ fmtBytes(p.memGrowthBytes) }}
                    </span>
                  </td>
                  <td class="mono disk" :class="{ sorted: sortBy === 'disk' }" :title="p.diskRead == null && !values.disk ? undefined : fmtSpeed(values.disk)">{{ p.diskRead == null && !values.disk ? "—" : fmtSpeedCompact(values.disk) }}</td>
                  <td class="mono net" :class="{ sorted: sortBy === 'net' }" :title="fmtSpeed(values.net)">{{ fmtSpeedCompact(values.net) }}</td>
                  <td v-if="showPorts" class="mono ports" :title="ports.get(p.pid)?.join(', ')">{{ ports.get(p.pid)?.join(', ') || '—' }}</td>
                  <td class="actions">
                    <button class="btn sm icon-only ghost danger kill" :title="t('common.kill')" :aria-label="t('common.kill')" :disabled="frozen || busy.has(p.pid) || !p.pid" @click.stop="confirm = { p, tree: false }">
                      <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7"><path d="m4 4 8 8M4 12l8-8" /></svg>
                    </button>
                  </td>
                </tr>
                <tr v-if="group.after" key="after" aria-hidden="true"><td :colspan="columnCount" class="spacer" :style="{ height: group.after + 'px' }" /></tr>
              </component>
            </template>
          </table>
          <div v-if="!rowCount" class="empty">{{ t(loaded ? 'common.none' : 'ov.connecting') }}</div>
        </section>
        <Transition name="drawer">
          <ProcessInspector v-if="selected != null" :pid="selected" :process="current" :busy="busy.has(selected)"
            :icon="inspectorIcon ?? (current?.path ? icons.get(current.path) : null)" :paused="frozen ? undefined : overrides.get(selected)?.paused"
            @select="parentJump" @close="select(null)" @open="openLocation" @pause="pause" @end="end" />
        </Transition>
      </div>
    </div>
  </div>
</template>

<style scoped>
.views, .workspace, .identity { display: flex; gap: 10px; align-items: center; min-width: 0; }
.source { display: block; overflow: hidden; text-overflow: ellipsis; }
.growth-filter { position: relative; display: flex; }
.growth-filter.counted :deep(button:last-child) { padding-right: 38px; }
.growth-count {
  position: absolute;
  right: 6px;
  top: 50%;
  translate: 0 -50%;
  z-index: 2;
  min-width: 22px;
  text-align: center;
  border-radius: 8px;
  font-size: 10px;
  line-height: 16px;
  padding-inline: 3px;
  background: color-mix(in srgb, currentColor 13%, transparent);
  pointer-events: none;
}
.growth-count, .trend { color: var(--orange); }
.alert { color: var(--red); }
.freeze i, .trend i { display: inline-block; width: 6px; height: 6px; border-radius: 50%; background: currentColor; }
.trend { display: block; font-size: 10px; line-height: 13px; }
.trend i { width: 4px; height: 4px; margin-right: 4px; vertical-align: middle; }
.mem > span:first-child { line-height: 14px; }
.workspace { gap: var(--gap); flex: 1; align-items: stretch; min-height: 0; position: relative; }
.table-card { container-type: inline-size; }
.clip { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
th, td { text-align: right; padding-inline: 9px; }
td.spacer { border: 0; padding: 0; line-height: 0; }
button:not(.btn) { color: inherit; background: transparent; border: 0; padding: 0; font: inherit; }
th.active, th button:hover, .proc:hover { color: var(--accent); }
.name, .group { text-align: left; }
.pid { width: 70px; color: var(--text-2); }
.cpu { width: 78px; }
.mem { width: 109px; }
.disk, .net { width: 94px; }
.ports { width: 15%; text-align: left; color: var(--text-2); }
.actions { width: 40px; padding: 0 6px; }
.group { font-size: 11.5px; font-weight: 600; background: var(--bg-inset); padding-left: 14px; }
.group span, .size { margin-left: 4px; font-weight: 400; color: var(--text-2); font-size: 11px; }
.identity { gap: 6px; }
.caret, .kill, .icon { display: inline-grid; place-items: center; }
.caret { flex: 0 0 16px; height: 24px; }
.caret svg { transition: transform var(--t-med) var(--ease); color: var(--text-2); }
.caret[aria-expanded="true"] svg { transform: rotate(90deg); }
.icon { width: 18px; height: 18px; flex: none; border-radius: 4px; font-size: 11px; color: var(--text-2); background: var(--bg-inset); }
.icon img { width: 100%; height: 100%; }
.proc { min-width: 0; text-align: left; }
button.proc.parent { font-weight: 600; }
.item { cursor: pointer; }
.item:hover { background: var(--bg-hover); }
.item.selected { background: var(--accent-soft); box-shadow: inset 3px 0 var(--accent); }
.item .sorted { background: color-mix(in srgb, var(--accent) 5%, transparent); }
button.kill { color: var(--text-3); }
button.kill:hover:not(:disabled) { color: var(--red); background: color-mix(in srgb, var(--red) 12%, transparent); }
.drawer-enter-active, .drawer-leave-active { transition: opacity var(--t-fast), transform var(--t-med) var(--ease); }
.drawer-enter-from, .drawer-leave-to { opacity: 0; transform: translateX(18px); }
.drawer-leave-active { position: absolute; inset: 0 0 0 auto; }
@media (prefers-reduced-motion: no-preference) {
  .growth-count { animation: count-in var(--t-med) var(--ease); }
}
@keyframes count-in { from { transform: scale(.78); opacity: .3; } }
@media (prefers-reduced-motion: reduce) {
  .drawer-enter-active, .drawer-leave-active, .row-move { transition: none; }
}
@media (max-width: 1120px) {
  .filters, .views { gap: 6px; }
  .filters :deep(.seg button) { padding-inline: 6px; }
  .freeze { padding-inline: 6px; }
}
@container (max-width: 810px) {
  th, td { padding-inline: 5px; }
  .cpu { width: 60px; }
  .pid { width: 55px; }
  .mem { width: 84px; }
  .disk, .net { width: 75px; }
  .actions { width: 34px; padding-inline: 4px; }
  th { font-size: 10.5px; }
  td { font-size: 11.5px; }
}
@container (max-width: 585px) {
  .cpu { width: 48px; }
  .identity { gap: 3px; }
  .size { margin-left: 0; }
  .disk, .net { width: 60px; }
  .mem { width: 70px; }
  .trend { font-size: 9px; }
  th, td { padding-inline: 3px; }
  .badge { padding-inline: 3px; font-size: 10px; }
}
</style>
