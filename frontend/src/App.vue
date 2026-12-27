<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import mascotLogo from "./assets/pulse-logo.png";
import OverviewPage from "./components/OverviewPage.vue";
import ProcessPage from "./components/ProcessPage.vue";
import ServicesPage from "./components/ServicesPage.vue";
import NetstatPage from "./components/NetstatPage.vue";
import StartupPage from "./components/StartupPage.vue";
import HistoryPage from "./components/HistoryPage.vue";
import SettingsPage from "./components/SettingsPage.vue";
import CommandPalette from "./components/common/CommandPalette.vue";
import ToastHost from "./components/common/ToastHost.vue";
import type { AutoProfileEvent, PageId, ProfileId, ThemeMode } from "./types";
import {
  applyProfile,
  etwAvailable,
  goPage,
  initSettings,
  initTelemetry,
  disposeTelemetry,
  widgetVisible,
  latest,
  live,
  navState,
  openCommandPalette,
  PROFILES,
  pushToast,
  reportUiDemand,
  settingsState,
  staticInfo,
  toggleSidebar,
  updateSettings,
} from "./store";
import { theme } from "./theme";
import { fmtSpeedCompact, pctColor } from "./utils";
import { t } from "./i18n";

const navs: { id: PageId; icon: string }[] = [
  { id: "overview", icon: "M3 16 H7 L9.2 10 L12 19 L14.5 13 L16.5 16 H21" },
  { id: "process", icon: "M4 6 H20 M4 12 H20 M4 18 H13" },
  { id: "services", icon: "M4 5 H20 V10 H4 Z M4 14 H20 V19 H4 Z M7 7.5 H7.01 M7 16.5 H7.01" },
  { id: "netstat", icon: "M12 3 A9 9 0 1 0 12 21 A9 9 0 1 0 12 3 M3 12 H21 M12 3 C14.8 6.2 14.8 17.8 12 21 C9.2 17.8 9.2 6.2 12 3" },
  { id: "startup", icon: "M13 2 L4.5 13.5 H10 L8.8 22 L19.5 9.5 H14 Z" },
  { id: "history", icon: "M12 3 A9 9 0 1 0 12 21 A9 9 0 1 0 12 3 M12 7.5 V12 L15.5 14" },
  { id: "settings", icon: "M12 8.5 A3.5 3.5 0 1 0 12 15.5 A3.5 3.5 0 1 0 12 8.5 M12 2.5 V5 M12 19 V21.5 M2.5 12 H5 M19 12 H21.5 M5.2 5.2 L7 7 M17 17 L18.8 18.8 M18.8 5.2 L17 7 M7 17 L5.2 18.8" },
];

const pageComps: Record<PageId, unknown> = {
  overview: OverviewPage,
  process: ProcessPage,
  services: ServicesPage,
  netstat: NetstatPage,
  startup: StartupPage,
  history: HistoryPage,
  settings: SettingsPage,
};

const pageComp = computed(() => pageComps[navState.page]);
const contentEl = ref<HTMLElement | null>(null);
const showTop = ref(false);
const profileMenuOpen = ref(false);

const navEl = ref<HTMLElement>();
const indicatorY = ref(0);
function alignIndicator() {
  indicatorY.value = navEl.value?.querySelector<HTMLElement>(".active")?.offsetTop ?? 0;
}
onMounted(alignIndicator);
watch(() => navState.page, alignIndicator, { flush: "post" });

