<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, TransitionGroup, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { drillToProcess, navState } from "../store/navigation";
import { pushToast } from "../store/toast";
import { latest } from "../store/telemetry";
import { settingsState } from "../store/settings";
import { i18n, t } from "../i18n";
import { fmtBytes, fmtSpeed } from "../utils";
import type { ConnInfo, ProcInfo } from "../types";
import Seg from "./Seg.vue";
import Sparkline from "./common/Sparkline.vue";

const zh = computed(() => i18n.locale === "zh");
const adapters = computed(() => latest.value?.nets.filter(n =>
  n.totalRx || n.totalTx || n.rxBps || n.txBps) ?? []);
const presets = ["223.5.5.5", "114.114.114.114", "1.1.1.1", "8.8.8.8"];
const target = ref(settingsState.data.widget.pingHost || presets[0]);
const draft = ref(target.value);
const samples = shallowRef<(number | null)[]>([]);
const replies = computed(() => samples.value.filter((ms): ms is number => ms !== null));
const probeColor = computed(() => {
  const ms = samples.value[samples.value.length - 1];
  if (ms === undefined) return "var(--text-3)";
  return ms === null ? "var(--red)" : "var(--green)";
});
const latency = computed(() => {
  const values = replies.value;
  const count = values.length;
  const current = samples.value[samples.value.length - 1];
  const avg = values.reduce((sum, v) => sum + v, 0) / count;
  // 抖动取连续成功回包的延迟差绝对值均值，超时不按零延迟计。
  const deltas: number[] = [];
  samples.value.forEach((ms, i, list) => {
    const prev = list[i - 1];
    if (ms != null && prev != null) deltas.push(Math.abs(ms - prev));
  });
  const jitter = deltas.reduce((sum, v) => sum + v, 0) / deltas.length;
  return [
    [zh.value ? "当前" : "Now", current === null ? t("net.pingFail") : current == null ? "—" : current.toFixed(1) + " ms"],
    [zh.value ? "均值" : "Mean", count ? avg.toFixed(1) + " ms" : "—"],
    [zh.value ? "抖动" : "Jitter", deltas.length ? jitter.toFixed(1) + " ms" : "—"],
  ];
});
let probeId = 0;
let probing = false;
async function ping() {
  if (document.hidden || probing) return;
  probing = true;
  const id = ++probeId;
  const ms = await invoke<number | null>("ping_latency", { host: target.value }).catch(() => null);
  if (id !== probeId) return;
  probing = false;
  if (!document.hidden) samples.value = [...samples.value.slice(-29), ms];
}

function useHost(host: string) {
  if (!host.trim()) return;
  draft.value = host.trim();
  if (draft.value === target.value) return;
  target.value = draft.value;
  samples.value = [];
  probing = false;
  void ping();
}

type Connection = ConnInfo & { name: string; display: string; path: string | null; key: string };
const connections = shallowRef<Connection[]>([]);
const filter = ref("all");
const search = ref("");
const loading = ref(false);
const readError = ref("");
const error = ref("");
const filters = computed(() => ["all", "estab", "listen", "udp"].map(value => ({
  value, label: t("net.filter." + value),
})));
const established = (c: ConnInfo) => c.state === "ESTABLISHED";
const listening = (c: ConnInfo) => c.state === "LISTENING";
const summary = computed(() => t("net.summary", {
  total: connections.value.length,
  estab: connections.value.filter(established).length,
  listen: connections.value.filter(listening).length,
}));

