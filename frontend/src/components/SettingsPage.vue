<script setup lang="ts">
import { computed, onMounted, reactive, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type { AlertEntry, StaticInfo } from "../types";
import { DEFAULT_ALERT_CONFIG, loadAlertConfig, loadWidgetCfg, saveAlertConfig, saveWidgetCfg, WIDGET_ITEMS } from "../store";
import { setMode, theme, type ThemeMode } from "../theme";
import Seg from "./Seg.vue";
import { i18n, setLocale as setUiLocale, t } from "../i18n";

/* 采样频率（低功耗模式） */
const SAMPLE_OPTIONS = computed(() => [
  { value: 1000, label: t("set.sample.1s") },
  { value: 2000, label: t("set.sample.2s") },
  { value: 5000, label: t("set.sample.5s") },
]);

const LOCALE_OPTIONS = [
  { value: "zh", label: "中文" },
  { value: "en", label: "English" },
];
const sampleMs = ref(1000);

async function loadSampleConfig(): Promise<void> {
  try {
    const cfg = await invoke<{ intervalMs: number }>("get_sample_config");
    sampleMs.value = cfg.intervalMs;
  } catch {
    sampleMs.value = 1000;
  }
}

async function onSampleChange(v: number | string | boolean): Promise<void> {
  const ms = typeof v === "number" ? v : 1000;
  try {
    sampleMs.value = await invoke<number>("set_sample_interval", { intervalMs: ms });
  } catch {
    /* 设置失败保持原值 */
  }
}

const autostart = ref(false);
const dataDir = ref({ current: "", default: "" });
const dataMessage = ref("");

const widgetVisible = ref(false);
const widgetCfg = reactive(loadWidgetCfg());
const clickThrough = ref(false);

async function toggleClickThrough(): Promise<void> {
  const next = !clickThrough.value;
  try {
    await invoke("set_widget_click_through", { enabled: next });
    clickThrough.value = next;
  } catch (e) {
    message.value = `${t("set.autostartFail")}${String(e)}`;
    setTimeout(() => (message.value = ""), 3000);
  }
}

function saveWidgetDisplay(): void {
  saveWidgetCfg({
    items: [...widgetCfg.items],
    showSpark: widgetCfg.showSpark,
    opacity: widgetCfg.opacity,
    fontScale: widgetCfg.fontScale,
  });
}

function toggleWidgetItem(key: string): void {
  const i = widgetCfg.items.indexOf(key);
  if (i >= 0) widgetCfg.items.splice(i, 1);
  else widgetCfg.items.push(key);
  if (widgetCfg.items.length === 0) widgetCfg.items.push("cpu");
  saveWidgetCfg({ items: [...widgetCfg.items] });
}
const staticInfo = ref<StaticInfo | null>(null);
const message = ref("");

const alertCfg = reactive({ ...DEFAULT_ALERT_CONFIG });

/* 应用内更新 */
const UPDATE_ENDPOINT_KEY = "pulse-update-endpoint";
const updateUrl = ref(localStorage.getItem(UPDATE_ENDPOINT_KEY) ?? "");
const updateState = ref<"idle" | "checking" | "available" | "uptodate" | "downloading" | "error">("idle");
const updateInfo = ref<{ version: string; notes: string } | null>(null);
const updateProgress = ref(0);
const updateError = ref("");

async function checkUpdates(): Promise<void> {
  if (updateState.value === "checking" || updateState.value === "downloading") return;
  const endpoint = updateUrl.value.trim();
  if (!endpoint) {
    updateState.value = "error";
    updateError.value = "请先填写更新源地址(latest.json 的完整 URL)";
    return;
  }
  localStorage.setItem(UPDATE_ENDPOINT_KEY, endpoint);
  updateState.value = "checking";
  updateError.value = "";
  try {
    const meta = await invoke<{ version: string; notes: string; currentVersion: string } | null>(
      "check_updates",
      { endpoint }
    );
    if (meta) {
      updateInfo.value = { version: meta.version, notes: meta.notes };
      updateState.value = "available";
    } else {
      updateInfo.value = null;
      updateState.value = "uptodate";
    }
  } catch (e) {
    updateState.value = "error";
    updateError.value = String(e);
  }
}

const updateBtnLabel = computed(() =>
  updateState.value === "downloading" ? `下载中 ${updateProgress.value}%` : "下载并安装"
);

async function installUpdate(): Promise<void> {
  if (updateState.value !== "available") return;
  updateState.value = "downloading";
  updateProgress.value = 0;
  try {
    await invoke("install_update");
    // 安装成功即重启,不会走到这里
  } catch (e) {
    updateState.value = "error";
    updateError.value = String(e);
  }
}

onMounted(() => {
  void listen<{ downloaded: number; total: number | null }>("update-progress", (e) => {
    const total = e.payload.total ?? 0;
    updateProgress.value = total > 0 ? Math.min(100, Math.round((e.payload.downloaded / total) * 100)) : 0;
  });
});

/* 告警记录 */
const alertLog = ref<AlertEntry[]>([]);

async function loadAlertLog(): Promise<void> {
  try {
    alertLog.value = await invoke<AlertEntry[]>("get_alert_log", { limit: 50 });
  } catch {
    alertLog.value = [];
  }
}

async function clearAlertLog(): Promise<void> {
  try {
    await invoke("clear_alert_log");
    alertLog.value = [];
  } catch {
    /* 忽略 */
  }
}

function fmtLogTime(ts: number): string {
  const d = new Date(ts);
  const p = (n: number): string => String(n).padStart(2, "0");
  return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

const THEME_OPTIONS = computed(() => [
  { value: "auto" as ThemeMode, label: t("set.theme.auto") },
  { value: "light" as ThemeMode, label: t("set.theme.light") },
  { value: "dark" as ThemeMode, label: t("set.theme.dark") },
]);

onMounted(async () => {
  void loadSampleConfig();
  void loadAlertLog();
  try {
    autostart.value = await invoke<boolean>("get_autostart");
  } catch {
    autostart.value = false;
  }
  try {
    widgetVisible.value = await invoke<boolean>("is_widget_visible");
  } catch {
    widgetVisible.value = false;
  }
  try {
    clickThrough.value = await invoke<boolean>("is_widget_click_through");
  } catch {
    clickThrough.value = false;
  }
  try {
    staticInfo.value = await invoke<StaticInfo>("get_system_static");
  } catch {
    staticInfo.value = null;
  }
  try {
    dataDir.value = await invoke("get_data_dir");
  } catch {
    dataDir.value = { current: "", default: "" };
  }
  Object.assign(alertCfg, loadAlertConfig());
});

async function chooseDataDir(): Promise<void> {
  try {
    const sel = await open({
      directory: true,
      multiple: false,
      title: "选择数据存储位置",
    });
    if (typeof sel !== "string" || !sel) return;
    const p = await invoke<string>("set_data_dir", { path: sel });
    dataDir.value = { ...dataDir.value, current: p };
    dataMessage.value = "✓ 已迁移历史数据并启用新位置";
  } catch (e) {
    dataMessage.value = `✗ ${String(e)}`;
  }
  setTimeout(() => (dataMessage.value = ""), 5000);
}

async function toggleAutostart(): Promise<void> {
  const next = !autostart.value;
  try {
    await invoke("set_autostart", { enabled: next });
    autostart.value = next;
    message.value = next ? t("set.autostartOn") : t("set.autostartOff");
  } catch (e) {
    message.value = `${t("set.autostartFail")}${String(e)}`;
  }
  setTimeout(() => (message.value = ""), 3000);
}

async function toggleWidget(): Promise<void> {
  const next = !widgetVisible.value;
  try {
    await invoke("set_widget_visible", { visible: next });
    widgetVisible.value = next;
  } catch (e) {
    message.value = `${t("set.autostartFail")}${String(e)}`;
    setTimeout(() => (message.value = ""), 3000);
  }
}

function updateAlert(): void {
  saveAlertConfig({ ...alertCfg });
}
</script>

<template>
  <div class="page rise">
    <header class="toolbar">
      <h1>{{ t("set.title") }}</h1>
      <span class="t-sub">{{ t("set.sub") }}</span>
    </header>

    <section class="group">
      <h3 class="group-title">{{ t("set.group.appearance") }}</h3>
      <div class="panel">
        <div class="row">
          <div class="row-text">
            <div class="row-title">{{ t("set.theme") }}</div>
            <div class="row-desc">{{ t("set.themeDesc") }}</div>
          </div>
          <Seg
            :model-value="theme.mode"
            :options="THEME_OPTIONS"
            @update:model-value="setMode"
          />
        </div>
        <div class="row row-sep">
          <div class="row-text">
            <div class="row-title">{{ t("set.lang") }}</div>
            <div class="row-desc">{{ t("set.langDesc") }}</div>
          </div>
          <Seg :model-value="i18n.locale" :options="LOCALE_OPTIONS" @update:model-value="(v) => setUiLocale(v === 'en' ? 'en' : 'zh')" />
        </div>
        <div class="row row-sep">
          <div class="row-text">
            <div class="row-title">{{ t("set.widget") }}</div>
            <div class="row-desc">{{ t("set.widgetDesc") }}</div>
            <div v-if="widgetVisible" class="widget-items">
              <button
                v-for="it in WIDGET_ITEMS"
                :key="it.key"
                class="chip"
                :class="{ on: widgetCfg.items.includes(it.key) }"
                @click="toggleWidgetItem(it.key)"
              >
                {{ t(`w.item.${it.key}`) }}
              </button>
            </div>
            <div v-if="widgetVisible && widgetCfg.items.includes('ping')" class="ping-target">
              延迟测试目标
              <input
                v-model.trim="widgetCfg.pingHost"
                type="text"
                placeholder="223.5.5.5"
                @change="saveWidgetCfg({ items: [...widgetCfg.items], pingHost: widgetCfg.pingHost })"
              />
            </div>
            <div v-if="widgetVisible" class="widget-display">
              <div class="wd-row">
                <span class="wd-label">{{ t("set.spark") }}</span>
                <button class="switch" :class="{ on: widgetCfg.showSpark }" @click="widgetCfg.showSpark = !widgetCfg.showSpark; saveWidgetDisplay()">
                  <span class="knob"></span>
                </button>
              </div>
              <div class="wd-row">
                <span class="wd-label">{{ t("set.opacity") }}</span>
                <input
                  type="range"
                  min="30"
                  max="100"
                  :value="Math.round((widgetCfg.opacity ?? 0.82) * 100)"
                  @change="widgetCfg.opacity = Number(($event.target as HTMLInputElement).value) / 100; saveWidgetDisplay()"
                />
                <span class="wd-val mono">{{ Math.round((widgetCfg.opacity ?? 0.82) * 100) }}%</span>
              </div>
              <div class="wd-row">
                <span class="wd-label">{{ t("set.fontScale") }}</span>
                <Seg
                  :model-value="widgetCfg.fontScale ?? 1"
                  :options="[
                    { value: 0.9, label: t('set.fontSmall') },
                    { value: 1, label: t('set.fontStd') },
                    { value: 1.15, label: t('set.fontBig') },
                  ]"
                  @update:model-value="widgetCfg.fontScale = Number($event); saveWidgetDisplay()"
                />
              </div>
              <div class="wd-row">
                <span class="wd-label">{{ t("set.clickThrough") }}</span>
                <button class="switch" :class="{ on: clickThrough }" @click="toggleClickThrough">
                  <span class="knob"></span>
                </button>
              </div>
            </div>
          </div>
          <button class="switch" :class="{ on: widgetVisible }" @click="toggleWidget">
            <span class="knob"></span>
          </button>
        </div>
      </div>
    </section>

    <section class="group">
      <h3 class="group-title">{{ t("set.group.alerts") }}</h3>
      <div class="panel">
        <div class="row">
          <div class="row-text">
            <div class="row-title">{{ t("set.alertEnabled") }}</div>
            <div class="row-desc">{{ t("set.alertEnabledDesc") }}</div>
          </div>
          <button class="switch" :class="{ on: alertCfg.enabled }" @click="alertCfg.enabled = !alertCfg.enabled; updateAlert()">
            <span class="knob"></span>
          </button>
        </div>
        <template v-if="alertCfg.enabled">
          <div class="row row-sep">
            <div class="row-text">
              <div class="row-title">{{ t("set.rule.cpu") }}</div>
              <div class="rule-inputs">
                <label>超过 <input v-model.number="alertCfg.cpuPct" type="number" min="1" max="100" @change="updateAlert" /> %，持续
                  <input v-model.number="alertCfg.cpuSecs" type="number" min="1" max="600" @change="updateAlert" /> 秒</label>
              </div>
            </div>
            <button class="switch" :class="{ on: alertCfg.cpuEnabled }" @click="alertCfg.cpuEnabled = !alertCfg.cpuEnabled; updateAlert()">
              <span class="knob"></span>
            </button>
          </div>
          <div class="row row-sep">
            <div class="row-text">
              <div class="row-title">{{ t("set.rule.mem") }}</div>
              <div class="rule-inputs">
                <label>超过 <input v-model.number="alertCfg.memPct" type="number" min="1" max="100" @change="updateAlert" /> %</label>
              </div>
            </div>
            <button class="switch" :class="{ on: alertCfg.memEnabled }" @click="alertCfg.memEnabled = !alertCfg.memEnabled; updateAlert()">
              <span class="knob"></span>
            </button>
          </div>
          <div class="row row-sep">
            <div class="row-text">
              <div class="row-title">{{ t("set.rule.disk") }}</div>
              <div class="rule-inputs">
                <label>任一分区剩余少于 <input v-model.number="alertCfg.diskFreeGb" type="number" min="1" max="500" @change="updateAlert" /> GB</label>
              </div>
            </div>
            <button class="switch" :class="{ on: alertCfg.diskEnabled }" @click="alertCfg.diskEnabled = !alertCfg.diskEnabled; updateAlert()">
              <span class="knob"></span>
            </button>
          </div>
          <div class="row row-sep">
            <div class="row-text">
              <div class="row-title">{{ t("set.rule.gpuTemp") }}</div>
              <div class="rule-inputs">
                <label>超过 <input v-model.number="alertCfg.gpuTemp" type="number" min="40" max="120" @change="updateAlert" /> °C</label>
              </div>
            </div>
            <button class="switch" :class="{ on: alertCfg.gpuTempEnabled }" @click="alertCfg.gpuTempEnabled = !alertCfg.gpuTempEnabled; updateAlert()">
              <span class="knob"></span>
            </button>
          </div>
          <div class="row row-sep">
            <div class="row-text">
              <div class="row-title">{{ t("set.rule.netDaily") }}</div>
              <div class="rule-inputs">
                <label>当日累计收发超过 <input v-model.number="alertCfg.netDailyGb" type="number" min="1" max="1000" @change="updateAlert" /> GB</label>
              </div>
            </div>
            <button class="switch" :class="{ on: alertCfg.netDailyEnabled }" @click="alertCfg.netDailyEnabled = !alertCfg.netDailyEnabled; updateAlert()">
              <span class="knob"></span>
            </button>
          </div>
          <div class="row row-sep">
            <div class="row-text">
              <div class="row-title">{{ t("set.rule.procCpu") }}</div>
              <div class="rule-inputs">
                <label>任一进程超过 <input v-model.number="alertCfg.procCpuPct" type="number" min="10" max="100" @change="updateAlert" /> %</label>
              </div>
            </div>
            <button class="switch" :class="{ on: alertCfg.procCpuEnabled }" @click="alertCfg.procCpuEnabled = !alertCfg.procCpuEnabled; updateAlert()">
              <span class="knob"></span>
            </button>
          </div>
        </template>
      </div>
    </section>

    <section class="group">
      <h3 class="group-title">{{ t("set.group.alertLog") }}</h3>
      <div class="panel">
        <div class="log-head">
          <span class="row-desc">{{ t("set.logKeep") }}</span>
          <span class="log-actions">
            <button class="btn" @click="loadAlertLog">{{ t("common.refresh") }}</button>
            <button class="btn" @click="clearAlertLog">{{ t("common.clear") }}</button>
          </span>
        </div>
        <div v-if="alertLog.length" class="alert-list">
          <div v-for="a in alertLog" :key="a.ts" class="alert-item">
            <span class="a-time mono">{{ fmtLogTime(a.ts) }}</span>
            <span class="a-msg" :title="a.message">{{ a.message }}</span>
          </div>
        </div>
        <div v-else class="log-none">{{ t("set.logEmpty") }}</div>
      </div>
    </section>

    <section class="group">
      <h3 class="group-title">{{ t("set.group.general") }}</h3>
      <div class="panel">
        <div class="row">
          <div class="row-text">
            <div class="row-title">{{ t("set.autostart") }}</div>
            <div class="row-desc">{{ t("set.autostartDesc") }}</div>
          </div>
          <button class="switch" :class="{ on: autostart }" @click="toggleAutostart">
            <span class="knob"></span>
          </button>
        </div>
        <div v-if="message" class="message">{{ message }}</div>
      </div>
      <div class="panel">
        <div class="row">
          <div class="row-text">
            <div class="row-title">{{ t("set.sample") }}</div>
            <div class="row-desc">{{ t("set.sampleDesc") }}</div>
          </div>
          <Seg
            :model-value="sampleMs"
            :options="SAMPLE_OPTIONS"
            @update:model-value="onSampleChange"
          />
        </div>
        <div class="row row-sep">
          <div class="row-text">
            <div class="row-title">{{ t("set.hotkeys") }}</div>
            <div class="row-desc">{{ t("set.hotkeysDesc") }}</div>
          </div>
        </div>
      </div>
      <div class="panel">
        <div class="row">
          <div class="row-text">
            <div class="row-title">{{ t("set.dataDir") }}</div>
            <div class="mono-path" :title="dataDir.current">{{ dataDir.current || "—" }}</div>
            <div class="row-desc">{{ t("set.dataDirDesc") }}</div>
            <div v-if="dataMessage" class="message">{{ dataMessage }}</div>
          </div>
          <button class="btn" @click="chooseDataDir">{{ t("set.dataDirPick") }}</button>
        </div>
      </div>
      <div class="panel">
        <div class="row">
          <div class="row-text">
            <div class="row-title">{{ t("set.tray") }}</div>
            <div class="row-desc">
              {{ t("set.trayDesc1") }}<br />
              {{ t("set.trayDesc2") }}
            </div>
          </div>
        </div>
      </div>
    </section>

    <section class="group">
      <h3 class="group-title">{{ t("set.group.about") }}</h3>
      <div class="panel">
        <div class="row">
          <div class="row-text">
            <div class="row-title">检查更新</div>
            <div class="row-desc">{{ t("up.endpointDesc") }}</div>
            <div class="update-row">
              <input
                v-model="updateUrl"
                type="text"
                class="mono"
                :placeholder="t('up.endpointPh')"
              />
              <button class="btn" :disabled="updateState === 'checking' || updateState === 'downloading'" @click="checkUpdates">
                {{ updateState === "checking" ? t("up.checking") : t("up.check") }}
              </button>
            </div>
            <div v-if="updateState === 'uptodate'" class="update-state ok">{{ t("up.uptodate") }}</div>
            <div v-else-if="updateState === 'available'" class="update-state ok">
              {{ t("up.found", { v: updateInfo?.version ?? "" }) }}
              <span v-if="updateInfo?.notes" class="update-notes">{{ updateInfo.notes }}</span>
              <button class="btn" @click="installUpdate">{{ updateBtnLabel }}</button>
            </div>
            <div v-else-if="updateState === 'error'" class="update-state err">{{ updateError }}</div>
          </div>
        </div>
      </div>
      <div class="panel">
        <div class="kv"><span>{{ t("set.about.appName") }}</span><b>Pulse · 系统监控</b></div>
        <div class="kv"><span>{{ t("set.about.version") }}</span><b>{{ staticInfo?.appVersion ?? "0.1.0" }}</b></div>
        <div class="kv"><span>{{ t("set.about.stack") }}</span><b>{{ t("set.about.stackValue") }}</b></div>
        <div class="kv"><span>{{ t("set.about.source") }}</span><b>{{ t("set.about.sourceValue") }}</b></div>
      </div>
      <p class="note">{{ t("set.about.note") }}</p>
    </section>
  </div>
</template>

<style scoped>
.group {
  margin-bottom: 18px;
}
.group-title {
  margin: 0 2px 6px;
  font-size: 10.5px;
  font-weight: 600;
  letter-spacing: 1px;
  color: var(--text-3);
}
.panel {
  background: var(--bg-panel);
  border: 1px solid var(--line);
  border-radius: 8px;
  padding: 2px 14px;
  margin-bottom: 8px;
}
.row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 24px;
  padding: 11px 0;
}
.row-sep {
  border-top: 1px solid var(--line);
}
.rule-inputs {
  margin-top: 4px;
  font-size: 11.5px;
  color: var(--text-2);
}
.rule-inputs input {
  width: 52px;
  background: var(--bg-inset);
  border: 1px solid var(--line);
  border-radius: 4px;
  color: var(--text-1);
  font-size: 11.5px;
  font-family: var(--font-mono);
  padding: 3px 6px;
  text-align: right;
  outline: none;
}
.rule-inputs input:focus {
  border-color: var(--accent);
  background: var(--bg-panel);
}
.widget-items {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 9px;
}
.chip {
  border: 1px solid var(--line);
  background: var(--bg-inset);
  color: var(--text-2);
  font-size: 11px;
  font-family: inherit;
  border-radius: 4px;
  padding: 3px 10px;
  cursor: default;
  transition: color var(--t-fast), border-color var(--t-fast), background var(--t-fast);
}
.chip:hover {
  border-color: var(--line-strong);
  color: var(--text-1);
}
.chip.on {
  background: var(--accent-soft);
  border-color: color-mix(in srgb, var(--accent) 50%, var(--line));
  color: var(--accent);
  font-weight: 600;
}
.ping-target {
  margin-top: 9px;
  font-size: 11.5px;
  color: var(--text-2);
  display: flex;
  align-items: center;
  gap: 8px;
}
.ping-target input {
  width: 130px;
  background: var(--bg-inset);
  border: 1px solid var(--line);
  border-radius: 4px;
  color: var(--text-1);
  font-size: 11.5px;
  font-family: var(--font-mono);
  padding: 3px 8px;
  outline: none;
}
.ping-target input:focus {
  border-color: var(--accent);
  background: var(--bg-panel);
}
.widget-display {
  margin-top: 10px;
  display: flex;
  flex-direction: column;
  gap: 9px;
}
.wd-row {
  display: flex;
  align-items: center;
  gap: 12px;
  font-size: 11.5px;
  color: var(--text-2);
}
.wd-label {
  flex: 0 0 92px;
}
.wd-row input[type="range"] {
  flex: 1;
  accent-color: var(--accent);
}
.wd-val {
  flex: 0 0 42px;
  text-align: right;
  color: var(--text-1);
}
.row-text {
  min-width: 0;
}
.row-title {
  font-size: 12.5px;
  font-weight: 500;
}
.mono-path {
  margin-top: 5px;
  font-size: 11px;
  font-family: var(--font-mono);
  color: var(--text-2);
  background: var(--bg-inset);
  border: 1px solid var(--line);
  border-radius: 4px;
  padding: 4px 8px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.row-desc {
  margin-top: 3px;
  font-size: 11.5px;
  color: var(--text-2);
  line-height: 1.6;
}
.message {
  font-size: 12px;
  color: var(--green);
  padding: 0 0 10px;
}
.log-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 0 6px;
}
.log-actions {
  display: flex;
  gap: 6px;
}
.alert-list {
  max-height: 300px;
  overflow-y: auto;
}
.alert-item {
  display: flex;
  align-items: baseline;
  gap: 12px;
  padding: 5px 0;
  border-bottom: 1px solid var(--line);
  font-size: 12px;
}
.alert-item:last-child {
  border-bottom: none;
}
.a-time {
  flex: 0 0 auto;
  color: var(--text-3);
}
.a-msg {
  color: var(--text-1);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.log-none {
  color: var(--text-3);
  font-size: 12px;
  text-align: center;
  padding: 18px 0;
}
.update-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 8px;
}
.update-row input {
  flex: 1;
  min-width: 0;
  background: var(--bg-inset);
  border: 1px solid var(--line);
  border-radius: 4px;
  color: var(--text-1);
  font-size: 11px;
  font-family: var(--font-mono);
  padding: 4px 8px;
  outline: none;
}
.update-row input:focus {
  border-color: var(--accent);
  background: var(--bg-panel);
}
.update-state {
  margin-top: 8px;
  font-size: 12px;
}
.update-state.ok {
  color: var(--green);
}
.update-state.err {
  color: var(--red);
  overflow-wrap: anywhere;
}
.update-notes {
  display: block;
  margin: 4px 0;
  color: var(--text-2);
  font-size: 11.5px;
}
.update-state .btn {
  margin-left: 8px;
}
.kv {
  display: flex;
  justify-content: space-between;
  gap: 16px;
  padding: 8px 0;
  font-size: 12px;
  color: var(--text-2);
  border-bottom: 1px solid var(--line);
}
.kv:last-child {
  border-bottom: none;
}
.kv b {
  color: var(--text-1);
  font-weight: 500;
  text-align: right;
}
.note {
  margin: 8px 2px 0;
  font-size: 11.5px;
  color: var(--text-3);
  line-height: 1.7;
}
</style>
