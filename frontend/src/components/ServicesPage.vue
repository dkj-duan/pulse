<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { ServiceInfo } from "../types";
import { drillToProcess } from "../store/navigation";
import { i18n, t } from "../i18n";
import SearchField from "./common/SearchField.vue";
import DangerDialog from "./common/DangerDialog.vue";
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
const pending = shallowRef<{ service: ServiceInfo; action: Action }>();
function requestAction(service: ServiceInfo, action: Action) {
  if (action === "start") void control(service, action);
  else pending.value = { service, action };
}
function confirmAction() {
  if (!pending.value) return;
  const { service, action } = pending.value;
  pending.value = undefined;
  const current = services.value.find(s => s.name === service.name && s.pid === service.pid);
  if (current) void control(current, action);
}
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
  <div class="page workbench">
    <header class="toolbar">
      <h1>{{ t("svc.title") }}</h1>
      <span class="t-sub mono">{{ summary }}</span>
      <div class="t-right">
        <button class="btn" :disabled="loading" @click="poll">{{ t("common.refresh") }}</button>
      </div>
    </header>
    <div class="subbar">
      <Seg v-model="filter" :options="filters" />
      <SearchField v-model="query" :placeholder="t('common.search')" />
    </div>
    <DangerDialog v-if="pending" :title="t('svc.' + pending.action) + ' · ' + pending.service.name"
      :confirm-label="t('svc.' + pending.action)" @cancel="pending = undefined" @confirm="confirmAction">
      {{ pending.service.display }} · <span class="mono">PID {{ pending.service.pid }}</span>
    </DangerDialog>
    <div class="page-body rise">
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
                <button v-if="s.pid > 0" class="btn sm ghost mono pid" :title="t('net.jumpProc')"
                  @click="drillToProcess({ pid: s.pid })">{{ s.pid }}</button>
                <span v-else class="t-sub">—</span>
              </td>
              <td>
                <div class="actions" :aria-busy="busy.has(s.name)">
                  <button v-for="action in actions" :key="action" class="btn sm"
                    :class="{ danger: action === 'stop' && available(s, action) }"
                    :disabled="!available(s, action)" @click="requestAction(s, action)">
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
.pid.btn { font-family: var(--font-mono); color: var(--accent); padding-inline: 0; }
td:first-child { line-height: 16px; }
.actions { display: flex; gap: 5px; }
.actions .btn { padding-inline: 8px; justify-content: center; width: 60px; }
</style>