// 侧栏只重排一次，随后用位移衔接内容区，避免连续触发图表和虚拟表格的尺寸监听。
watch(() => navState.sidebarCollapsed, async () => {
  const el = contentEl.value;
  if (!el || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const left = el.offsetLeft;
  await nextTick();
  const style = getComputedStyle(el);
  el.animate([{ transform: `translateX(${left - el.offsetLeft}px)` }, { transform: "none" }], {
    duration: parseFloat(style.getPropertyValue("--t-med")) * 1000,
    easing: style.getPropertyValue("--ease").trim(),
  });
});

const themeIdx = computed(() => ["auto", "light", "dark"].indexOf(theme.mode));

const cpuPct = computed(() => latest.value?.cpuTotal ?? 0);
const memPct = computed(() => {
  const s = latest.value;
  if (!s || s.memTotal <= 0) return 0;
  return (s.memUsed / s.memTotal) * 100;
});
const netTotal = computed(() => {
  const nets = latest.value?.nets ?? [];
  let rx = 0;
  let tx = 0;
  for (const n of nets) {
    rx += n.rxBps;
    tx += n.txBps;
  }
  return { rx, tx };
});

const activeProfileLabel = computed(() => {
  const id = settingsState.data.activeProfile;
  return t(`profile.${id}`);
});

async function pickTheme(mode: ThemeMode): Promise<void> {
  await updateSettings({ themeMode: mode }).catch(() => {});
}

async function pickProfile(id: ProfileId): Promise<void> {
  profileMenuOpen.value = false;
  await applyProfile(id).catch(() => {});
}

async function toggleWidget(): Promise<void> {
  const next = !widgetVisible.value;
  try {
    await invoke("set_widget_visible", { visible: next });
    widgetVisible.value = next;
  } catch {
    // ignore
  }
}

watch(
  () => navState.page,
  (p) => {
    profileMenuOpen.value = false;
    contentEl.value?.scrollTo(0, 0);
    reportUiDemand(p === "process");
  }
);

function onScroll(): void {
  showTop.value = (contentEl.value?.scrollTop ?? 0) > 260;
}

function toTop(): void {
  contentEl.value?.scrollTo({ top: 0, behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
}

function onDocClick(e: MouseEvent): void {
  const el = e.target as HTMLElement | null;
  if (!el?.closest(".profile-wrap")) {
    profileMenuOpen.value = false;
  }
}

const win = getCurrentWindow();
let unlistenWidgetVis: UnlistenFn | null = null;
let unlistenAutoProfile: UnlistenFn | null = null;

onMounted(async () => {
  await initSettings();
  void initTelemetry();
  widgetVisible.value = await invoke<boolean>("is_widget_visible").catch(() => true);
  unlistenWidgetVis = await listen<boolean>("widget-visibility", (ev) => {
    widgetVisible.value = ev.payload;
  });
  unlistenAutoProfile = await listen<AutoProfileEvent>("auto-profile-switched", (ev) => {
    const { profile, reason } = ev.payload;
    pushToast(t("profile.autoSwitched", { name: t(`profile.${profile}`) }), {
      kind: "info",
      detail: t(`profile.reason.${reason}`),
      durationMs: 3600,
    });
  });
  contentEl.value?.addEventListener("scroll", onScroll, { passive: true });
  document.addEventListener("mousedown", onDocClick);
});

onBeforeUnmount(() => {
  disposeTelemetry();
  unlistenWidgetVis?.();
  unlistenWidgetVis = null;
  unlistenAutoProfile?.();
  unlistenAutoProfile = null;
  contentEl.value?.removeEventListener("scroll", onScroll);
  document.removeEventListener("mousedown", onDocClick);
});
</script>

<template>
  <div class="shell">
    <!-- 顶部精密标题栏：品牌 + 实时脉搏条 + 情景模式 + 命令面板 + 窗口控制 -->
    <header class="titlebar" v-drag-region>
      <div class="tb-left">
        <span class="tb-mark">
          <img :src="mascotLogo" alt="Pulse" class="tb-logo-img" draggable="false" />
        </span>
        <span class="tb-brand">PULSE</span>
        <span class="tb-sep"></span>

        <!-- 实时顶栏遥测摘要 -->
        <div class="tb-pulse mono" :class="{ muted: !live }">
          <span class="tp-chip">
            <i class="tp-k">CPU</i>
            <b :style="{ color: pctColor(cpuPct) }">{{ cpuPct.toFixed(0) }}%</b>
          </span>
          <span class="tp-chip">
            <i class="tp-k">MEM</i>
            <b :style="{ color: pctColor(memPct) }">{{ memPct.toFixed(0) }}%</b>
          </span>
          <span class="tp-chip">
            <i class="tp-k">↓</i>
            <b>{{ fmtSpeedCompact(netTotal.rx) }}</b>
          </span>
          <span class="tp-chip">
            <i class="tp-k">↑</i>
            <b>{{ fmtSpeedCompact(netTotal.tx) }}</b>
          </span>
        </div>
      </div>

      <div class="tb-actions" data-no-drag>
        <!-- 命令面板触发 -->
        <button
          type="button"
          class="tb-cmd"
          :title="t('cmd.placeholder')"
          @click="openCommandPalette"
        >
          <svg viewBox="0 0 24 24" class="ico-sm">
            <circle cx="11" cy="11" r="7" fill="none" stroke="currentColor" stroke-width="1.8" />
            <path d="M16.5 16.5 L21 21" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
          </svg>
          <span class="tb-cmd-text">{{ t("cmd.hint") }}</span>
          <kbd class="kbd">Ctrl K</kbd>
        </button>

        <!-- 情景模式下拉 -->
        <div class="profile-wrap" @keydown.esc="profileMenuOpen = false">
          <button
            type="button"
            class="tb-pill"
            :aria-expanded="profileMenuOpen"
            :class="{ hot: settingsState.data.activeProfile !== 'default' }"
            @click="profileMenuOpen = !profileMenuOpen"
          >
            <i class="pill-dot"></i>
            <span>{{ activeProfileLabel }}</span>
          </button>
          <Transition name="pop">
            <div v-if="profileMenuOpen" class="profile-menu">
              <button
                v-for="p in PROFILES"
                :key="p.id"
                type="button"
                class="pm-item"
                :class="{ active: settingsState.data.activeProfile === p.id }"
                @click="pickProfile(p.id)"
              >
                <div class="pm-head">
                  <span>{{ t(p.labelKey) }}</span>
                  <i v-if="settingsState.data.activeProfile === p.id" class="pm-check">●</i>
                </div>
                <div class="pm-desc">{{ t(p.descKey) }}</div>
              </button>
            </div>
          </Transition>
        </div>

        <!-- 悬浮窗快捷开关 -->
        <button
          type="button"
          class="tb-ico-btn"
          :class="{ on: widgetVisible }"
          :title="t('cmd.toggleWidget')"
          @click="toggleWidget"
        >
          <svg viewBox="0 0 24 24" class="ico-sm">
            <rect x="3" y="4" width="18" height="16" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.7" />
            <rect x="11.5" y="10.5" width="7" height="6" rx="1.2" fill="currentColor" opacity="0.85" />
          </svg>
        </button>
      </div>

      <div class="win-controls" data-no-drag>
        <button type="button" class="win-btn" title="最小化" @click="win.minimize()">
          <svg viewBox="0 0 12 12"><path d="M1.5 6 H10.5" stroke="currentColor" stroke-width="1.2" /></svg>
        </button>
        <button type="button" class="win-btn" title="最大化 / 还原" @click="win.toggleMaximize()">
          <svg viewBox="0 0 12 12"><rect x="2" y="2" width="8" height="8" rx="1" fill="none" stroke="currentColor" stroke-width="1.2" /></svg>
        </button>
        <button type="button" class="win-btn close" title="最小化到托盘" @click="win.close()">
          <svg viewBox="0 0 12 12"><path d="M2 2 L10 10 M10 2 L2 10" stroke="currentColor" stroke-width="1.2" /></svg>
        </button>
      </div>
    </header>

    <div class="body">
      <aside class="sidebar" :class="{ collapsed: navState.sidebarCollapsed }">
        <nav ref="navEl" class="nav">
          <i class="nav-indicator" aria-hidden="true" :style="{ transform: `translateY(${indicatorY}px)` }" />
          <button
            v-for="n in navs"
            :key="n.id"
            type="button"
            class="nav-item"
            :class="{ active: navState.page === n.id }"
            :aria-current="navState.page === n.id ? 'page' : undefined"
            :title="navState.sidebarCollapsed ? t(`nav.${n.id}`) : undefined"
            @click="goPage(n.id)"
          >
            <svg viewBox="0 0 24 24" class="nav-icon">
              <path
                :d="n.icon"
                fill="none"
                stroke="currentColor"
                stroke-width="1.75"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
            <span class="nav-label">{{ t(`nav.${n.id}`) }}</span>
          </button>
        </nav>

        <div class="side-foot">
          <div v-if="!navState.sidebarCollapsed" class="side-status">
            <span class="status-pill mono" :class="{ ok: staticInfo?.isAdmin || etwAvailable }">
              <i></i>
              {{ staticInfo?.isAdmin ? t("common.admin") : t("common.standard") }}
            </span>
            <span class="ver mono">v{{ staticInfo?.appVersion ?? "0.2.0" }}</span>
          </div>

          <div class="side-controls">
            <div v-if="!navState.sidebarCollapsed" class="theme-seg" role="group">
              <span
                class="theme-thumb"
                :style="{ transform: `translateX(${Math.max(0, themeIdx) * 30}px)` }"
                aria-hidden="true"
              ></span>
              <button
                type="button"
                :class="{ active: theme.mode === 'auto' }"
                :title="t('set.theme.auto')"
                @click="pickTheme('auto')"
              >
                <svg viewBox="0 0 24 24" class="seg-icon">
                  <circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" stroke-width="1.8" />
                  <path d="M12 4 A8 8 0 0 1 12 20 Z" fill="currentColor" />
                </svg>
              </button>
              <button
                type="button"
                :class="{ active: theme.mode === 'light' }"
                :title="t('set.theme.light')"
                @click="pickTheme('light')"
              >
                <svg viewBox="0 0 24 24" class="seg-icon">
                  <circle cx="12" cy="12" r="4" fill="none" stroke="currentColor" stroke-width="1.8" />
                  <path d="M12 2.5V5M12 19V21.5M2.5 12H5M19 12H21.5M5.2 5.2L7 7M17 17L18.8 18.8M18.8 5.2L17 7M7 17L5.2 18.8" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
                </svg>
              </button>
              <button
                type="button"
                :class="{ active: theme.mode === 'dark' }"
                :title="t('set.theme.dark')"
                @click="pickTheme('dark')"
              >
                <svg viewBox="0 0 24 24" class="seg-icon">
                  <path d="M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5Z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" />
                </svg>
              </button>
            </div>

            <button
              type="button"
              class="collapse-btn"
              :title="navState.sidebarCollapsed ? t('nav.expand') : t('nav.collapse')"
              @click="toggleSidebar"
            >
              <svg viewBox="0 0 24 24" class="seg-icon" :class="{ flip: navState.sidebarCollapsed }">
                <path d="M14 6 L8 12 L14 18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
            </button>
          </div>
        </div>
      </aside>

      <main ref="contentEl" class="content" :class="{ fixed: ['process', 'netstat', 'services', 'startup'].includes(navState.page) }">
        <Transition name="page">
          <component :is="pageComp" :key="navState.page" />
        </Transition>
      </main>

      <Transition name="pop">
        <button v-if="showTop" type="button" class="to-top" title="Top" @click="toTop">
          <svg viewBox="0 0 16 16">
            <path d="M3.5 10 L8 5.5 L12.5 10" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        </button>
      </Transition>
    </div>

    <CommandPalette />
    <ToastHost />
  </div>
</template>

<style>
/* ════════════════ Pulse 2.0 · Precision Telemetry Design System ════════════════ */
:root {
  color-scheme: light;
  --bg: #f4f3ef;
  --bg-panel: #ffffff;
  --bg-elevated: #ffffff;
  --bg-inset: #f7f6f3;
  --bg-hover: #ecebe6;
  --bg-active: #e4e2dc;
  --line: #e3e1da;
  --line-strong: #cccac2;
  --text-1: #171a1f;
  --text-2: #565f69;
  --text-3: #697481;
  --accent: #1b6be0;
  --accent-soft: color-mix(in srgb, var(--accent) 12%, transparent);
  --green: #169457;
  --orange: #c47c14;
  --red: #d63f38;
  --teal: #0c8f8f;
  --purple: #7c52d6;
  --font-ui: "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", "PingFang SC", system-ui, sans-serif;
  --font-mono: "Cascadia Mono", "Cascadia Code", Consolas, "SF Mono", ui-monospace, monospace;
  --ctrl-h: 28px;
  --ctrl-h-sm: 24px;
  --page-pad-x: 20px;
  --page-pad-y: 16px;
  --gap: 14px;
  --radius-card: 10px;
  --radius-ctrl: 7px;
  --title-page: 15px;
  --title-card: 13px;
  --caption: 11.5px;
  --toolbar-h: 48px;
  --subbar-h: 49px;
  --t-page: 160ms;
  --ease-spring: cubic-bezier(.22, 1.16, .36, 1);
  --ease: cubic-bezier(0.22, 1, 0.36, 1);
  --t-fast: 0.14s;
  --t-med: 0.24s;
  --t-slow: 0.42s;
}

:root[data-theme="dark"] {
  color-scheme: dark;
  --bg: #0f1216;
  --bg-panel: #15191f;
  --bg-elevated: #1b2028;
  --bg-inset: #11151a;
  --bg-hover: #1d222a;
  --bg-active: #242b35;
  --line: #232933;
  --line-strong: #353e4c;
  --text-1: #e6eaef;
  --text-2: #98a2ae;
  --text-3: #8894a4;
  --accent: #4da3ff;
  --accent-soft: color-mix(in srgb, var(--accent) 14%, transparent);
  --green: #3dd080;
  --orange: #e6a43c;
  --red: #f0564e;
  --teal: #39c4c4;
  --purple: #a282ff;
}

* {
  box-sizing: border-box;
}
html,
body {
  margin: 0;
  padding: 0;
  height: 100%;
}
body {
  background: var(--bg);
  color: var(--text-1);
  font-family: var(--font-ui);
  font-size: 13px;
  overflow: hidden;
  -webkit-font-smoothing: antialiased;
  user-select: none;
}
input,
textarea,
.selectable {
  user-select: text;
}
#app {
  height: 100%;
  position: relative;
}

::-webkit-scrollbar {
  width: 9px;
  height: 9px;
}
::-webkit-scrollbar-thumb {
  background: var(--line-strong);
  border-radius: 3px;
  border: 2.5px solid transparent;
  background-clip: content-box;
}
::-webkit-scrollbar-thumb:hover {
  background: var(--text-3);
  border: 2.5px solid transparent;
  background-clip: content-box;
}
::-webkit-scrollbar-track,
::-webkit-scrollbar-corner {
  background: transparent;
}

.mono {
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
}

/* ══════════ 卡片与工具条 ══════════ */
.card {
  background: var(--bg-panel);
  border: 1px solid var(--line);
  border-radius: var(--radius-card);
  padding: 14px 16px;
  min-width: 0;
}
.card:hover {
  border-color: var(--line-strong);
}
.card.flat:hover {
  border-color: var(--line);
}

.toolbar {
  position: sticky;
  top: 0;
  z-index: 8;
  display: flex;
  align-items: center;
  gap: 12px;
  height: var(--toolbar-h);
  flex: none;
  padding: 0 var(--page-pad-x);
  white-space: nowrap;
  background: var(--bg);
  border-bottom: 1px solid var(--line);
}
.toolbar h1 {
  margin: 0;
  font-size: var(--title-page);
  font-weight: 600;
  letter-spacing: 0.1px;
  white-space: nowrap;
}
.t-sub {
  font-size: var(--caption);
  color: var(--text-3);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.t-right {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 10px;
  flex: 0 0 auto;
}
.page-body {
  padding: var(--page-pad-y) var(--page-pad-x) 56px;
}
.workbench, .workbench > .page-body {
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.workbench { height: 100%; }
.workbench > .page-body { flex: 1; padding-bottom: var(--page-pad-y); }
.subbar {
  display: flex;
  align-items: center;
  gap: 10px;
  height: var(--subbar-h);
  flex: none;
  padding: 10px var(--page-pad-x);
  border-bottom: 1px solid var(--line);
  background: var(--bg-panel);
}
.subbar > :first-child { margin-right: auto; }
.workbench .table-card {
  flex: 1;
  min-height: 0;
  padding: 0;
  overflow: hidden auto;
  overflow-anchor: none;
  scrollbar-gutter: stable;
}
.workbench .table-card > table {
  width: 100%;
  table-layout: fixed;
  border-spacing: 0;
  font-size: 12px;
}
:where(.workbench .table-card) :is(th, td) {
  padding: 0 10px;
  height: var(--row-height, 36px);
  text-align: left;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  border-bottom: 1px solid var(--line);
}
:where(.workbench .table-card) th {
  position: sticky;
  top: 0;
  z-index: 1;
  background: var(--bg-inset);
  color: var(--text-2);
  font-size: var(--caption);
  font-weight: 500;
}
.workbench .table-card tbody tr:last-child td { border-bottom: 0; }
.workbench .table-card tbody tr:not(.spacer, .selected):hover { background: var(--bg-hover); }
.workbench .table-card .empty { padding: 36px 0; text-align: center; color: var(--text-3); }
.row-move { transition: transform var(--t-med) var(--ease); }
.row-enter-active, .row-leave-active { transition: opacity var(--t-fast); }
.row-enter-from, .row-leave-to { opacity: 0; }

/* 离场页脱离文档流，避免两个页面叠加撑高滚动区域。 */
.page-enter-active, .page-leave-active {
  transition: opacity var(--t-page) var(--ease), transform var(--t-page) var(--ease);
}
.page-leave-active { position: absolute; inset: 0; overflow: hidden; pointer-events: none; }
.page-enter-from { opacity: 0; transform: translateY(6px); }
.page-leave-to { opacity: 0; transform: translateY(-3px); }

.rise > * {
  animation: rise var(--t-page) var(--ease) backwards;
}
.rise > *:nth-child(2) { animation-delay: 15ms; }
.rise > *:nth-child(3) { animation-delay: 30ms; }
.rise > *:nth-child(4) { animation-delay: 45ms; }
.rise > *:nth-child(5) { animation-delay: 60ms; }
.rise > *:nth-child(n + 6) { animation-delay: 75ms; }
@keyframes rise {
  from {
    opacity: 0;
    transform: translateY(6px);
  }
}

/* ══════════ 通用交互控件 ══════════ */
button, select, input:is([type="checkbox"], [type="range"]) { cursor: pointer; }
button { transition: transform var(--t-fast) var(--ease); }
button:disabled, input:disabled, select:disabled { cursor: not-allowed; }
:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
button:enabled:active { transform: scale(.97); }
.seg {
  height: var(--ctrl-h);
  flex: none;
  position: relative;
  display: inline-flex;
  gap: 2px;
  background: var(--bg-inset);
  border: 1px solid var(--line);
  border-radius: var(--radius-ctrl);
  padding: 2px;
}
.seg .seg-thumb {
  position: absolute;
  top: 2px;
  bottom: 2px;
  left: 0;
  border-radius: 4px;
  background: var(--bg-panel);
  border: 1px solid var(--line-strong);
  pointer-events: none;
  transition: transform var(--t-med) var(--ease-spring);
}
.seg button {
  position: relative;
  z-index: 1;
  border: none;
  background: transparent;
  color: var(--text-2);
  font-size: var(--caption);
  font-family: inherit;
  padding: 0 9px;
  font-weight: 500;
  border-radius: 4px;
  white-space: nowrap;
}
.seg button:hover {
  color: var(--text-1);
}
.seg button.active {
  color: var(--accent);
  text-shadow: 0 0 .3px currentColor;
}

.btn {
  --h: var(--ctrl-h);
  height: var(--h);
  justify-content: center;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  background: var(--bg-panel);
  border: 1px solid var(--line-strong);
  color: var(--text-1);
  border-radius: var(--radius-ctrl);
  font-size: var(--caption);
  font-family: inherit;
  padding: 0 10px;
  white-space: nowrap;
}
.btn:hover:not(:disabled) {
  background: var(--bg-hover);
  border-color: var(--text-3);
}
.btn.sm { --h: var(--ctrl-h-sm); padding-inline: 8px; }
.btn.icon-only { width: var(--h); padding: 0; flex: none; }
.btn.mono { font-family: var(--font-mono); }
.btn.subtle { background: var(--bg-inset); color: var(--text-2); border-color: var(--line); }
.btn:disabled {
  opacity: 0.45;
}
.btn.primary {
  background: var(--accent);
  border-color: var(--accent);
  color: #fff;
}
.btn.primary:hover:not(:disabled) {
  background: color-mix(in srgb, var(--accent) 90%, var(--text-1));
  border-color: var(--accent);
}
.btn.danger {
  color: var(--red);
  border-color: color-mix(in srgb, var(--red) 45%, var(--line-strong));
}
.btn.danger:hover:not(:disabled) {
  background: color-mix(in srgb, var(--red) 12%, transparent);
  border-color: var(--red);
}
.btn.ghost {
  background: transparent;
  border-color: transparent;
  color: var(--text-2);
}
.btn.ghost:hover:not(:disabled) {
  background: var(--bg-hover);
  color: var(--text-1);
}

.btn.is-active, .btn.is-active:hover:not(:disabled) {
  color: var(--accent);
  background: var(--accent-soft);
  border-color: color-mix(in srgb, var(--accent) 45%, transparent);
}
.switch {
  flex: 0 0 auto;
  width: 36px;
  height: 20px;
  border-radius: 10px;
  border: 1px solid var(--line-strong);
  background: var(--bg-inset);
  position: relative;
  padding: 0;
}
.switch .knob {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--text-3);
  transition: transform var(--t-med) var(--ease);
}
.switch.on {
  background: var(--accent);
  border-color: var(--accent);
}
.switch.on .knob {
  background: #fff;
  transform: translateX(16px);
}
.switch:disabled {
  opacity: 0.45;
}

.search {
  height: var(--ctrl-h);
  min-width: 0;
  background: var(--bg-inset);
  border: 1px solid var(--line);
  border-radius: var(--radius-ctrl);
  color: var(--text-1);
  font-size: 12px;
  font-family: inherit;
  padding: 5px 10px;
}
.search::placeholder {
  color: var(--text-3);
}
.search:focus {
  border-color: var(--accent);
  background: var(--bg-panel);
}

.badge {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 10.5px;
  padding: 1.5px 6px;
  border-radius: 4px;
  border: 1px solid var(--line);
  background: var(--bg-inset);
  color: var(--text-2);
  white-space: nowrap;
}
.badge.accent {
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 40%, transparent);
  background: var(--accent-soft);
}
.badge.green {
  color: var(--green);
  border-color: color-mix(in srgb, var(--green) 40%, transparent);
  background: color-mix(in srgb, var(--green) 11%, transparent);
}
.badge.orange {
  color: var(--orange);
  border-color: color-mix(in srgb, var(--orange) 40%, transparent);
  background: color-mix(in srgb, var(--orange) 11%, transparent);
}
.badge.red {
  color: var(--red);
  border-color: color-mix(in srgb, var(--red) 40%, transparent);
  background: color-mix(in srgb, var(--red) 11%, transparent);
}

.kbd {
  font-family: var(--font-mono);
  font-size: 10px;
  padding: 1px 5px;
  border-radius: 4px;
  border: 1px solid var(--line-strong);
  background: var(--bg-inset);
  color: var(--text-3);
  line-height: 1.4;
}

.bar-track {
  height: 5px;
  border-radius: 3px;
  background: var(--bg-inset);
  overflow: hidden;
}
.bar-fill {
  height: 100%;
  border-radius: 3px;
  transform-origin: left;
  transition: transform var(--t-med) var(--ease);
}

.err-banner {
  margin-bottom: 10px;
  padding: 8px 12px;
  border-radius: var(--radius-ctrl);
  border: 1px solid color-mix(in srgb, var(--red) 45%, transparent);
  background: color-mix(in srgb, var(--red) 10%, transparent);
  color: var(--red);
  font-size: 12px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

/* ══════════ 精密微动效基类 ══════════ */
@keyframes pulse-dot {
  50% { opacity: .55; transform: scale(.85); }
}
@keyframes spin-linear {
  from { transform: rotate(0deg); }
  to { transform: rotate(360deg); }
}
.pulse-dot {
  animation: pulse-dot 2s var(--ease) infinite;
}
.spin-fan {
  animation: spin-linear var(--fan-dur, 1.4s) linear infinite;
  transform-origin: center;
}
@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after, *::backdrop {
    transition: none !important;
    animation: none !important;
    scroll-behavior: auto !important;
  }
  button:enabled:active { transform: none !important; }
}
</style>

<style scoped>
.shell {
  display: flex;
  flex-direction: column;
  height: 100vh;
}

/* ══════════ 顶栏 ══════════ */
.titlebar {
  flex: 0 0 38px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  background: var(--bg-panel);
  border-bottom: 1px solid var(--line);
  padding-left: 12px;
}
.tb-left {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
}
.tb-mark {
  width: 22px;
  height: 22px;
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
}
.tb-logo-img {
  width: 20px;
  height: 20px;
  object-fit: contain;
  display: block;
}
.tb-brand {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 2.2px;
  color: var(--text-1);
}
.tb-sep {
  width: 1px;
  height: 14px;
  background: var(--line-strong);
}
.tb-pulse {
  display: flex;
  align-items: center;
  gap: 11px;
  font-size: 11px;
  color: var(--text-2);
  overflow: hidden;
}
.tb-pulse.muted {
  opacity: 0.45;
}
.tp-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
}
.tp-k {
  font-style: normal;
  font-size: 10px;
  color: var(--text-3);
}
.tp-chip b {
  font-weight: 600;
  color: var(--text-1);
}

.tb-actions {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 6px;
}
.tb-cmd {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  height: 26px;
  padding: 0 8px;
  border-radius: var(--radius-ctrl);
  border: 1px solid var(--line);
  background: var(--bg-inset);
  color: var(--text-2);
  font-size: var(--caption);
  font-family: inherit;
}
.tb-cmd:hover {
  border-color: var(--line-strong);
  color: var(--text-1);
  background: var(--bg-hover);
}
.tb-cmd-text {
  margin-right: 4px;
}
.ico-sm {
  width: 13px;
  height: 13px;
  display: block;
}

.profile-wrap {
  position: relative;
}
.tb-pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 26px;
  padding: 0 9px;
  border-radius: var(--radius-ctrl);
  border: 1px solid var(--line);
  background: var(--bg-inset);
  color: var(--text-2);
  font-size: var(--caption);
  font-family: inherit;
}
.tb-pill:hover {
  border-color: var(--line-strong);
  color: var(--text-1);
}
.tb-pill.hot {
  border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  background: var(--accent-soft);
  color: var(--accent);
}
.pill-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--green);
}
.tb-pill.hot .pill-dot {
  background: var(--accent);
}
.profile-menu {
  transform-origin: top right;
  position: absolute;
  right: 0;
  top: calc(100% + 6px);
  width: 230px;
  padding: 5px;
  border-radius: 8px;
  background: var(--bg-elevated);
  border: 1px solid var(--line-strong);
  box-shadow: 0 8px 24px color-mix(in srgb, var(--text-1) 10%, transparent);
  z-index: 30;
}
.pm-item {
  width: 100%;
  border: none;
  background: transparent;
  text-align: left;
  padding: 7px 9px;
  border-radius: var(--radius-ctrl);
  font-family: inherit;
  color: var(--text-1);
}
.pm-item:hover {
  background: var(--bg-hover);
}
.pm-item.active {
  background: var(--accent-soft);
}
.pm-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  font-weight: 600;
}
.pm-check {
  font-style: normal;
  font-size: 9px;
  color: var(--accent);
}
.pm-desc {
  font-size: 10.5px;
  color: var(--text-3);
  margin-top: 2px;
}

