<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { applyProfile, BAR_ITEM_CANDIDATES, PROFILES, settingsState, updateSettings, WIDGET_ITEMS } from "../store/settings";
import { latest, staticInfo } from "../store/telemetry";
import { pushToast } from "../store/toast";
import { i18n, t } from "../i18n";
import { fmtBytes } from "../utils";
import type { AlertConfig, DataDirInfo, Locale, ThemeMode, UpdateMeta, WidgetMode } from "../types";
import Seg from "./Seg.vue";

const cfg = computed(() => settingsState.data);
const autoProfile = computed(() => cfg.value.autoProfile);
const gpus = computed(() => latest.value?.gpus ?? []);
const gpuIndex = computed(() => gpus.value[cfg.value.selectedGpuIndex] ? cfg.value.selectedGpuIndex : 0);
const widget = computed(() => cfg.value.widget);
const alert = computed(() => cfg.value.alert);
const zh = computed(() => i18n.locale === "zh");
const sections = ["profile", "appearance", "widget", "alerts", "storage", "shortcuts"];
const shortcuts = [
  ["Ctrl+Alt+P", "set.hotkeyMain"], ["Ctrl+Alt+W", "set.hotkeyWidget"], ["Ctrl+K", "set.hotkeyCmd"],
];
const profilePaths = {
  default: "M3 12h5l2-6 4 12 2-6h5",
  gaming: "M8 7h8c4 0 5 7 5 10s-4 1-6-2H9c-2 3-6 5-6 2S4 7 8 7ZM7 11h4m-2-2v4m6-2h.1m2 2h.1",
  battery: "M3 7h16v10H3zM22 10v4M6 10v4m3-4v4m3-4v4",
  debug: "M16 10a6 6 0 1 1-12 0 6 6 0 1 1 12 0ZM15 15l6 6M7 10h2l1-2 1 4 1-2h1",
};
const intervals = [250, 500, 1000, 2000, 3000, 5000].map(value => ({
  value, label: value < 1000 ? value + "ms" : value / 1000 + "s",
}));
const autoSwitches = [
  ["fullscreenToGaming", "set.autoFullscreen"],
  ["batteryToSaver", "set.autoBattery"],
] as const;
const restoreProfiles = computed(() => PROFILES.map(p => ({ value: p.id, label: t(p.labelKey) })));
const idleOptions = computed(() => [
  { value: 0, label: t("set.idleOff") },
  { value: 30, label: "30s" },
  { value: 60, label: "1m" },
  { value: 180, label: "3m" },
]);
const locales: { value: Locale; label: string }[] = [
  { value: "zh", label: "中文" }, { value: "en", label: "English" },
];
const themes = computed(() => (["auto", "light", "dark"] as ThemeMode[]).map(value => ({
  value, label: t("set.theme." + value),
})));
const modes = computed(() => (["card", "pill", "bar"] as WidgetMode[]).map(value => ({
  value, label: t("set.widgetMode." + value),
})));
const widgetSwitches = [
  ["clickThrough", "set.widgetClickThrough"], ["locked", "set.widgetLocked"], ["showSpark", "set.widgetSpark"],
] as const;
const sliders = [
  { key: "opacity", label: "set.widgetOpacity", min: 0.35, max: 1 },
  { key: "fontScale", label: "set.widgetScale", min: 0.85, max: 1.2 },
] as const;

const error = ref("");
function report(e: unknown) { error.value = String(e); }
function jump(section: string) {
  document.getElementById("settings-" + section)?.scrollIntoView({ behavior: "smooth", block: "start" });
}

// 后端每次写入都会返回整份配置，串行提交避免旧响应覆盖新的操作。
let writes = Promise.resolve();
function enqueue(job: () => Promise<unknown>): Promise<void> {
  writes = writes.then(async () => { await job(); }).catch(report);
  return writes;
}
function save(patch: Parameters<typeof updateSettings>[0]) {
  return enqueue(() => updateSettings(patch));
}
function switchProfile(profile: typeof PROFILES[number]) {
  return enqueue(async () => {
    await applyProfile(profile.id);
    pushToast(t("profile.title") + " · " + t(profile.labelKey), { kind: "success", detail: t(profile.descKey) });
  });
}
async function selectGpu(e: Event) {
  const select = e.target as HTMLSelectElement;
  await save({ selectedGpuIndex: Number(select.value) });
  select.value = String(gpuIndex.value);
}

