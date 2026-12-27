<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { ServiceInfo } from "../types";
import { drillToProcess } from "../store/navigation";
import { i18n, t } from "../i18n";
import Seg from "./Seg.vue";

const services = shallowRef<ServiceInfo[]>([]);
const filter = ref("all");
const query = ref("");
const filters = computed(() => ["all", "running", "stopped", "auto"].map(value => ({
  value, label: t("svc.filter." + value),
})));
const summary = computed(() => t("svc.summary", {
  total: services.value.length,
  running: services.value.filter(s => s.state === "running").length,
  stopped: services.value.filter(s => s.state === "stopped").length,
}));
const rows = computed(() => {
  const q = query.value.trim().toLowerCase();
  return services.value.filter(s =>
    (filter.value === "all" || (filter.value === "auto" ? s.startType === "auto" : s.state === filter.value))
    && [s.name, s.display, String(s.pid)].some(value => value.toLowerCase().includes(q)));
});

const actions = ["start", "stop", "restart"] as const;
type Action = typeof actions[number];
const busy = ref(new Map<string, Action>());
const loading = ref(false);
const error = ref("");
const readError = ref("");
let revision = 0;

function available(s: ServiceInfo, action: Action) {
  if (busy.value.has(s.name)) return false;
  if (action !== "stop" && s.startType === "disabled") return false;
  if (action === "start") return s.state === "stopped";
  return s.state === "running" || s.state === "paused";
}

async function refresh(force = false) {
  if (document.hidden || (loading.value && !force)) return;
  const request = ++revision;
  loading.value = true;
  try {
    const list = await invoke<ServiceInfo[]>("get_services");
    if (request !== revision) return;
    services.value = list;
    readError.value = "";
  } catch (e) {
    if (request === revision) readError.value = String(e);
  } finally {
    if (request === revision) loading.value = false;
  }
}

async function control(s: ServiceInfo, action: Action) {
  if (!available(s, action)) return;
  busy.value.set(s.name, action);
  error.value = "";
  try {
    await invoke("control_service", { name: s.name, action });
  } catch (e) {
    const hint = i18n.locale === "zh" ? "请以管理员身份运行 Pulse" : "Run Pulse as administrator";
    error.value = s.name + " · " + String(e) + (/权限|拒绝|access denied/i.test(String(e)) ? " · " + hint : "");
  } finally {
    await refresh(true);
    busy.value.delete(s.name);
  }
}

let timer: number;
function poll() { void refresh(); }
onMounted(() => {
  poll();
  timer = window.setInterval(poll, 5000);
  document.addEventListener("visibilitychange", poll);
});
onBeforeUnmount(() => {
  window.clearInterval(timer);
  document.removeEventListener("visibilitychange", poll);
});
</script>

<template>
  <div class="page rise">
    <header class="toolbar">
      <div>
        <h1>{{ t("svc.title") }}</h1>
        <div class="t-sub mono">{{ summary }}</div>
      </div>
      <div class="t-right">
        <Seg v-model="filter" :options="filters" />
        <input v-model="query" type="search" class="search" :placeholder="t('common.search')" />
        <button class="btn" :disabled="loading" @click="poll">{{ t("common.refresh") }}</button>
      </div>
    </header>
    <div class="page-body">
      <div v-if="error || readError" class="err-banner" role="alert">
        {{ error || readError }}
        <button class="btn" @click="error = readError = ''">{{ t("common.close") }}</button>
      </div>
      <div class="card table-card">
        <table>
          <thead><tr>
            <th>{{ t("svc.col.name") }}</th>
            <th style="width: 15%">{{ t("svc.col.state") }}</th>
            <th style="width: 13%">{{ t("svc.col.startType") }}</th>
            <th style="width: 88px">PID</th>
            <th style="width: 218px">{{ t("svc.col.action") }}</th>
          </tr></thead>
          <TransitionGroup tag="tbody" name="row">
            <tr v-for="s in rows" :key="s.name">
              <td :title="s.display + ' · ' + s.name">
                {{ s.display || s.name }}<div class="t-sub mono">{{ s.name }}</div>
              </td>
              <td><span class="badge" :class="s.state === 'running' ? 'green' : s.state === 'stopped' ? '' : 'orange'">
                {{ t("svc.state." + s.state) }}
              </span></td>
              <td>{{ t("svc.startType." + (s.startType === "未知" ? "other" : s.startType)) }}</td>
              <td>
                <button v-if="s.pid > 0" class="btn ghost mono pid" :title="t('net.jumpProc')"
                  @click="drillToProcess({ pid: s.pid })">{{ s.pid }}</button>
                <span v-else class="t-sub">—</span>
              </td>
              <td>
                <div class="actions" :aria-busy="busy.has(s.name)">
                  <button v-for="action in actions" :key="action" class="btn"
                    :class="{ danger: action === 'stop' && available(s, action) }"
                    :disabled="!available(s, action)" @click="control(s, action)">
                    {{ busy.get(s.name) === action ? "…" : t("svc." + action) }}
                  </button>
                </div>
              </td>
            </tr>
          </TransitionGroup>
        </table>
        <div v-if="!rows.length" class="empty">{{ loading ? "…" : t("common.none") }}</div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.toolbar { flex-wrap: wrap; gap: 8px; }
.toolbar .search { width: clamp(150px, 18vw, 245px); }
.table-card { padding: 0; overflow-x: hidden; overflow-y: auto; }
table { width: 100%; table-layout: fixed; border-spacing: 0; font-size: 12px; }
th, td { padding: 9px 12px; text-align: left; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; border-bottom: 1px solid var(--line); }
th { position: sticky; top: 0; z-index: 1; background: var(--bg-inset); color: var(--text-2); font-size: 11px; font-weight: 500; }
tbody tr:last-child td { border-bottom: none; }
tbody tr:hover { background: var(--bg-hover); }
.empty { padding: 36px; text-align: center; color: var(--text-3); }
.row-move, .row-enter-active, .row-leave-active { transition: transform var(--t-med) var(--ease), opacity var(--t-fast); }
.row-enter-from, .row-leave-to { opacity: 0; }
.row-leave-active { position: absolute; pointer-events: none; }
.table-card { max-height: calc(100vh - 140px); }
.pid.btn { font-family: var(--font-mono); color: var(--accent); padding-inline: 0; }
.actions { display: flex; gap: 5px; }
.actions .btn { padding-inline: 8px; justify-content: center; min-width: 46px; }
</style>