const addressFields = ["local", "remote"] as const;
const columns = [
  ["protocol", "net.col.proto", "9%"], ["local", "net.col.local", "18%"],
  ["remote", "net.col.remote", "18%"], ["state", "net.col.state", "14%"],
  ["name", "net.col.proc", ""], ["pid", "proc.col.pid", "8%"],
] as const;
type SortKey = typeof columns[number][0];
const sortKey = ref<SortKey>("name");
const desc = ref(false);
const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
function sort(key: SortKey) {
  desc.value = sortKey.value === key && !desc.value;
  sortKey.value = key;
}
const filtered = computed(() => {
  const q = search.value.trim().toLowerCase();
  const key = sortKey.value;
  return connections.value.filter(c => {
    if (filter.value === "estab" && !established(c)) return false;
    if (filter.value === "listen" && !listening(c)) return false;
    if (filter.value === "udp" && !c.protocol.startsWith("UDP")) return false;
    return !q || [c.name, c.display, c.local, c.remote, String(c.pid)].some(v => v.toLowerCase().includes(q));
  }).sort((a, b) => {
    const cmp = key === "pid" ? a.pid - b.pid : collator.compare(a[key], b[key]);
    return desc.value ? -cmp : cmp;
  });
});
const rowHeight = 38;
const buffer = 8;
const virtual = computed(() => filtered.value.length > 120);
const tableEl = ref<HTMLElement>();
const firstRow = ref(0);
const viewportRows = ref(0);
let observer: ResizeObserver;
function trackScroll() {
  firstRow.value = Math.floor((tableEl.value?.scrollTop ?? 0) / rowHeight);
}
// 吸顶表头始终占据首行，使用整个视口高度多留一行，覆盖部分可见的行。
const rowWindow = computed(() => {
  const count = filtered.value.length;
  if (!virtual.value) return { start: 0, end: count };
  const first = Math.min(firstRow.value, Math.max(0, count - viewportRows.value));
  return {
    start: Math.max(0, first - buffer),
    end: Math.min(count, first + viewportRows.value + buffer + 1),
  };
});
const rows = computed(() => filtered.value.slice(rowWindow.value.start, rowWindow.value.end));
watch([filter, search, sortKey, desc], () => {
  firstRow.value = 0;
  tableEl.value?.scrollTo(0, 0);
});