const itemGroups = [
  { key: "items", label: "set.widgetItems", options: WIDGET_ITEMS, min: 1, max: WIDGET_ITEMS.length },
  { key: "barItems", label: "set.widgetBarItems", options: BAR_ITEM_CANDIDATES, min: 2, max: 5 },
] as const;
type ItemGroup = typeof itemGroups[number];
function itemDisabled(group: ItemGroup, key: string) {
  const current = widget.value[group.key];
  return current.includes(key) ? current.length <= group.min : current.length >= group.max;
}
function toggleItem(group: ItemGroup, key: string) {
  return enqueue(async () => {
    // 排队期间可能已有其他指标被勾选，按最新配置再次校验数量。
    if (itemDisabled(group, key)) return;
    const current = widget.value[group.key];
    const items = current.includes(key) ? current.filter(k => k !== key) : [...current, key];
    await updateSettings({ widget: { [group.key]: items } });
  });
}
function saveHost(e: Event) {
  const input = e.target as HTMLInputElement;
  const pingHost = input.value.trim();
  if (!pingHost || /[\s/:]/.test(pingHost)) {
    input.value = widget.value.pingHost;
    error.value = zh.value ? "请输入 IPv4 地址或主机名" : "Enter an IPv4 address or hostname";
    return;
  }
  input.value = pingHost;
  void save({ widget: { pingHost } }).then(() => { input.value = widget.value.pingHost; });
}

type Slider = typeof sliders[number]["key"];
const preview = ref<Partial<Record<Slider, number>>>({});
const queuedSliders = new Set<Slider>();
function slide(key: Slider, e: Event) {
  preview.value[key] = (e.target as HTMLInputElement).valueAsNumber;
  if (queuedSliders.has(key)) return;
  queuedSliders.add(key);
  void enqueue(async () => {
    queuedSliders.delete(key);
    const value = preview.value[key];
    try {
      await updateSettings({ widget: { [key]: value } });
    } finally {
      if (!queuedSliders.has(key)) delete preview.value[key];
    }
  });
}

const rules = [
  { label: "set.alertCpu", enabled: "cpuEnabled", key: "cpuPct", unit: "%", max: 100 },
  { label: "set.alertMem", enabled: "memEnabled", key: "memPct", unit: "%", max: 100 },
  { label: "set.alertDisk", enabled: "diskEnabled", key: "diskFreeGb", unit: "GB", max: undefined },
  { label: "set.alertGpuTemp", enabled: "gpuTempEnabled", key: "gpuTemp", unit: "°C", max: 150 },
  { label: "set.alertNetDaily", enabled: "netDailyEnabled", key: "netDailyGb", unit: "GB", max: undefined },
  { label: "set.alertProcCpu", enabled: "procCpuEnabled", key: "procCpuPct", unit: "%", max: 100 },
] as const;
type Threshold = typeof rules[number]["key"] | "cpuSecs";
async function changeThreshold(key: Threshold, e: Event) {
  const input = e.target as HTMLInputElement;
  if (!input.checkValidity() || !Number.isFinite(input.valueAsNumber)) {
    report(input.validationMessage);
  } else {
    const patch: Partial<AlertConfig> = { [key]: input.valueAsNumber };
    await save({ alert: patch });
  }
  input.value = String(alert.value[key]);
}

