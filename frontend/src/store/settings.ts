import { reactive } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AlertConfig,
  AppSettings,
  AutoProfileConfig,
  ProfileId,
  WidgetConfig,
} from "../types";
import { applyThemeMode } from "../theme";
import { applyLocale } from "../i18n";

export const WIDGET_ITEMS: { key: string; labelKey: string }[] = [
  { key: "cpu", labelKey: "w.item.cpu" },
  { key: "mem", labelKey: "w.item.mem" },
  { key: "gpu", labelKey: "w.item.gpu" },
  { key: "net", labelKey: "w.item.net" },
  { key: "temp", labelKey: "w.item.temp" },
  { key: "disk", labelKey: "w.item.disk" },
  { key: "ping", labelKey: "w.item.ping" },
  { key: "hz", labelKey: "w.item.hz" },
  { key: "uptime", labelKey: "w.item.uptime" },
  { key: "procs", labelKey: "w.item.procs" },
  { key: "battery", labelKey: "w.item.battery" },
];

export const BAR_ITEM_CANDIDATES: { key: string; labelKey: string }[] = [
  { key: "cpu", labelKey: "w.item.cpu" },
  { key: "mem", labelKey: "w.item.mem" },
  { key: "gpu", labelKey: "w.item.gpu" },
  { key: "temp", labelKey: "w.item.temp" },
  { key: "disk", labelKey: "w.item.disk" },
  { key: "ping", labelKey: "w.item.ping" },
  { key: "net", labelKey: "w.item.net" },
  { key: "battery", labelKey: "w.item.battery" },
];

export const PROFILES: { id: ProfileId; labelKey: string; descKey: string }[] = [
  { id: "default", labelKey: "profile.default", descKey: "profile.default.desc" },
  { id: "gaming", labelKey: "profile.gaming", descKey: "profile.gaming.desc" },
  { id: "battery", labelKey: "profile.battery", descKey: "profile.battery.desc" },
  { id: "debug", labelKey: "profile.debug", descKey: "profile.debug.desc" },
];

export const DEFAULT_AUTO_PROFILE: AutoProfileConfig = {
  enabled: true,
  fullscreenToGaming: true,
  batteryToSaver: true,
  restoreProfile: "default",
};

export const DEFAULT_WIDGET_CONFIG: WidgetConfig = {
  mode: "card",
  surface: "glass",
  themeStyle: "auto",
  accentColor: "",
  radius: "normal",
  items: ["cpu", "mem", "gpu", "net"],
  barItems: ["cpu", "mem", "gpu", "net"],
  pingHost: "223.5.5.5",
  showSpark: true,
  opacity: 0.88,
  fontScale: 1.0,
  clickThrough: false,
  locked: false,
  dock: "none",
  posX: null,
  posY: null,
};

export const DEFAULT_ALERT_CONFIG: AlertConfig = {
  enabled: true,
  cpuEnabled: true,
  cpuPct: 90,
  cpuSecs: 10,
  memEnabled: true,
  memPct: 90,
  diskEnabled: true,
  diskFreeGb: 10,
  gpuTempEnabled: true,
  gpuTemp: 85,
  netDailyEnabled: false,
  netDailyGb: 10,
  procCpuEnabled: false,
  procCpuPct: 80,
};

export const DEFAULT_SETTINGS: AppSettings = {
  version: 3,
  themeMode: "auto",
  locale: "zh",
  sampleIntervalMs: 1000,
  activeProfile: "default",
  selectedGpuIndex: 0,
  trayDynamicIcon: false,
  idleDestroyMainSecs: 30,
  autoProfile: { ...DEFAULT_AUTO_PROFILE },
  updateEndpoint: "https://gitee.com/duan_kangjia/pulse/raw/master/deploy/latest.json",
  overview: {
    hiddenCards: [],
    compactCores: false,
  },
  widget: { ...DEFAULT_WIDGET_CONFIG },
  alert: { ...DEFAULT_ALERT_CONFIG },
};

export const settingsState = reactive<{
  data: AppSettings;
  loaded: boolean;
}>({
  data: structuredClone(DEFAULT_SETTINGS),
  loaded: false,
});

function syncSideEffects(s: AppSettings): void {
  applyThemeMode(s.themeMode);
  applyLocale(s.locale);
}

function applyIncoming(s: AppSettings): void {
  settingsState.data = {
    ...DEFAULT_SETTINGS,
    ...s,
    autoProfile: { ...DEFAULT_AUTO_PROFILE, ...(s.autoProfile ?? {}) },
    overview: { ...DEFAULT_SETTINGS.overview, ...(s.overview ?? {}) },
    widget: {
      ...DEFAULT_WIDGET_CONFIG,
      ...(s.widget ?? {}),
      barItems:
        Array.isArray(s.widget?.barItems) && s.widget.barItems.length > 0
          ? s.widget.barItems
          : [...DEFAULT_WIDGET_CONFIG.barItems],
    },
    alert: { ...DEFAULT_ALERT_CONFIG, ...(s.alert ?? {}) },
  };
  settingsState.loaded = true;
  syncSideEffects(settingsState.data);
}

let unlistenSettings: UnlistenFn | null = null;
let initPromise: Promise<void> | null = null;

export function initSettings(): Promise<void> {
  if (initPromise) return initPromise;
  initPromise = (async () => {
    unlistenSettings = await listen<AppSettings>("settings-changed", (ev) => {
      applyIncoming(ev.payload);
    });
    try {
      const remote = await invoke<AppSettings>("get_settings");
      applyIncoming(remote);
    } catch {
      settingsState.loaded = true;
      syncSideEffects(settingsState.data);
    }
  })();
  return initPromise;
}

export function disposeSettings(): void {
  if (unlistenSettings) {
    unlistenSettings();
    unlistenSettings = null;
  }
  initPromise = null;
}

type DeepPartial<T> = {
  [K in keyof T]?: T[K] extends object
    ? T[K] extends unknown[]
      ? T[K]
      : DeepPartial<T[K]>
    : T[K];
};

export async function updateSettings(patch: DeepPartial<AppSettings>): Promise<AppSettings> {
  const next = await invoke<AppSettings>("update_settings", { patch });
  applyIncoming(next);
  return next;
}

export async function applyProfile(profile: ProfileId): Promise<AppSettings> {
  const next = await invoke<AppSettings>("apply_profile", { profile });
  applyIncoming(next);
  return next;
}