.tb-ico-btn {
  width: 26px;
  height: 26px;
  border-radius: var(--radius-ctrl);
  border: 1px solid var(--line);
  background: var(--bg-inset);
  color: var(--text-3);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
}
.tb-ico-btn:hover {
  color: var(--text-1);
  border-color: var(--line-strong);
}
.tb-ico-btn.on {
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  background: var(--accent-soft);
}

.win-controls {
  display: flex;
  align-items: center;
  height: 100%;
  margin-left: 4px;
}
.win-btn {
  height: 26px;
  border-radius: var(--radius-ctrl);
  width: 40px;
  border: none;
  background: transparent;
  color: var(--text-2);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
}
.win-btn svg {
  width: 11px;
  height: 11px;
}
.win-btn:hover {
  background: var(--bg-hover);
  color: var(--text-1);
}
.win-btn.close:hover {
  background: var(--red);
  color: #fff;
}

/* ══════════ 主体布局 ══════════ */
.body {
  flex: 1;
  display: flex;
  min-height: 0;
  position: relative;
}

.sidebar {
  --expanded: 176px;
  --rail: 54px;
  position: relative;
  isolation: isolate;
  z-index: 2;
  flex: 0 0 var(--expanded);
  display: flex;
  flex-direction: column;
  padding: 10px 1px 8px 0;
  min-width: 0;
}
.sidebar.collapsed { flex-basis: var(--rail); }
.sidebar::before {
  content: "";
  box-sizing: border-box;
  position: absolute;
  inset: 0 auto 0 0;
  z-index: -1;
  width: var(--expanded);
  border-right: 1px solid var(--line);
  background: var(--bg-panel);
  transition: transform var(--t-med) var(--ease);
}
.sidebar.collapsed::before { transform: translateX(calc(var(--rail) - var(--expanded))); }