const visible = ref<boolean>();
const togglingWidget = ref(false);
let widgetTimer: number;
let visibilityId = 0;
async function syncWidget() {
  if (document.hidden || togglingWidget.value) return;
  const id = ++visibilityId;
  try {
    const value = await invoke<boolean>("is_widget_visible");
    if (id === visibilityId) visible.value = value;
  } catch (e) {
    if (visible.value == null) report(e);
  }
}
async function toggleWidget() {
  const next = !visible.value;
  visibilityId++;
  togglingWidget.value = true;
  try {
    await invoke("set_widget_visible", { visible: next });
    visible.value = next;
  } catch (e) {
    report(e);
  } finally {
    togglingWidget.value = false;
  }
}
const autostart = ref<boolean>();
const starting = ref(false);
async function toggleAutostart() {
  const enabled = !autostart.value;
  starting.value = true;
  try {
    await invoke("set_autostart", { enabled });
    autostart.value = enabled;
  } catch (e) {
    report(e);
  } finally {
    starting.value = false;
  }
}
const dir = ref<DataDirInfo>();
const migrating = ref(false);
async function migrate() {
  migrating.value = true;
  try {
    const path = await open({ directory: true, multiple: false, title: t("set.changeDir") });
    if (!path || path === dir.value?.current) return;
    await enqueue(async () => {
      const current = await invoke<string>("set_data_dir", { path });
      dir.value = { current, default: dir.value?.default ?? "" };
      pushToast(zh.value ? "数据目录已迁移" : "Data directory moved", { kind: "success", detail: current });
    });
  } catch (e) {
    report(e);
  } finally {
    migrating.value = false;
  }
}

const exporting = ref(false);
async function exportReport() {
  if (exporting.value) return;
  exporting.value = true;
  try {
    const path = await saveDialog({
      title: t("cmd.exportHtml"),
      defaultPath: `pulse-report-${new Date().toLocaleDateString("sv-SE")}.html`,
      filters: [{ name: "HTML", extensions: ["html"] }],
    });
    if (!path) return;
    await writes;
    await invoke("export_diagnostic_report", { path, format: "html" });
    pushToast(t("hist.reportSaved"), { kind: "success", detail: path });
  } catch (e) {
    pushToast(String(e), { kind: "error" });
  } finally {
    exporting.value = false;
  }
}

const endpoint = ref(cfg.value.updateEndpoint);
const update = ref<UpdateMeta | null>(null);
const checking = ref(false);
const current = ref(false);
const installing = ref(false);
const downloaded = ref(0);
const total = ref(0);
const progress = computed(() => total.value ? Math.min(100, Math.floor(downloaded.value / total.value * 100)) : 0);
watch(() => cfg.value.updateEndpoint, value => { endpoint.value = value; });
watch(endpoint, () => {
  update.value = null;
  current.value = false;
});
function saveEndpoint() {
  endpoint.value = endpoint.value.trim();
  if (endpoint.value === cfg.value.updateEndpoint) return;
  return save({ updateEndpoint: endpoint.value });
}
async function checkUpdates() {
  if (!endpoint.value.trim() || installing.value || checking.value) return;
  checking.value = true;
  current.value = false;
  update.value = null;
  try {
    await writes;
    const url = endpoint.value.trim();
    if (url !== cfg.value.updateEndpoint) await saveEndpoint();
    if (url !== cfg.value.updateEndpoint) return;
    const meta = await invoke<UpdateMeta | null>("check_updates", { endpoint: url });
    if (endpoint.value !== url) return;
    update.value = meta;
    current.value = !meta;
  } catch (e) {
    report(e);
  } finally {
    checking.value = false;
  }
}

let unlisten: UnlistenFn | undefined;
async function install() {
  if (!update.value || installing.value) return;
  installing.value = true;
  downloaded.value = total.value = 0;
  try {
    unlisten = await listen<{ downloaded: number; total: number | null }>("update-progress", ({ payload }) => {
      // updater.rs 的 downloaded 是本次回调的分块字节数。
      downloaded.value += payload.downloaded;
      total.value = payload.total ?? total.value;
    });
    await invoke("install_update");
  } catch (e) {
    report(e);
  } finally {
    unlisten?.();
    unlisten = undefined;
    installing.value = false;
    update.value = null;
  }
}
onMounted(() => {
  void invoke<boolean>("get_autostart").then(v => { autostart.value = v; }).catch(report);
  void invoke<DataDirInfo>("get_data_dir").then(v => { dir.value = v; }).catch(report);
  void syncWidget();
  widgetTimer = window.setInterval(syncWidget, 2000);
  document.addEventListener("visibilitychange", syncWidget);
});
onBeforeUnmount(() => {
  visibilityId++;
  window.clearInterval(widgetTimer);
  document.removeEventListener("visibilitychange", syncWidget);
  unlisten?.();
  unlisten = undefined;
});
</script>

