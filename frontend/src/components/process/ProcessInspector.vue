<script setup lang="ts">
import { computed, ref, shallowRef, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { i18n, t } from "../../i18n";
import { pushToast } from "../../store/toast";
import type { PriorityLevel, ProcInfo, ProcessDetail, TrimMemoryResult } from "../../types";
import Seg from "../Seg.vue";
import { fmtBytes, fmtDurationShort, fmtSpeed, pctColor } from "../../utils";
import Sparkline from "../common/Sparkline.vue";

const props = withDefaults(defineProps<{
  pid: number;
  process?: ProcInfo;
  icon?: string | null;
  paused?: boolean;
  busy: boolean;
}>(), { paused: undefined });
const emit = defineEmits<{
  close: [];
  select: [pid: number];
  pause: [pid: number, paused: boolean];
  open: [path: string];
  end: [pid: number, tree: boolean];
}>();

const detail = shallowRef<ProcessDetail>();
const error = ref("");
const copyError = ref("");
const copied = ref(false);
const confirmTree = ref<boolean | null>(null);
const body = ref<HTMLElement>();
const cpu = shallowRef<number[]>([]);
const memory = shallowRef<number[]>([]);
const name = computed(() => detail.value?.display || props.process?.display || detail.value?.name || props.process?.name);
const paused = computed(() => props.paused ?? (detail.value
  ? detail.value.suspended || detail.value.status === "suspended"
  : props.process?.status === "suspended"));
const status = computed(() => {
  if (paused.value) return "suspended";
  const state = detail.value?.status ?? props.process?.status;
  return state === "suspended" ? "running" : state || "other";
});

const signer = computed(() => detail.value?.signerStatus ?? "unknown");
const priorities: PriorityLevel[] = ["idle", "below_normal", "normal", "above_normal", "high", "realtime"];
const priorityOptions = computed(() => priorities.map(value => ({
  value,
  label: i18n.locale === "en" && value.endsWith("_normal")
    ? (value === "below_normal" ? "Below" : "Above")
    : t("proc.priority." + value),
})));
const confirmRealtime = ref(false);
const action = ref<"priority" | "affinity" | "trim" | null>(null);
const locked = computed(() => props.busy || !!action.value || !props.pid);
const trimCount = ref(0);
let revision = 0;

// 不经 JS number 中转，按系统允许的位编号，兼容 64 位和非连续掩码。
function parseMask(hex?: string) {
  if (!hex || !/^(?:0x)?[a-f0-9]{1,16}$/i.test(hex)) return 0n;
  return BigInt("0x" + hex.replace(/^0x/i, ""));
}
const systemMask = computed(() => parseMask(detail.value?.systemAffinityMaskHex));
const processMask = computed(() => parseMask(detail.value?.affinityMaskHex) & systemMask.value);
const draft = ref<bigint | null>(null);
const mask = computed(() => draft.value ?? processMask.value);
const cores = computed(() => {
  const list = [];
  for (let id = 0; id < 64; id++) {
    const bit = 1n << BigInt(id);
    if (systemMask.value & bit) list.push({ id, bit });
  }
  return list;
});
const halfMask = computed(() => cores.value.slice(0, Math.ceil(cores.value.length / 2))
  .reduce((bits, core) => bits | core.bit, 0n));
const selectedCount = computed(() => cores.value.filter(core => mask.value & core.bit).length);
function editMask(bits: bigint) {
  if (locked.value || !bits || (bits & ~systemMask.value)) return;
  draft.value = bits === processMask.value ? null : bits;
}

// 写入前后使旧轮询失效，切换 PID 后迟到的结果不能改写新进程。
async function runAction(kind: NonNullable<typeof action.value>, perform: (pid: number) => Promise<{
  message: string; patch?: Partial<ProcessDetail>;
}>) {
  const target = detail.value;
  if (!target || locked.value) return;
  const token = ++revision;
  action.value = kind;
  confirmRealtime.value = false;
  try {
    const result = await perform(target.pid);
    pushToast(result.message, { kind: "success", detail: target.name + " · PID " + target.pid });
    if (revision !== token) return;
    if (result.patch) detail.value = { ...target, ...result.patch };
    if (kind === "affinity") draft.value = null;
    if (kind === "trim") trimCount.value++;
  } catch (e) {
    pushToast(target.name + " · PID " + target.pid, { kind: "error", detail: String(e) });
  } finally {
    if (revision === token) action.value = null;
  }
}
function changePriority(priority: PriorityLevel) {
  if (locked.value) return;
  if (priority === "realtime") {
    confirmRealtime.value = priority !== detail.value?.priority;
    return;
  }
  confirmRealtime.value = false;
  if (priority !== detail.value?.priority) void setPriority(priority);
}
function setPriority(priority: PriorityLevel) {
  return runAction("priority", async pid => {
    await invoke("set_process_priority", { pid, priority });
    return { message: t("proc.priority") + " · " + t("proc.priority." + priority), patch: { priority } };
  });
}
function applyAffinity() {
  if (!mask.value || mask.value === processMask.value || (mask.value & ~systemMask.value)) return;
  const maskHex = "0x" + mask.value.toString(16);
  return runAction("affinity", async pid => {
    await invoke("set_process_affinity", { pid, maskHex });
    return { message: t("proc.affinity") + " · " + maskHex, patch: { affinityMaskHex: maskHex } };
  });
}
function trim() {
  return runAction("trim", async pid => {
    const { freedBytes } = await invoke<TrimMemoryResult>("trim_process_memory", { pid });
    return { message: freedBytes > 0 ? t("proc.trimmed", { freed: fmtBytes(freedBytes) }) : t("proc.trimNoGain") };
  });
}
function escape() {
  if (confirmRealtime.value) confirmRealtime.value = false;
  else if (confirmTree.value != null) confirmTree.value = null;
  else emit("close");
}

// Windows 的参数列表含空格或双引号时要恢复引号和反斜线，复制后才能保留参数边界。
function quoteArg(arg: string) {
  if (arg && !/[\s"]/.test(arg)) return arg;
  const escaped = arg.replace(/(\\*)"/g, '$1$1\\"').replace(/(\\+)$/, '$1$1');
  return '"' + escaped + '"';
}
const command = computed(() => detail.value?.cmd.map(quoteArg).join(" ") || "");

let copyTimer: number | undefined;
async function copy() {
  const pid = props.pid;
  copyError.value = "";
  try {
    await navigator.clipboard.writeText(command.value);
    if (pid !== props.pid) return;
    copied.value = true;
    pushToast(t("common.copied"), { kind: "success", detail: t("proc.inspector.cmd") + " · PID " + pid });
    clearTimeout(copyTimer);
    copyTimer = window.setTimeout(() => { copied.value = false; }, 1600);
  } catch (e) {
    if (pid === props.pid) copyError.value = String(e);
  }
}
function resetTrace() {
  revision++;
  action.value = null;
  draft.value = null;
  confirmRealtime.value = false;
  trimCount.value = 0;
  cpu.value = [];
  memory.value = [];
  confirmTree.value = null;
  copied.value = false;
  copyError.value = "";
  body.value?.scrollTo(0, 0);
}

// 每次选择独立管理定时器与请求有效期，A → B → A 的迟到响应也不会混入新轨迹。
watch(() => props.pid, (pid, _, cleanup) => {
  let disposed = false, pending = false;
  let timer: number | undefined;
  detail.value = undefined;
  error.value = "";
  resetTrace();

  async function refresh() {
    if (disposed || pending || document.hidden || action.value) return;
    const request = revision;
    pending = true;
    try {
      const data = await invoke<ProcessDetail>("get_process_detail", { pid });
      if (disposed || document.hidden || data.pid !== pid || request !== revision) return;
      if (detail.value && data.startTimeSecs !== detail.value.startTimeSecs) resetTrace();
      if (data.systemAffinityMaskHex !== detail.value?.systemAffinityMaskHex ||
          draft.value === parseMask(data.affinityMaskHex)) draft.value = null;
      detail.value = data;
      error.value = "";
      cpu.value = [...cpu.value.slice(-39), data.cpu];
      memory.value = [...memory.value.slice(-39), data.mem];
    } catch (e) {
      if (disposed || request !== revision) return;
      detail.value = undefined;
      resetTrace();
      error.value = String(e);
    } finally {
      pending = false;
    }
  }
  function syncVisibility() {
    clearInterval(timer);
    if (document.hidden) return;
    void refresh();
    timer = window.setInterval(refresh, 2000);
  }
  document.addEventListener("visibilitychange", syncVisibility);
  syncVisibility();
  cleanup(() => {
    revision++;
    disposed = true;
    clearInterval(timer);
    clearTimeout(copyTimer);
    document.removeEventListener("visibilitychange", syncVisibility);
  });
}, { immediate: true });

function end() {
  if (confirmTree.value == null || !detail.value) return;
  emit("end", props.pid, confirmTree.value);
  confirmTree.value = null;
}
</script>

<template>
  <aside class="card flat inspector" :aria-label="t('proc.inspector.title')" @keydown.esc.stop="escape">
    <header :key="pid">
      <img v-if="icon" :src="icon" alt="" draggable="false" />
      <span v-else class="placeholder">{{ name?.[0]?.toUpperCase() || '·' }}</span>
      <div class="title">
        <h2 :title="name">{{ name || t("proc.inspector.title") }}</h2>
        <div v-if="detail?.company || process?.company" class="company selectable" :title="detail?.company || process?.company || ''">
          {{ detail?.company || process?.company }}
        </div>
        <div class="line">
          <span class="mono">PID {{ pid }}</span>
          <span v-if="detail || process" class="badge" :class="{ orange: paused, green: status === 'running' }">{{ t("proc.status." + status) }}</span>
          <span v-if="detail" class="badge" :class="{ green: signer === 'verified', orange: signer === 'unsigned' }">
            <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5">
              <path d="M8 1 14 3.5V7Q14 12 8 15Q2 12 2 7V3.5Z" />
              <path v-if="signer === 'verified'" d="m5 8 2 2 4-4" />
              <path v-else-if="signer === 'unsigned'" d="M8 4v5m0 1v1" />
            </svg>{{ t('proc.signer.' + signer) }}
          </span>
        </div>
      </div>
      <button class="btn ghost" :aria-label="t('common.close')" @click="emit('close')">
        <svg width="16" height="16" viewBox="0 0 16 16" stroke="currentColor" stroke-width="1.7"><path d="m3 3 10 10M3 13 13 3" /></svg>
      </button>
    </header>
    <div v-if="error" class="err-banner" role="alert">{{ error }}</div>
    <div v-else-if="!detail" class="empty">{{ t("ov.connecting") }}</div>
    <template v-else>
      <div v-if="confirmTree == null" class="actions">
        <button class="btn" :disabled="locked" @click="emit('pause', pid, !paused)">{{ t(paused ? 'common.resume' : 'common.pause') }}</button>
        <button class="btn" :disabled="!detail.path" @click="detail.path && emit('open', detail.path)">{{ t('common.openLocation') }}</button>
        <button class="btn danger" :disabled="locked" @click="confirmTree = false">{{ t("common.kill") }}</button>
        <button class="btn danger" :disabled="locked" @click="confirmTree = true">{{ t("common.killTree") }}</button>
      </div>
      <div v-else class="confirm line">
        <span>{{ t(confirmTree ? "common.killTree" : "common.kill") }}?</span>
        <button class="btn" @click="confirmTree = null">{{ t("common.cancel") }}</button>
        <button class="btn danger" :disabled="busy" @click="end">{{ t("common.killConfirm") }}</button>
      </div>
      <div :key="detail.startTimeSecs" ref="body" class="scroll" :inert="confirmTree != null">
        <section>
          <h3>{{ t("proc.inspector.wave") }}<span class="mono">{{ cpu.length }} / 40</span></h3>
          <div class="waves">
            <div>
              <div class="line">CPU <b class="mono" :style="{ color: pctColor(detail.cpu) }">{{ detail.cpu.toFixed(1) }}%</b></div>
              <Sparkline :values="cpu" :width="138" :height="36" />
            </div>
            <div>
              <div class="line">{{ t("proc.col.mem") }} <b class="mono">{{ fmtBytes(detail.mem) }}</b></div>
              <Sparkline :values="memory" :max="null" :width="138" :height="36" color="var(--teal)" />
            </div>
          </div>
          <div class="line growth" :class="detail.memTrend">
            <span v-if="detail.memTrend === 'leaking' || detail.memTrend === 'rising'">
              {{ t(detail.memTrend === 'leaking' ? 'proc.memLeaking' : 'proc.memRising') }}
              <b class="mono">↗ +{{ fmtBytes(detail.memGrowthBytes) }}</b>
            </span>
            <span v-else>{{ t('proc.col.mem') }}</span>
            <button class="btn" :disabled="locked" @click="trim">
              <svg :key="trimCount" :class="{ trimmed: trimCount }" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.6">
                <path d="M1 8h14M5 2l3 3 3-3M5 14l3-3 3 3"/>
              </svg>{{ t("proc.trimMem") }}
            </button>
          </div>
          <dl>
            <div><dt>{{ t("proc.inspector.vmem") }}</dt><dd class="mono">{{ fmtBytes(detail.virtualMem) }}</dd></div>
            <div><dt>{{ t("proc.inspector.runtime") }}</dt><dd class="mono">{{ fmtDurationShort(detail.runTimeSecs) }}</dd></div>
            <div><dt>{{ t("ov.diskRead") }}</dt><dd class="mono">{{ fmtSpeed(detail.diskRead) }}</dd></div>
            <div><dt>{{ t("ov.diskWrite") }}</dt><dd class="mono">{{ fmtSpeed(detail.diskWrite) }}</dd></div>
            <div><dt>{{ t("ov.netDown") }}</dt><dd class="mono">{{ fmtSpeed(detail.netRx) }}</dd></div>
            <div><dt>{{ t("ov.netUp") }}</dt><dd class="mono">{{ fmtSpeed(detail.netTx) }}</dd></div>
          </dl>
          <div class="line parent">
            {{ t("proc.inspector.parent") }}
            <button v-if="detail.parentPid != null && detail.parentPid !== pid" class="btn ghost" @click="emit('select', detail.parentPid)">
              <span :title="detail.parentName || ''">{{ detail.parentName }}</span>
              <span class="mono">PID {{ detail.parentPid }} ↗</span>
            </button>
            <span v-else>—</span>
          </div>
        </section>
        <section class="controls">
          <h3>{{ t("proc.priority") }}<span>{{ t('proc.priority.' + (detail.priority || 'normal')) }}</span></h3>
          <Seg class="priority" :model-value="detail.priority || 'normal'" :options="priorityOptions"
            :inert="locked" :aria-label="t('proc.priority')" @update:model-value="changePriority" />
          <div v-if="confirmRealtime" class="warning" role="alert">
            {{ i18n.locale === 'en' ? 'Realtime priority can make Windows unresponsive. Continue?' : '实时优先级可能导致系统失去响应，确认继续？' }}
            <div class="line">
              <button class="btn" @click="confirmRealtime = false">{{ t("common.cancel") }}</button>
              <button class="btn danger" :disabled="locked" @click="setPriority('realtime')">{{ t("common.confirm") }}</button>
            </div>
          </div>
          <template v-if="systemMask && processMask">
            <h3 class="affinity">{{ t("proc.affinity") }}
              <span class="mono" :title="'0x' + mask.toString(16)">{{ selectedCount }} / {{ cores.length }}</span>
            </h3>
            <div class="line presets">
              <button class="btn" :disabled="locked" @click="editMask(systemMask)">{{ t("proc.affinityAll") }}</button>
              <button class="btn" :disabled="locked || cores.length < 2" @click="editMask(halfMask)">{{ t("proc.affinityFirst") }}</button>
              <button class="btn" :disabled="locked || cores.length < 2" @click="editMask(systemMask ^ halfMask)">{{ t("proc.affinitySecond") }}</button>
            </div>
            <div class="cores mono">
              <button v-for="core in cores" :key="core.id" :aria-label="'CPU ' + core.id"
                :disabled="locked || mask === core.bit" :aria-pressed="!!(mask & core.bit)"
                @click="editMask(mask ^ core.bit)">{{ core.id }}</button>
            </div>
            <div v-if="mask !== processMask" class="line apply">
              <button class="btn ghost" :disabled="locked" @click="draft = null">{{ t("common.reset") }}</button>
              <button class="btn primary" :disabled="locked" @click="applyAffinity">{{ t("proc.affinityApply") }}</button>
            </div>
          </template>
        </section>
        <section>
          <h3>{{ t("proc.inspector.cmd") }}
            <button class="btn ghost" :disabled="!command" @click="copy">{{ t(copied ? 'common.copied' : 'common.copy') }}</button>
          </h3>
          <div v-if="copyError" class="err-banner" role="alert">{{ copyError }}</div>
          <pre class="mono selectable">{{ command || '—' }}</pre>
          <h3>{{ t("proc.inspector.path") }}</h3>
          <p class="mono selectable">{{ detail.path || '—' }}</p>
          <h3>{{ t("proc.inspector.cwd") }}</h3>
          <p class="mono selectable">{{ detail.cwd || '—' }}</p>
        </section>
        <section>
          <h3>{{ t("proc.inspector.conns") }}<span class="mono">{{ detail.connections.length }}</span></h3>
          <div v-if="!detail.connections.length" class="empty">{{ t("proc.inspector.noConns") }}</div>
          <div v-else class="connections">
            <table>
              <thead><tr><th>{{ t("net.col.proto") }}</th><th>{{ t("net.col.local") }}</th><th>{{ t("net.col.remote") }}</th><th>{{ t("net.col.state") }}</th></tr></thead>
              <tbody class="mono selectable">
                <tr v-for="(c, i) in detail.connections" :key="i">
                  <td :title="c.protocol">{{ c.protocol }}</td><td :title="c.local">{{ c.local }}</td>
                  <td :title="c.remote">{{ c.remote }}</td><td :title="c.state">{{ c.state }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>
      </div>
    </template>
  </aside>
</template>

<style scoped>
.inspector {
  flex: none;
  width: clamp(354px, 29vw, 390px);
  display: flex;
  flex-direction: column;
  padding: 0;
  overflow: hidden;
  font-size: 11.5px;
}
header, .line, h3 { display: flex; gap: 7px; align-items: center; justify-content: space-between; }
header { padding: 14px 14px 10px; gap: 10px; }
img, .placeholder { width: 34px; height: 34px; flex: none; }
.placeholder { display: grid; place-items: center; background: var(--accent-soft); color: var(--accent); border-radius: 8px; font-size: 16px; }
.title { min-width: 0; flex: 1; }
.company { font-size: 11px; color: var(--text-2); overflow: hidden; white-space: nowrap; text-overflow: ellipsis; margin-bottom: 5px; }
.title .badge { padding-inline: 4px; }
.title .line { justify-content: flex-start; color: var(--text-2); font-size: 11px; }
h2, .parent button span:first-child, th, td { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
h2 { margin: 0 0 4px; font-size: 14px; font-weight: 600; }
.actions, .waves, dl { display: grid; grid-template-columns: repeat(2, minmax(0,1fr)); gap: 6px; }
.actions, .confirm { padding: 0 14px 12px; }
.actions .btn { justify-content: center; }
.confirm { color: var(--red); }
.confirm span { margin-right: auto; }
.scroll { overflow: hidden auto; min-height: 0; }
section { padding: 12px 14px; border-top: 1px solid var(--line); }
h3 { margin: 0 0 9px; font-size: 12px; font-weight: 600; }
h3 span, dt, .line { color: var(--text-2); font-weight: 400; }
.waves > div { background: var(--bg-inset); padding: 8px 6px 5px; border-radius: 6px; }
.waves .line { font-size: 10.5px; margin-bottom: 6px; gap: 3px; white-space: nowrap; }
.waves b { color: var(--text-1); }
.waves svg { width: 100%; }
.growth { margin-top: 8px; }
.growth.rising, .growth.leaking, .warning {
  padding: 6px 8px;
  border-radius: 6px;
  color: var(--orange);
  background: color-mix(in srgb, currentColor 9%, transparent);
  border: 1px solid color-mix(in srgb, currentColor 24%, transparent);
}
.growth.leaking { color: var(--red); }
.growth .btn, .presets .btn { font-size: 11px; padding-inline: 7px; }
.growth b { white-space: nowrap; }
.priority { width: 100%; }
.priority[inert] { opacity: .6; }
.priority :deep(button) { flex: auto; padding: 5px 2px; font-size: 11px; }
.priority :deep(.seg-thumb) { background: var(--accent-soft); border-color: color-mix(in srgb, var(--accent) 35%, transparent); }
.priority :deep(button.active) { color: var(--accent); }
.warning, .warning .line, .apply { margin-top: 8px; }
.warning .line, .apply { justify-content: flex-end; }
.affinity { margin-top: 14px; }
.presets .btn { flex: 1; justify-content: center; }
.cores { display: grid; grid-template-columns: repeat(8,minmax(0,1fr)); gap: 4px; margin-top: 8px; }
.cores button {
  height: 23px;
  font: inherit;
  font-size: 11px;
  padding: 0;
  border: 1px solid var(--line);
  background: var(--bg-inset);
  color: var(--text-2);
  border-radius: 4px;
  transition: background var(--t-med), color var(--t-fast), border-color var(--t-fast), transform var(--t-fast) var(--ease);
}
.cores button[aria-pressed="true"] {
  background: var(--accent-soft);
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 50%, transparent);
}
.cores button:hover:not(:disabled) { border-color: var(--accent); }
.cores button:active:not(:disabled) { transform: scale(.9); }
@media (prefers-reduced-motion: no-preference) {
  header, .scroll, .apply, .warning { animation: slide-in var(--t-med) var(--ease); }
  .trimmed { animation: compact var(--t-slow) var(--ease); }
}
@keyframes slide-in { from { opacity: 0; transform: translateX(8px); } }
@keyframes compact { 35% { transform: scaleY(.36); color: var(--green); } 65% { transform: scaleY(1.12); } }
dl { margin: 14px 0 8px; gap: 10px 16px; }
dl div { display: flex; justify-content: space-between; align-items: center; font-size: 11px; }
dd { margin: 0; }
.parent button { max-width: 76%; color: var(--accent); padding: 3px; }
pre, p { white-space: pre-wrap; overflow-wrap: anywhere; margin: 0; color: var(--text-2); font-size: 11px; line-height: 1.5; }
pre { background: var(--bg-inset); padding: 8px; border-radius: 5px; max-height: 110px; overflow: hidden auto; }
pre + h3, p + h3 { margin: 12px 0 4px; }
.connections { overflow: hidden auto; max-height: 260px; }
table { width: 100%; table-layout: fixed; border-spacing: 0; text-align: left; font-size: 10.5px; }
th, td { padding: 6px 3px; border-bottom: 1px solid var(--line); }
th { position: sticky; top: 0; z-index: 1; background: var(--bg-inset); width: 30%; color: var(--text-2); font-weight: 500; }
th:first-child { width: 15%; }
th:last-child { width: 25%; }
.err-banner { margin: 8px; overflow-wrap: anywhere; }
.empty { text-align: center; color: var(--text-2); padding: 18px; }
</style>
