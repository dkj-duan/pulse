<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Menu } from "@tauri-apps/api/menu";
import {
  applyProfile, disposeSettings, initSettings,
  PROFILES, settingsState, updateSettings,
} from "../store/settings";
import type { Sample, WidgetConfig, WidgetTick } from "../types";
import { modes, styles, surfaces, toWidgetTick, widgetSize } from "./widget/appearance";
import { useWidgetReadings } from "./widget/useWidgetReadings";
import WidgetFace from "./widget/WidgetFace.vue";
import { t } from "../i18n";
import WidgetFrame from "./widget/WidgetFrame.vue";

const cfg = computed(() => settingsState.data.widget);
const activeProfile = computed(() => settingsState.data.activeProfile);
const tick = shallowRef<WidgetTick | null>(null);
const { ping, hz } = useWidgetReadings(cfg);
let unlisten: UnlistenFn | undefined;
let disposed = false;

const gpuCount = computed(() => tick.value?.gpuCount ?? 0);
const gpuIndex = computed(() => {
  const index = settingsState.data.selectedGpuIndex;
  return index >= 0 && index < gpuCount.value ? index : 0;
});
function selectGpu(index: number) {
  if (index === gpuIndex.value || index >= gpuCount.value) return;
  void updateSettings({ selectedGpuIndex: index }).catch(console.warn);
}

function receive(next: WidgetTick) {
  if (!disposed && tick.value?.ts !== next.ts) tick.value = next;
}

onMounted(async () => {
  // 采样器使用 emit_to("widget", …)，监听目标必须包含窗口标签。
  const [, stop] = await Promise.all([
    initSettings(),
    listen<WidgetTick>("widget-tick", ({ payload }) => receive(payload), { target: "widget" }),
  ]);
  unlisten = stop;
  if (disposed) {
    unlisten();
    disposeSettings();
    return;
  }
  const s = await invoke<Sample | null>("get_latest").catch(() => null);
  if (s && !tick.value) receive(toWidgetTick(s));
});

const size = computed(() => widgetSize(cfg.value));
const preview = ref<number | null>(null);
const opacity = computed(() => preview.value ?? Math.max(0.35, Math.min(1, cfg.value.opacity)));
const showHud = ref(false);
let hudTimer: number | undefined;
let saveTimer: number | undefined;
let revision = 0;
function adjustOpacity(e: WheelEvent) {
  if (!e.ctrlKey) return;
  e.preventDefault();
  if (!e.deltaY || cfg.value.surface === "solid") return;
  const value = Math.max(35, Math.min(100, Math.round(opacity.value * 100) - Math.sign(e.deltaY) * 5)) / 100;
  preview.value = value;
  showHud.value = true;
  window.clearTimeout(hudTimer);
  hudTimer = window.setTimeout(() => { showHud.value = false; }, 1100);
  window.clearTimeout(saveTimer);
  const id = ++revision;
  saveTimer = window.setTimeout(async () => {
    saveTimer = undefined;
    try {
      await updateSettings({ widget: { opacity: value } });
    } catch (error) {
      console.warn(error);
    } finally {
      // 新一轮滚动已开始时，旧的 IPC 回执不能清掉本地预览。
      if (revision === id) preview.value = null;
    }
  }, 260);
}
const appearance = computed(() => ({ ...cfg.value, opacity: opacity.value }));
function change(patch: Partial<WidgetConfig>) {
  void updateSettings({ widget: patch }).catch(console.warn);
}
const openMain = () => void invoke("show_main_window").catch(console.warn);
const hide = () => void invoke("set_widget_visible", { visible: false }).catch(console.warn);

// Windows 原生拖拽可能接管 mouseup。第二次按下时先于拖拽指令处理，
// 浏览器正常派发 dblclick 时也只打开一次。
let handledAt = -Infinity;
function openOnDoubleClick(e: MouseEvent) {
  if (e.button !== 0 || (e.target as Element).closest("button")) return;
  if (e.type === "mousedown") {
    if (e.detail !== 2) return;
    e.stopPropagation();
    handledAt = e.timeStamp;
  } else if (e.timeStamp - handledAt < 500) return;
  openMain();
}

let menu: Menu | undefined;
async function contextMenu() {
  // popup 返回时菜单可能仍在等待选择，保留回调直至下次打开或卸载。
  await menu?.close();
  menu = await Menu.new({
    items: [
      { text: t("w.openMain"), action: openMain },
      { item: "Separator" },
      { text: t("set.widgetMode"), items: modes.map(mode => ({
        text: t(`set.widgetMode.${mode}`), checked: cfg.value.mode === mode, action: () => change({ mode }),
      })) },
      { text: t("set.surface"), items: surfaces.map(surface => ({
        text: t(`set.surface.${surface}`), checked: cfg.value.surface === surface, action: () => change({ surface }),
      })) },
      { text: t("set.tone"), items: styles.map(themeStyle => ({
        text: t(`set.tone.${themeStyle}`), checked: cfg.value.themeStyle === themeStyle, action: () => change({ themeStyle }),
      })) },
      ...(gpuCount.value > 1 ? [{
        text: t("ov.gpuSwitch"),
        items: Array.from({ length: gpuCount.value }, (_, index) => ({
          text: `GPU #${index + 1}`, checked: gpuIndex.value === index, action: () => selectGpu(index),
        })),
      }] : []),
      {
        text: t("profile.title"),
        items: PROFILES.map(({ id, labelKey }) => ({
          text: t(labelKey), checked: activeProfile.value === id,
          action: () => void applyProfile(id).catch(console.warn),
        })),
      },
      { item: "Separator" },
      {
        text: t("set.widgetLocked"), checked: cfg.value.locked,
        action: () => void updateSettings({ widget: { locked: !cfg.value.locked } }).catch(console.warn),
      },
      { text: t("w.hide"), action: hide },
    ],
  });
  if (disposed) return menu.close();
  await menu.popup();
}

onBeforeUnmount(() => {
  disposed = true;
  window.clearTimeout(hudTimer);
  window.clearTimeout(saveTimer);
  if (saveTimer !== undefined) void updateSettings({ widget: { opacity: opacity.value } }).catch(console.warn);
  unlisten?.();
  disposeSettings();
  void menu?.close().catch(console.warn);
});
</script>

<template>
  <WidgetFrame v-if="settingsState.loaded" v-bind="size"
    @wheel="adjustOpacity"
    @contextmenu.prevent="contextMenu().catch(console.warn)"
    @mousedown.capture="openOnDoubleClick"
    @dblclick="openOnDoubleClick">
    <WidgetFace :cfg="appearance" :tick="tick" :ping="ping" :hz="hz" :show-hud="showHud"
      @mode="change({ mode: $event })" @gpu="selectGpu" @open="openMain" @hide="hide" />
  </WidgetFrame>
</template>