<template>
  <div class="page rise">
    <header class="toolbar">
      <h1>{{ t("set.title") }}</h1>
      <nav>
        <button v-for="section in sections" :key="section" class="btn ghost" @click="jump(section)">
          {{ t("set.sec." + section) }}
        </button>
      </nav>
      <div v-if="error" class="err-banner" role="alert">
        {{ error }} <button class="btn" @click="error = ''">{{ t("common.close") }}</button>
      </div>
    </header>
    <div class="page-body rise">
      <section id="settings-profile" class="card">
        <h2>{{ t("set.sec.profile") }}</h2>
        <div class="profiles">
          <button v-for="p in PROFILES" :key="p.id" class="profile" :aria-pressed="cfg.activeProfile === p.id"
            @click="switchProfile(p)">
            <span>
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path :d="profilePaths[p.id]" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
              {{ t(p.labelKey) }}
              <i v-if="cfg.activeProfile === p.id">✓</i>
            </span>
            <small class="mono">{{ t(p.descKey) }}</small>
          </button>
        </div>
        <div class="row">
          <div>{{ t("set.interval") }}<small>{{ t("set.intervalHint") }}</small></div>
          <Seg class="mono" :model-value="cfg.sampleIntervalMs" :options="intervals"
            @update:model-value="save({ sampleIntervalMs: $event })" />
        </div>
        <label v-if="gpus.length > 1" class="row">
          {{ t("set.selectedGpu") }}
          <select class="search gpu" :value="gpuIndex" @change="selectGpu">
            <option v-for="(gpu, index) in gpus" :key="index" :value="index">GPU {{ index }} · {{ gpu.name }}</option>
          </select>
        </label>
        <div class="auto-panel">
          <div class="row">
            <div>{{ t("set.autoProfile") }}<small>{{ t("set.autoProfileHint") }}</small></div>
            <button class="switch" :class="{ on: autoProfile.enabled }" role="switch"
              :aria-label="t('set.autoProfile')" :aria-checked="autoProfile.enabled"
              @click="save({ autoProfile: { enabled: !autoProfile.enabled } })">
              <span class="knob"></span>
            </button>
          </div>
          <fieldset :disabled="!autoProfile.enabled" :aria-label="t('set.autoProfile')">
            <div class="split">
              <div v-for="[key, label] in autoSwitches" :key="key" class="row">
                {{ t(label) }}
                <button class="switch" :class="{ on: autoProfile[key] }" role="switch" :aria-label="t(label)"
                  :aria-checked="autoProfile[key]" @click="save({ autoProfile: { [key]: !autoProfile[key] } })">
                  <span class="knob"></span>
                </button>
              </div>
            </div>
            <div class="row">
              {{ t("set.autoRestore") }}
              <Seg :model-value="autoProfile.restoreProfile" :options="restoreProfiles"
                @update:model-value="save({ autoProfile: { restoreProfile: $event } })" />
            </div>
          </fieldset>
        </div>
      </section>

      <section id="settings-appearance" class="card">
        <h2>{{ t("set.sec.appearance") }}</h2>
        <div class="split">
          <div class="row">
            {{ t("set.theme") }}
            <Seg :model-value="cfg.themeMode" :options="themes" @update:model-value="save({ themeMode: $event })" />
          </div>
          <div class="row">
            {{ t("set.lang") }}
            <Seg :model-value="cfg.locale" :options="locales" @update:model-value="save({ locale: $event })" />
          </div>
        </div>
      </section>

      <section id="settings-widget" class="card">
        <h2>{{ t("set.sec.widget") }}</h2>
        <div class="row">
          {{ t("set.widgetShow") }}
          <button class="switch" :class="{ on: visible }" role="switch" :aria-label="t('set.widgetShow')"
            :aria-checked="!!visible" :disabled="togglingWidget || visible == null" @click="toggleWidget">
            <span class="knob"></span>
          </button>
        </div>
        <div class="row">
          {{ t("set.widgetMode") }}
          <Seg :model-value="widget.mode" :options="modes" @update:model-value="save({ widget: { mode: $event } })" />
        </div>
        <div class="switches">
          <div v-for="[key, label] in widgetSwitches" :key="key" class="row">
            {{ t(label) }}
            <button class="switch" :class="{ on: widget[key] }" role="switch" :aria-checked="widget[key]" :aria-label="t(label)"
              @click="save({ widget: { [key]: !widget[key] } })"><span class="knob"></span></button>
          </div>
        </div>
        <small v-if="widget.clickThrough">{{ t("set.widgetClickThroughHint") }}</small>
        <div class="split">
          <label v-for="s in sliders" :key="s.key" class="row">
            {{ t(s.label) }}
            <input type="range" :min="s.min" :max="s.max" step="0.01" :value="preview[s.key] ?? widget[s.key]"
              @input="slide(s.key, $event)" />
            <output class="mono">{{ Math.round((preview[s.key] ?? widget[s.key]) * 100) }}%</output>
          </label>
        </div>
        <small class="wheel-hint">
          <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
            <rect x="3.5" y="1" width="9" height="14" rx="4.5" /><path d="M8 4v3" />
          </svg>
          {{ t("set.widgetWheelHint") }}
        </small>
        <label class="row">
          {{ t("set.widgetPingHost") }}
          <input class="search mono" :value="widget.pingHost" @change="saveHost" @keydown.enter="($event.target as HTMLInputElement).blur()" />
        </label>
        <div v-for="group in itemGroups" :key="group.key" class="item-group" role="group" :aria-label="t(group.label)">
          {{ t(group.label) }}
          <span v-if="group.key === 'barItems'" class="badge mono" :class="{ accent: widget.mode === 'bar' }" aria-live="polite">
            {{ widget.barItems.length }} / {{ group.max }}
          </span>
          <div class="chips">
            <button v-for="item in group.options" :key="item.key" class="btn"
              :aria-pressed="widget[group.key].includes(item.key)"
              :disabled="itemDisabled(group, item.key)"
              :title="itemDisabled(group, item.key) && group.key === 'barItems' ? t(group.label) : undefined"
              @click="toggleItem(group, item.key)">
              <span v-if="group.key === 'barItems' && widget.barItems.includes(item.key)" aria-hidden="true" class="mono">
                {{ widget.barItems.indexOf(item.key) + 1 }}
              </span>
              <span v-else aria-hidden="true">{{ widget[group.key].includes(item.key) ? "✓" : "+" }}</span>
              {{ t(item.labelKey) }}
            </button>
          </div>
        </div>
      </section>

      <section id="settings-alerts" class="card">
        <h2>{{ t("set.sec.alerts") }}</h2>
        <div class="row">
          {{ t("set.alertMaster") }}
          <button class="switch" :class="{ on: alert.enabled }" role="switch" :aria-checked="alert.enabled"
            :aria-label="t('set.alertMaster')" @click="save({ alert: { enabled: !alert.enabled } })">
            <span class="knob"></span>
          </button>
        </div>
        <div class="rules">
          <div v-for="r in rules" :key="r.key" class="rule">
            <div class="row">
              {{ t(r.label) }}
              <button class="switch" :class="{ on: alert[r.enabled] }" role="switch" :aria-checked="alert[r.enabled]"
                :aria-label="t(r.label)" @click="save({ alert: { [r.enabled]: !alert[r.enabled] } })">
                <span class="knob"></span>
              </button>
            </div>
            <div class="thresholds mono">
              <label>
                {{ r.key === "diskFreeGb" ? "≤" : "≥" }}
                <input class="search mono" type="number" required :aria-label="t(r.label)" :value="alert[r.key]"
                  :step="r.key === 'gpuTemp' ? 1 : 'any'" :max="r.max" :min="r.key === 'gpuTemp' ? 1 : 0.01"
                  @change="changeThreshold(r.key, $event)" />
                {{ r.unit }}
              </label>
              <label v-if="r.key === 'cpuPct'">
                {{ zh ? "持续" : "for" }}
                <input type="number" class="search mono" required min="1" step="1" :value="alert.cpuSecs"
                  @change="changeThreshold('cpuSecs', $event)" />s
              </label>
            </div>
          </div>
        </div>
      </section>

      <section id="settings-storage" class="card">
        <h2>{{ t("set.sec.storage") }}</h2>
        <div class="row">
          <div>{{ t("set.trayDynamic") }}<small>{{ t("set.trayDynamicHint") }}</small></div>
          <button class="switch" :class="{ on: cfg.trayDynamicIcon }" role="switch" :aria-label="t('set.trayDynamic')"
            :aria-checked="cfg.trayDynamicIcon" @click="save({ trayDynamicIcon: !cfg.trayDynamicIcon })">
            <span class="knob"></span>
          </button>
        </div>
        <div class="row">
          <div>{{ t("set.idleDestroy") }}<small>{{ t("set.idleDestroyHint") }}</small></div>
          <Seg :model-value="cfg.idleDestroyMainSecs" :options="idleOptions"
            @update:model-value="save({ idleDestroyMainSecs: $event })" />
        </div>
        <div class="row">
          <div>{{ t("set.autostart") }}<small>{{ t("set.autostartHint") }}</small></div>
          <button class="switch" :class="{ on: autostart }" role="switch" :aria-label="t('set.autostart')"
            :aria-checked="!!autostart" :disabled="starting || autostart == null" @click="toggleAutostart">
            <span class="knob"></span>
          </button>
        </div>
        <div class="row">
          <div class="path">{{ t("set.dataDir") }}
            <small class="mono selectable">{{ dir?.current || "—" }}</small>
          </div>
          <button class="btn" :disabled="exporting || migrating || !dir" @click="migrate">{{ migrating ? "…" : t("set.changeDir") }}</button>
          <button class="btn report" :disabled="exporting || migrating" :aria-busy="exporting" @click="exportReport">
            <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
              <path v-if="exporting" class="spin-fan" d="M8 2a6 6 0 1 1-6 6" />
              <path v-else d="M8 1v9m-4-4 4 4 4-4M2 10v4h12v-4" />
            </svg>
            {{ t("cmd.exportHtml") }}
          </button>
        </div>
      </section>

      <section id="settings-shortcuts" class="card">
        <h2>
          {{ t("set.sec.shortcuts") }}
          <span v-if="staticInfo" class="badge mono">Pulse v{{ staticInfo.appVersion }}</span>
          <span v-if="staticInfo" class="badge" :class="{ green: staticInfo.isAdmin }">
            {{ t(staticInfo.isAdmin ? "common.admin" : "common.standard") }}
          </span>
        </h2>
        <div v-for="[key, label] in shortcuts" :key="key" class="row">
          {{ t(label) }} <kbd class="kbd mono">{{ key }}</kbd>
        </div>
        <form class="row" @submit.prevent="checkUpdates">
          <label for="endpoint">{{ t("set.updateEndpoint") }}</label>
          <input id="endpoint" v-model="endpoint" class="search mono" type="url" placeholder="https://…/latest.json"
            :disabled="checking || installing" @change="saveEndpoint" />
          <button class="btn" :disabled="!endpoint.trim() || checking || installing">{{ checking ? "…" : t("set.checkUpdate") }}</button>
        </form>
        <div v-if="current" class="badge green" role="status">{{ t("set.upToDate") }}</div>
        <div v-if="update" class="update">
          <div class="row">
            <strong class="mono">v{{ update.currentVersion }} → v{{ update.version }}</strong>
            <span v-if="installing" class="mono">{{ total ? progress + "%" : fmtBytes(downloaded) }}</span>
            <button class="btn primary" :disabled="installing" @click="install">{{ t("set.installUpdate") }}</button>
          </div>
          <div v-if="installing" class="bar-track" role="progressbar" :aria-valuenow="total ? progress : undefined">
            <div class="bar-fill" :class="{ unknown: !total }" :style="{ width: (total ? progress : 30) + '%' }"></div>
          </div>
          <p v-if="update.notes" class="selectable">{{ update.notes }}</p>
          <small>{{ zh ? "安装完成后 Pulse 将自动重启。" : "Pulse restarts after installation." }}</small>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.toolbar { flex-wrap: wrap; gap: 6px 12px; }