.nav {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 0 8px;
}
.nav-item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 10px;
  height: 36px;
  border: none;
  background: transparent;
  color: var(--text-2);
  font-size: 12.5px;
  font-family: inherit;
  padding: 0 11px;
  border-radius: var(--radius-ctrl);
  text-align: left;
}
.sidebar.collapsed .nav-item {
  gap: 0;
  justify-content: center;
  padding: 0;
}
.nav-item:hover {
  background: var(--bg-hover);
  color: var(--text-1);
}
.nav-item.active {
  background: var(--bg-active);
  color: var(--text-1);
  font-weight: 600;
}
.nav-indicator {
  position: absolute;
  top: 8px;
  left: 8px;
  height: 20px;
  width: 3px;
  border-radius: 2px;
  background: var(--accent);
  pointer-events: none;
  z-index: 1;
  transition: transform var(--t-med) var(--ease);
}
.sidebar.collapsed .nav-label { position: absolute; max-width: 100%; opacity: 0; transform: translateX(-8px); pointer-events: none; }
.nav-icon {
  width: 15px;
  height: 15px;
  flex: 0 0 auto;
}
.nav-label {
  transition: opacity var(--t-med) var(--ease), transform var(--t-med) var(--ease);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.side-foot {
  margin-top: auto;
  padding: 10px 10px 4px;
  border-top: 1px solid var(--line);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.side-status {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 2px;
}
.status-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 10px;
  color: var(--text-3);
}
.status-pill i {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--text-3);
}
.status-pill.ok {
  color: var(--green);
}
.status-pill.ok i {
  background: var(--green);
}
.ver {
  font-size: 10px;
  color: var(--text-3);
}