const frozen = ref(false);
let refreshId = 0;
function toggleFreeze() {
  frozen.value = !frozen.value;
  // 丢弃冻结前已在途的响应，恢复时直接开始新一轮采集。
  refreshId++;
  loading.value = false;
  if (!frozen.value) void refresh();
}
function onKeydown(e: KeyboardEvent) {
  if (e.code !== "Space" || e.defaultPrevented || e.isComposing || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
  if (dialog.value?.open || navState.cmdOpen || navState.page !== "netstat") return;
  const el = e.target;
  if (el instanceof HTMLElement && (el.isContentEditable || el.closest("input, textarea, select, [role=textbox]"))) return;
  e.preventDefault();
  if (!e.repeat) toggleFreeze();
}

async function copyAddress(address: string) {
  try {
    await navigator.clipboard.writeText(address);
    pushToast(t("common.copied"));
  } catch (e) {
    pushToast(String(e), { kind: "error" });
  }
}

function getProcesses() {
  return invoke<ProcInfo[]>("get_processes", { sortBy: "pid", desc: false });
}
async function refresh() {
  if (document.hidden || frozen.value || loading.value) return;
  const id = ++refreshId;
  loading.value = true;
  try {
    const [list, processes] = await Promise.all([
      invoke<ConnInfo[]>("get_netstat_connections"), getProcesses(),
    ]);
    if (document.hidden || id !== refreshId) return;
    const owners = new Map(processes.map(p => [p.pid, p]));
    // UDP 可复用同一地址和端口，补充序号以保持行键唯一。
    const counts = new Map<string, number>();
    connections.value = list.map(c => {
      const owner = owners.get(c.pid);
      const key = [c.protocol, c.local, c.remote, c.pid].join("|");
      const seq = counts.get(key) ?? 0;
      counts.set(key, seq + 1);
      return { ...c, key: key + "|" + seq, name: owner?.name ?? "", display: owner?.display ?? "", path: owner?.path ?? null };
    });
    readError.value = "";
  } catch (e) {
    if (id === refreshId) readError.value = String(e);
  } finally {
    if (id === refreshId) loading.value = false;
  }
}

const dialog = ref<HTMLDialogElement>();
const candidate = shallowRef<Connection>();
const killing = ref(false);
function confirmKill(c: Connection) {
  candidate.value = c;
  dialog.value?.showModal();
}
async function kill() {
  const c = candidate.value;
  if (!c || killing.value) return;
  killing.value = true;
  error.value = "";
  try {
    const owner = (await getProcesses()).find(p => p.pid === c.pid);
    if (!owner || owner.name !== c.name || owner.path !== c.path) {
      throw new Error(zh.value ? "进程已退出或发生变化" : "Process exited or changed");
    }
    const ok = await invoke<boolean>("kill_process", { pid: c.pid });
    if (!ok) throw new Error(zh.value ? "未能结束进程，请检查权限" : "Could not end process. Check permissions.");
    pushToast(zh.value ? "进程已结束" : "Process ended", { kind: "success", detail: c.name + " · PID " + c.pid });
    await refresh();
  } catch (e) {
    error.value = String(e);
  } finally {
    killing.value = false;
    dialog.value?.close();
  }
}

let timer: number;
function poll() {
  void refresh();
  void ping();
}
onMounted(() => {
  observer = new ResizeObserver(([entry]) => {
    viewportRows.value = Math.ceil(entry.contentRect.height / rowHeight);
    trackScroll();
  });
  if (tableEl.value) observer.observe(tableEl.value);
  document.addEventListener("keydown", onKeydown);
  poll();
  timer = window.setInterval(poll, 2000);
  document.addEventListener("visibilitychange", poll);
});
onBeforeUnmount(() => {
  probeId++;
  refreshId++;
  observer.disconnect();
  document.removeEventListener("keydown", onKeydown);
  window.clearInterval(timer);
  document.removeEventListener("visibilitychange", poll);
});
</script>

<template>
  <div class="page rise">
    <header class="toolbar">
      <div>
        <h1>{{ t("net.title") }}</h1>
        <div class="t-sub mono">{{ summary }}</div>
      </div>
      <div class="t-right">
        <Seg v-model="filter" :options="filters" />
        <input v-model="search" type="search" class="search" :placeholder="t('net.searchPlaceholder')" />
        <button class="btn" :class="{ 'freeze-pill': frozen }" :aria-pressed="frozen"
          aria-keyshortcuts="Space" @click="toggleFreeze">
          <svg width="12" height="12" viewBox="0 0 12 12" fill="currentColor" aria-hidden="true">
            <path :d="frozen ? 'M3 1L11 6 3 11Z' : 'M2 1H5V11H2ZM7 1H10V11H7Z'" />
          </svg>
          {{ t(frozen ? "proc.resumeLive" : "proc.freeze") }} <kbd class="kbd">Space</kbd>
        </button>
        <button class="btn" :disabled="loading || frozen" @click="refresh">{{ t("common.refresh") }}</button>
      </div>
    </header>
    <div class="page-body rise">
      <div v-if="error || readError" class="err-banner" role="alert">
        {{ error || readError }} <button class="btn" @click="error = readError = ''">{{ t("common.close") }}</button>
      </div>
      <div class="diagnostics">
        <section class="card">
          <h2>{{ t("net.adapters") }} <span class="badge mono">{{ adapters.length }}</span></h2>
          <div class="adapters">
            <div v-for="net in adapters" :key="net.name" class="adapter">
              <span class="name" :title="net.name">{{ net.name }}</span>
              <div class="mono down">↓ {{ fmtSpeed(net.rxBps) }}<small>{{ fmtBytes(net.totalRx) }}</small></div>
              <div class="mono up">↑ {{ fmtSpeed(net.txBps) }}<small>{{ fmtBytes(net.totalTx) }}</small></div>
            </div>
            <div v-if="!adapters.length" class="empty">{{ t("ov.noAdapter") }}</div>
          </div>
        </section>

        <section class="card probe">
          <form @submit.prevent="useHost(draft)">
            <h2>{{ t("net.ping") }}</h2>
            <input v-model="draft" class="search mono" :aria-label="t('net.pingTarget')" required />
            <button class="btn" :disabled="!draft.trim() || draft.trim() === target">{{ zh ? "切换" : "Apply" }}</button>
          </form>
          <div class="presets">
            <button v-for="host in presets" :key="host" class="btn ghost mono"
              :aria-pressed="host === target" @click="useHost(host)">{{ host }}</button>
          </div>
          <div :key="target" class="probe-result" :style="{ color: probeColor }">
            <div class="wave">
              <Sparkline :values="replies" :width="180" :height="32" :max="null" color="currentColor" />
              <i class="pulse-dot" aria-hidden="true"></i>
              <span class="t-sub mono" :title="target">{{ target }} · {{ replies.length }}/{{ samples.length }}</span>
            </div>
            <div class="numbers">
              <div v-for="[label, value] in latency" :key="label">
                <span class="t-sub">{{ label }}</span><b class="mono">{{ value }}</b>
              </div>
            </div>
          </div>
        </section>
      </div>

      <div class="list-head">
        <h2>{{ t("proc.inspector.conns") }} <span class="badge mono">{{ filtered.length }}</span></h2>
        <span v-if="frozen" class="badge orange" role="status">{{ t("proc.frozen") }}</span>
      </div>
      <div ref="tableEl" class="card table-card" @scroll.passive="trackScroll">
        <table :style="{ '--row-height': rowHeight + 'px' }" :aria-rowcount="filtered.length + 1">
          <thead><tr>
            <th v-for="[key, label, width] in columns" :key="key" :style="{ width }"
              :aria-sort="sortKey !== key ? 'none' : desc ? 'descending' : 'ascending'">
              <button @click="sort(key)">{{ t(label) }}{{ sortKey === key ? desc ? " ↓" : " ↑" : "" }}</button>
            </th>
            <th style="width: 165px">{{ t("net.col.action") }}</th>
          </tr></thead>
          <component :is="virtual ? 'tbody' : TransitionGroup" v-bind="virtual ? {} : { tag: 'tbody', name: 'row' }">
            <tr v-if="rowWindow.start" key="before" class="spacer" aria-hidden="true">
              <td colspan="7" :style="{ height: rowWindow.start * rowHeight + 'px' }"></td>
            </tr>
            <tr v-for="(c, i) in rows" :key="c.key" :aria-rowindex="rowWindow.start + i + 2">
              <td class="mono">{{ c.protocol }}</td>
              <td v-for="field in addressFields" :key="field" class="mono">
                <button v-if="c[field] && c[field] !== '—'" class="address" :title="t('common.copy') + ' · ' + c[field]"
                  @click="copyAddress(c[field])">{{ c[field] }}</button>
                <span v-else>—</span>
              </td>
              <td :title="c.state">
                <span v-if="established(c)" class="badge green">{{ t("net.filter.estab") }}</span>
                <span v-else-if="listening(c)" class="badge accent">{{ t("net.filter.listen") }}</span>
                <span v-else class="t-sub mono">{{ c.state }}</span>
              </td>
              <td :title="[c.name, c.display].filter(Boolean).join(' · ')">{{ c.name || "—" }}</td>
              <td class="mono">{{ c.pid }}</td>
              <td>
                <button class="btn ghost" :disabled="!c.pid" @click="drillToProcess({ pid: c.pid })">{{ t("net.jumpProc") }}</button>
                <button class="btn danger" :disabled="!c.name || c.pid <= 4 || killing" @click="confirmKill(c)">{{ t("common.kill") }}</button>
              </td>
            </tr>
            <tr v-if="rowWindow.end < filtered.length" key="after" class="spacer" aria-hidden="true">
              <td colspan="7" :style="{ height: (filtered.length - rowWindow.end) * rowHeight + 'px' }"></td>
            </tr>
          </component>
        </table>
        <div v-if="!rows.length" class="empty">{{ loading ? "…" : t("common.none") }}</div>
      </div>
    </div>
    <dialog ref="dialog" class="card" aria-labelledby="kill-title">
      <h2 id="kill-title">{{ t("common.kill") }} · {{ candidate?.name }} <span class="mono">PID {{ candidate?.pid }}</span></h2>
      <p>{{ zh ? "将断开该进程的所有连接，未保存的数据可能丢失。" : "All its connections will close. Unsaved work may be lost." }}</p>
      <div class="actions">
        <button class="btn" autofocus :disabled="killing" @click="dialog?.close()">{{ t("common.cancel") }}</button>
        <button class="btn danger" :disabled="killing" @click="kill">{{ killing ? "…" : t("common.killConfirm") }}</button>
      </div>
    </dialog>
  </div>
</template>

<style scoped>
.toolbar { flex-wrap: wrap; gap: 8px; }
.toolbar > div:first-child { min-width: 0; flex: 1; }
.toolbar .t-right { gap: 7px; }
.toolbar .search { width: clamp(150px, 18vw, 245px); }
.table-card { max-height: max(270px, calc(100vh - 385px)); padding: 0; overflow: hidden auto; overflow-anchor: none; }
table { width: 100%; table-layout: fixed; border-spacing: 0; font-size: 11.5px; }
th, td { padding: 0 8px; height: var(--row-height); text-align: left; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; border-bottom: 1px solid var(--line); }
th { position: sticky; top: 0; z-index: 1; height: 31px; background: var(--bg-inset); color: var(--text-2); font-weight: 500; }
.spacer td { padding: 0; border: 0; }
tbody tr:last-child td { border-bottom: none; }
tbody tr:not(.spacer):hover { background: var(--bg-hover); }
.empty { padding: 36px; text-align: center; color: var(--text-3); }
.address { display: block; width: 100%; text-align: left; padding: 4px 0; border: 0; background: transparent; color: inherit; font: inherit; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; cursor: copy; transition: color var(--t-fast) var(--ease); }
.address:hover, .address:focus-visible { color: var(--accent); }
th button { background: none; color: inherit; font: inherit; border: 0; padding: 0; }
th button:hover, th:not([aria-sort="none"])[aria-sort] { color: var(--accent); }
td .btn { padding: 3px 5px; font-size: 11px; }
td .danger { margin-left: 4px; }
.diagnostics { display: grid; grid-template-columns: 1fr minmax(390px, 1fr); gap: 12px; }
h2, form, .wave, .list-head, .numbers, .actions { display: flex; align-items: center; gap: 8px; }
h2 { margin: 0; font-size: 13px; font-weight: 600; }
.list-head { margin: 12px 0 8px; min-height: 24px; }
.adapters { max-height: 142px; overflow: hidden auto; margin-top: 8px; }
.adapter { display: grid; grid-template-columns: minmax(0, 1fr) 99px 99px; gap: 8px; align-items: center; padding: 9px 0; border-top: 1px solid var(--line); font-size: 12px; }
.name { white-space: nowrap; text-overflow: ellipsis; overflow: hidden; }
.adapter div { text-align: right; white-space: nowrap; }
small { display: block; color: var(--text-2); font-size: 11px; margin-top: 3px; }
.down { color: var(--green); }
.up { color: var(--accent); }
.probe { display: grid; grid-template-columns: minmax(0, 1fr); gap: 8px; }
form input { margin-left: auto; min-width: 0; width: 42%; }
.probe .mono { font-family: var(--font-mono); }
.presets, .wave, .numbers { display: flex; justify-content: space-between; }
.presets .btn { padding: 2px 4px; font-size: 10.5px; }
.presets [aria-pressed="true"] { background: var(--accent-soft); color: var(--accent); }
.probe-result { min-width: 0; transition: color var(--t-med) var(--ease); }
.wave { min-width: 0; margin-bottom: 8px; }
.wave i { flex: none; width: 6px; height: 6px; border-radius: 50%; background: currentColor; margin-left: auto; }
.numbers > div:not(:first-child) { color: var(--text-1); }
@media (prefers-reduced-motion: no-preference) {
  .row-move { transition: transform var(--t-med) var(--ease); }
  .row-enter-active { transition: opacity var(--t-fast) var(--ease); }
  .row-enter-from { opacity: 0; }
  .probe-result { animation: probe-in var(--t-med) var(--ease); }
  @keyframes probe-in { from { opacity: 0; transform: translateX(7px); } }
}
@media (max-width: 1100px) {
  .toolbar .search { width: 155px; }
  .toolbar .btn { padding-inline: 6px; }
}
.numbers b { display: block; margin-top: 2px; font-size: 13px; }
.numbers > div { flex: 1; }
dialog { color: var(--text-1); padding: 20px; max-width: 80vw; overflow-wrap: anywhere; }
dialog::backdrop { background: color-mix(in srgb, var(--bg) 68%, transparent); }
.actions { justify-content: flex-end; }
</style>