nav { display: flex; flex-wrap: wrap; margin-left: auto; gap: 2px; }
nav .btn { font-size: 11px; padding: 4px 7px; }
.err-banner { margin: 0; width: 100%; overflow-wrap: anywhere; }
.page-body { display: grid; gap: 12px; max-width: 1250px; margin: auto; }
section { scroll-margin-top: 86px; font-size: 12.5px; }
h2 { margin: 0 0 6px; display: flex; gap: 9px; align-items: center; font-weight: 600; font-size: 14px; }
small { display: block; font-size: 11px; color: var(--text-2); margin-top: 5px; line-height: 1.45; }
.profiles, .split, .switches, .rules { display: grid; gap: 10px; }
.profiles { grid-template-columns: repeat(4, minmax(0, 1fr)); margin: 12px 0; }
.profile { background: var(--bg-inset); border: 1px solid var(--line); border-radius: 7px; color: var(--text-1); font: inherit; text-align: left; padding: 12px; transition: background var(--t-fast), border-color var(--t-fast), transform var(--t-fast) var(--ease); }
.profile:hover { border-color: var(--line-strong); }
.profile:active { transform: scale(0.97); }
.profile span { display: flex; align-items: center; gap: 7px; font-weight: 600; }
.profile svg { width: 18px; height: 18px; }
.profile i { font-style: normal; margin-left: auto; }
.profile small { min-height: 2.9em; margin-top: 8px; }
.profile[aria-pressed="true"], .chips .btn[aria-pressed="true"] { color: var(--accent); border-color: var(--accent); background: var(--accent-soft); }
.auto-panel { padding: 0 12px 9px; border: 1px solid var(--line); border-radius: 7px; background: var(--bg-inset); }
.auto-panel fieldset { border: 0; margin: 0; padding: 0; min-width: 0; transition: opacity var(--t-med) var(--ease); }
.auto-panel fieldset:disabled { opacity: 0.55; }
.auto-panel .switch:disabled { opacity: 1; }
.gpu { max-width: 65%; text-overflow: ellipsis; }
.split, .rules { grid-template-columns: repeat(2, minmax(0, 1fr)); }
.switches { grid-template-columns: repeat(3, minmax(0, 1fr)); }
.split, .switches { gap: 30px; }
.row { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 11px 0; }
.row:last-child { padding-bottom: 3px; }
.row + .row, .switches, .split, .item-group, .split + .row { border-top: 1px solid var(--line); }
.split .row, .switches .row { border: none; padding: 11px 0; }
.row > div:first-child { margin-right: auto; }
.search.mono { font-family: var(--font-mono); }
input[type="range"] { accent-color: var(--accent); min-width: 60px; flex: 1; max-width: 220px; margin-left: auto; }
output { width: 4ch; text-align: right; }
.wheel-hint { display: flex; align-items: center; gap: 6px; margin: 0 0 4px; }
.wheel-hint svg, .report { color: var(--accent); }
.item-group { padding-top: 12px; }
.item-group + .item-group { margin-top: 14px; }
.item-group .badge { margin-left: 6px; }
.chips { display: flex; flex-wrap: wrap; gap: 7px; margin-top: 10px; }
.chips .btn:disabled[aria-pressed="true"] { opacity: 1; }
.chips .btn:disabled[aria-pressed="false"] { color: var(--text-2); cursor: not-allowed; }
.chips span { display: inline-block; width: 10px; }
@media (prefers-reduced-motion: no-preference) {
  .profile i, .chips [aria-pressed="true"] span { animation: picked var(--t-med) var(--ease); }
  @keyframes picked { from { opacity: 0; transform: scale(0.6); } }
}
.rule, .update { background: var(--bg-inset); border: 1px solid var(--line); border-radius: 7px; padding: 10px 12px; }
.rule .row, .update .row { padding: 0 0 10px; }
.thresholds, .thresholds label { display: flex; align-items: center; color: var(--text-2); gap: 7px; }
.thresholds { gap: 18px; }
.thresholds input { width: 84px; padding: 4px 5px; background: var(--bg-panel); }
.path { overflow-wrap: anywhere; min-width: 0; }
.kbd { font-size: 11.5px; padding: 3px 8px; color: var(--text-2); }
#endpoint { min-width: 0; flex: 1; max-width: 500px; margin-left: auto; }
.update p { white-space: pre-wrap; overflow-wrap: anywhere; }
.bar-fill { background: var(--accent); }
.unknown { animation: loading calc(var(--t-slow) * 3) var(--ease) infinite alternate; }
@keyframes loading { to { transform: translateX(233%); } }
@media (max-width: 1100px) {
  .profile { padding: 10px; }
  .split, .switches { gap: 14px; }
  .row { gap: 8px; }
  nav .btn { padding-inline: 4px; }
}
</style>