.side-controls {
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.sidebar.collapsed .side-controls {
  justify-content: center;
}

.theme-seg {
  position: relative;
  display: inline-flex;
  background: var(--bg-inset);
  border: 1px solid var(--line);
  border-radius: var(--radius-ctrl);
  padding: 2px;
}
.theme-thumb {
  position: absolute;
  top: 2px;
  bottom: 2px;
  left: 2px;
  width: 28px;
  border-radius: 4px;
  background: var(--bg-panel);
  border: 1px solid var(--line-strong);
  pointer-events: none;
  transition: transform var(--t-med) var(--ease);
}
.theme-seg button {
  position: relative;
  z-index: 1;
  border: none;
  background: transparent;
  color: var(--text-3);
  width: 30px;
  height: 22px;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
}
.theme-seg button:hover,
.theme-seg button.active {
  color: var(--text-1);
}
.seg-icon {
  width: 13px;
  height: 13px;
  transition: transform var(--t-med) var(--ease);
}
.seg-icon.flip {
  transform: rotate(180deg);
}

.collapse-btn {
  width: 26px;
  height: 26px;
  border-radius: var(--radius-ctrl);
  border: 1px solid var(--line);
  background: var(--bg-inset);
  color: var(--text-3);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
}
.collapse-btn:hover {
  color: var(--text-1);
  border-color: var(--line-strong);
}

.content.fixed { overflow: hidden; }
.content {
  position: relative;
  overflow-x: hidden;
  flex: 1;
  min-width: 0;
  overflow-y: auto;
  scrollbar-width: none;
}
.content::-webkit-scrollbar {
  display: none;
}

.to-top {
  position: absolute;
  right: 22px;
  bottom: 20px;
  z-index: 6;
  width: 34px;
  height: 34px;
  border-radius: 7px;
  border: 1px solid var(--line-strong);
  background: var(--bg-elevated);
  color: var(--text-2);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
}
.to-top:hover {
  color: var(--accent);
  border-color: var(--accent);
}
.to-top svg {
  width: 14px;
  height: 14px;
}

.pop-enter-active, .pop-leave-active {
  transition: opacity var(--t-fast) var(--ease), transform var(--t-fast) var(--ease);
}
.pop-enter-from, .pop-leave-to { opacity: 0; transform: translateY(-4px) scale(.97); }
</style>
