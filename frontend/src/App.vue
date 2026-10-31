<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import OverviewPage from "./components/OverviewPage.vue";
import ProcessPage from "./components/ProcessPage.vue";
import ServicesPage from "./components/ServicesPage.vue";
import NetstatPage from "./components/NetstatPage.vue";
import StartupPage from "./components/StartupPage.vue";
import HistoryPage from "./components/HistoryPage.vue";
import SettingsPage from "./components/SettingsPage.vue";
import { initStore } from "./store";
import { setMode, theme } from "./theme";
import { t } from "./i18n";

type Page = "overview" | "process" | "services" | "netstat" | "startup" | "history" | "settings";

const page = ref<Page>("overview");
const contentEl = ref<HTMLElement>();
watch(page, () => contentEl.value?.scrollTo(0, 0));
const navs: { id: Page; label: string; icon: string }[] = [
  {
    id: "overview",
    label: "概览",
    icon: "M3 17 L7 17 L9 11 L12 20 L14 14 L16 17 L21 17",
  },
  {
    id: "process",
    label: "进程",
    icon: "M4 6 h16 M4 12 h16 M4 18 h10",
  },
  {
    id: "services",
    label: "服务",
    icon: "M4 4 h16 v6 h-16 z M4 14 h16 v6 h-16 z M6.8 7 h0.01 M6.8 17 h0.01",
  },
  {
    id: "netstat",
    label: "网络",
    icon: "M12 3 a9 9 0 1 0 0 18 a9 9 0 1 0 0 -18 M3 12 h18 M12 3 c2.8 3.2 2.8 14.8 0 18 c-2.8 -3.2 -2.8 -14.8 0 -18",
  },
  {
    id: "startup",
    label: "启动项",
    icon: "M13 2 L4.5 13.5 h5.2 L8.6 22 L19.5 9.5 h-5.4 L15.4 2 Z",
  },
  {
    id: "history",
    label: "历史",
    icon: "M12 3 a9 9 0 1 0 0 18 a9 9 0 1 0 0 -18 M12 7.5 V12 l3.5 2",
  },
  {
    id: "settings",
    label: "设置",
    icon: "M12 8 a4 4 0 1 0 0 8 a4 4 0 1 0 0 -8 M12 2 v3 M12 19 v3 M2 12 h3 M19 12 h3 M4.9 4.9 l2.1 2.1 M17 17 l2.1 2.1 M19.1 4.9 L17 7 M7 17 l-2.1 2.1",
  },
];

/* 侧栏主题分段控件的滑块位置（按钮宽 30px + 间距 2px） */
const themeIdx = computed(() => ["auto", "light", "dark"].indexOf(theme.mode));

const pageComps = {
  overview: OverviewPage,
  process: ProcessPage,
  services: ServicesPage,
  netstat: NetstatPage,
  startup: StartupPage,
  history: HistoryPage,
  settings: SettingsPage,
};
const pageComp = computed(() => pageComps[page.value]);

const showTop = ref(false);

function onScroll(): void {
  showTop.value = (contentEl.value?.scrollTop ?? 0) > 240;
}

function toTop(): void {
  contentEl.value?.scrollTo({ top: 0, behavior: "smooth" });
}

const win = getCurrentWindow();

onMounted(() => {
  initStore();
  contentEl.value?.addEventListener("scroll", onScroll, { passive: true });
});
</script>

<template>
  <div class="shell">
    <!-- 顶部工具条：拖动窗口 + Windows 风格窗口按钮 -->
    <div class="titlebar" v-drag-region>
      <div class="tb-title">
        <svg viewBox="0 0 24 24" class="tb-logo">
          <path
            d="M1 13 H6.5 L8.5 9.5 L10.5 13 H12.5 L14.5 4.5 L17 19 L18.8 12.5 L20.6 13"
            fill="none"
            stroke="currentColor"
            stroke-width="2.2"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <circle cx="20.6" cy="13" r="2" style="fill: var(--green)" />
        </svg>
        Pulse · 系统监控
      </div>
      <div class="win-controls">
        <button class="win-btn" title="最小化" @click="win.minimize()">
          <svg viewBox="0 0 12 12"><path d="M1.5 6 h9" stroke="currentColor" stroke-width="1.2" /></svg>
        </button>
        <button class="win-btn" title="最大化 / 还原" @click="win.toggleMaximize()">
          <svg viewBox="0 0 12 12"><rect x="2" y="2" width="8" height="8" rx="1" fill="none" stroke="currentColor" stroke-width="1.2" /></svg>
        </button>
        <button class="win-btn close" title="关闭（最小化到托盘）" @click="win.close()">
          <svg viewBox="0 0 12 12"><path d="M2 2 L10 10 M10 2 L2 10" stroke="currentColor" stroke-width="1.2" /></svg>
        </button>
      </div>
    </div>

    <div class="body">
      <aside class="sidebar">
        <div class="brand">
          <span class="brand-mark">
            <svg viewBox="0 0 24 24">
              <path
                d="M1 13 H6.5 L8.5 9.5 L10.5 13 H12.5 L14.5 4.5 L17 19 L18.8 12.5 L20.6 13"
                fill="none"
                stroke="currentColor"
                stroke-width="2.2"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
              <circle cx="20.6" cy="13" r="2" style="fill: var(--green)" />
            </svg>
          </span>
          <span class="brand-name">PULSE</span>
        </div>

        <nav class="nav">
          <button
            v-for="n in navs"
            :key="n.id"
            class="nav-item"
            :class="{ active: page === n.id }"
            @click="page = n.id"
          >
            <svg viewBox="0 0 24 24" class="nav-icon">
              <path
                :d="n.icon"
                fill="none"
                stroke="currentColor"
                stroke-width="1.7"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
            {{ t(`nav.${n.id}`) }}
          </button>
        </nav>

        <div class="side-foot">
          <div class="theme-seg" role="group" aria-label="外观">
            <span class="theme-thumb" :style="{ transform: `translateX(${themeIdx * 32}px)` }" aria-hidden="true"></span>
            <button
              :class="{ active: theme.mode === 'auto' }"
              title="跟随系统"
              @click="setMode('auto')"
            >
              <svg viewBox="0 0 24 24" class="seg-icon"><circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" stroke-width="1.8" /><path d="M12 4 a8 8 0 0 1 0 16 Z" fill="currentColor" stroke="none" /></svg>
            </button>
            <button
              :class="{ active: theme.mode === 'light' }"
              title="浅色"
              @click="setMode('light')"
            >
              <svg viewBox="0 0 24 24" class="seg-icon"><circle cx="12" cy="12" r="4.2" fill="none" stroke="currentColor" stroke-width="1.8" /><path d="M12 2.5v2.4M12 19.1v2.4M2.5 12h2.4M19.1 12h2.4M5 5l1.7 1.7M17.3 17.3 19 19M19 5l-1.7 1.7M6.7 17.3 5 19" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" fill="none" /></svg>
            </button>
            <button
              :class="{ active: theme.mode === 'dark' }"
              title="深色"
              @click="setMode('dark')"
            >
              <svg viewBox="0 0 24 24" class="seg-icon"><path d="M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5Z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" /></svg>
            </button>
          </div>
          <span class="ver">v0.1.0</span>
        </div>
      </aside>

      <main ref="contentEl" class="content">
        <Transition name="page" mode="out-in">
          <component :is="pageComp" :key="page" />
        </Transition>
      </main>

      <Transition name="pop">
        <button v-if="showTop" class="to-top" title="返回顶部" @click="toTop">
          <svg viewBox="0 0 16 16">
            <path
              d="M3.5 10 L8 5.5 L12.5 10"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </svg>
        </button>
      </Transition>
    </div>
  </div>
</template>

<style>
/* ════════════════ Pulse 仪器面板 · 设计系统 ════════════════
   扁平实底 · 发丝线分割 · 等宽数字 · 无玻璃无渐变无光晕。
   面板之间靠 1px 线与留白组织层级，不靠阴影和模糊。 */
:root {
  color-scheme: light;
  --bg: #f3f2ef;
  --bg-panel: #ffffff;
  --bg-inset: #f6f5f2;
  --bg-hover: #ecebe7;
  --bg-active: #e3e2dd;
  --line: #e2e0da;
  --line-strong: #cbc9c1;
  --text-1: #1b1e22;
  --text-2: #5b636c;
  --text-3: #9aa2aa;
  --accent: #1c6fd6;
  --accent-soft: rgba(28, 111, 214, 0.1);
  --green: #1d9a5b;
  --orange: #b97a17;
  --red: #d5423a;
  --font-ui: "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", "PingFang SC",
    system-ui, sans-serif;
  --font-mono: "Cascadia Mono", "Cascadia Code", Consolas, "SF Mono", ui-monospace, monospace;
  /* 动效：快而稳，无弹跳 */
  --ease: cubic-bezier(0.3, 0.7, 0.4, 1);
  --t-fast: 0.13s;
  --t-med: 0.22s;
  --w-bg: #ffffff;
}
:root[data-theme="dark"] {
  color-scheme: dark;
  --bg: #121417;
  --bg-panel: #191c20;
  --bg-inset: #14171a;
  --bg-hover: #1e2227;
  --bg-active: #262b31;
  --line: #262b31;
  --line-strong: #384048;
  --text-1: #e3e6ea;
  --text-2: #9aa3ad;
  --text-3: #626c76;
  --accent: #4da3ff;
  --accent-soft: rgba(77, 163, 255, 0.13);
  --green: #42c878;
  --orange: #e0a23c;
  --red: #e5544b;
  --w-bg: #16191d;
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
textarea {
  user-select: text;
}
#app {
  height: 100%;
  position: relative;
}

::-webkit-scrollbar {
  width: 10px;
  height: 10px;
}
::-webkit-scrollbar-thumb {
  background: var(--line-strong);
  border-radius: 2px;
  border: 3px solid var(--bg);
  background-clip: padding-box;
}
::-webkit-scrollbar-thumb:hover {
  background: var(--text-3);
  border: 3px solid var(--bg);
  background-clip: padding-box;
}
::-webkit-scrollbar-track {
  background: transparent;
}
::-webkit-scrollbar-corner {
  background: transparent;
}

/* ══════════ 面板：实底 + 发丝线，无阴影无模糊 ══════════ */
.card {
  background: var(--bg-panel);
  border: 1px solid var(--line);
  border-radius: 8px;
  padding: 12px 14px;
  min-width: 0;
  transition: border-color var(--t-fast) ease;
}
.card:hover {
  border-color: var(--line-strong);
}

/* ══════════ 页面工具条：实底、属于框架的一部分（替代玻璃悬浮条） ══════════ */
.toolbar {
  position: sticky;
  top: 0;
  z-index: 6;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 9px 16px;
  background: var(--bg);
  border-bottom: 1px solid var(--line);
}
.toolbar h1 {
  margin: 0;
  font-size: 14.5px;
  font-weight: 600;
  letter-spacing: 0.1px;
}
.t-sub {
  font-size: 11.5px;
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
  padding: 12px 16px 16px;
}

/* 页面切换：快切，不做戏剧感 */
.page-enter-active {
  transition: opacity 0.16s ease, transform 0.16s var(--ease);
}
.page-leave-active {
  transition: opacity 0.08s ease;
}
.page-enter-from {
  opacity: 0;
  transform: translateY(3px);
}
.page-leave-to {
  opacity: 0;
}

/* 入场编排：轻，只为分组节奏服务 */
.rise > * {
  animation: rise 0.3s var(--ease) backwards;
}
.rise > *:nth-child(2) {
  animation-delay: 40ms;
}
.rise > *:nth-child(3) {
  animation-delay: 80ms;
}
.rise > *:nth-child(4) {
  animation-delay: 120ms;
}
.rise > *:nth-child(5) {
  animation-delay: 160ms;
}
.rise > *:nth-child(6) {
  animation-delay: 200ms;
}
.rise > *:nth-child(n + 7) {
  animation-delay: 240ms;
}
@keyframes rise {
  from {
    opacity: 0;
    transform: translateY(5px);
  }
}

/* ══════════ 分段控件：文字标签 + 滑动下划线（工作台页签风格） ══════════ */
.seg {
  position: relative;
  display: inline-flex;
  gap: 2px;
}
.seg .seg-thumb {
  position: absolute;
  bottom: 0;
  height: 2px;
  border-radius: 1px;
  background: var(--accent);
  pointer-events: none;
  transition: transform var(--t-med) var(--ease), width var(--t-med) var(--ease);
}
.seg button {
  border: none;
  background: transparent;
  color: var(--text-2);
  font-size: 12px;
  font-family: inherit;
  padding: 4px 10px 6px;
  border-radius: 4px 4px 0 0;
  cursor: default;
  transition: color var(--t-fast);
}
.seg button:hover {
  color: var(--text-1);
}
.seg button.active {
  color: var(--text-1);
  font-weight: 600;
}

/* ══════════ 按钮：平、薄、准 ══════════ */
.btn {
  background: transparent;
  border: 1px solid var(--line-strong);
  color: var(--text-1);
  border-radius: 5px;
  font-size: 11.5px;
  font-family: inherit;
  padding: 3.5px 11px;
  cursor: default;
  transition: background var(--t-fast), border-color var(--t-fast), color var(--t-fast);
}
.btn:hover {
  background: var(--bg-hover);
  border-color: var(--text-3);
}
.btn:active {
  background: var(--bg-active);
}
.btn.danger {
  color: var(--red);
  border-color: color-mix(in srgb, var(--red) 45%, var(--line-strong));
}
.btn.danger:hover {
  background: color-mix(in srgb, var(--red) 10%, transparent);
  border-color: var(--red);
}

/* ══════════ 开关（设置/启动项共用；knob 位移走 transform） ══════════ */
.switch {
  flex: 0 0 auto;
  width: 36px;
  height: 20px;
  border-radius: 10px;
  border: 1px solid var(--line-strong);
  background: var(--bg-inset);
  position: relative;
  cursor: default;
  transition: background var(--t-med) ease, border-color var(--t-med) ease;
  padding: 0;
  vertical-align: middle;
}
.switch .knob {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--text-3);
  transition: transform 0.18s var(--ease), background var(--t-med) ease;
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

/* 搜索框 */
.search {
  background: var(--bg-inset);
  border: 1px solid var(--line);
  border-radius: 5px;
  color: var(--text-1);
  font-size: 12px;
  font-family: inherit;
  padding: 4.5px 10px;
  outline: none;
  transition: border-color var(--t-fast), background var(--t-fast);
}
.search::placeholder {
  color: var(--text-3);
}
.search:focus {
  border-color: var(--accent);
  background: var(--bg-panel);
}

/* 数字与等宽场景 */
.mono {
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
}
</style>

<style scoped>
.shell {
  display: flex;
  flex-direction: column;
  height: 100vh;
}

/* ══════════ 标题栏：比内容更暗一档的实底条 ══════════ */
.titlebar {
  flex: 0 0 34px;
  display: flex;
  align-items: stretch;
  background: color-mix(in srgb, var(--bg) 88%, var(--text-1));
  border-bottom: 1px solid var(--line);
}
.tb-title {
  flex: 1;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 13px;
  font-size: 11.5px;
  color: var(--text-2);
  overflow: hidden;
  white-space: nowrap;
}
.tb-logo {
  width: 13px;
  height: 13px;
  color: var(--accent);
  flex: 0 0 auto;
}
.win-controls {
  display: flex;
  align-items: stretch;
}
.win-btn {
  width: 45px;
  border: none;
  background: transparent;
  color: var(--text-2);
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: default;
  padding: 0;
  transition: background var(--t-fast), color var(--t-fast);
}
.win-btn svg {
  width: 11px;
  height: 11px;
  display: block;
}
.win-btn:hover {
  background: var(--bg-hover);
  color: var(--text-1);
}
.win-btn.close:hover {
  background: #d5423a;
  color: #fff;
}

.body {
  flex: 1;
  display: flex;
  min-height: 0;
  position: relative;
}

/* ══════════ 侧栏：与内容同底，一条发丝线分界 ══════════ */
.sidebar {
  flex: 0 0 188px;
  display: flex;
  flex-direction: column;
  border-right: 1px solid var(--line);
  padding-top: 12px;
}
.brand {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 2px 16px 14px;
}
.brand-mark {
  width: 22px;
  height: 22px;
  border: 1px solid var(--line-strong);
  border-radius: 5px;
  color: var(--accent);
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
}
.brand-mark svg {
  width: 13px;
  height: 13px;
}
.brand-name {
  font-size: 11.5px;
  font-weight: 700;
  letter-spacing: 2.5px;
  color: var(--text-1);
}

.nav {
  display: flex;
  flex-direction: column;
  gap: 1px;
  padding: 0 8px;
}
.nav-item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 9px;
  height: 30px;
  border: none;
  background: transparent;
  color: var(--text-2);
  font-size: 12.5px;
  font-family: inherit;
  padding: 0 10px;
  border-radius: 4px;
  cursor: default;
  text-align: left;
  transition: color var(--t-fast), background var(--t-fast);
}
.nav-item:hover {
  background: var(--bg-hover);
  color: var(--text-1);
}
.nav-item.active {
  background: var(--bg-active);
  color: var(--text-1);
}
.nav-item.active::before {
  content: "";
  position: absolute;
  left: 0;
  top: 6px;
  bottom: 6px;
  width: 2px;
  border-radius: 1px;
  background: var(--accent);
}
.nav-icon {
  width: 15px;
  height: 15px;
  flex: 0 0 auto;
}

.side-foot {
  margin-top: auto;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 12px 16px;
}
.theme-seg {
  position: relative;
  display: inline-flex;
  gap: 2px;
}
.theme-thumb {
  position: absolute;
  bottom: 0;
  left: 0;
  width: 30px;
  height: 2px;
  border-radius: 1px;
  background: var(--accent);
  pointer-events: none;
  transition: transform var(--t-med) var(--ease);
}
.theme-seg button {
  border: none;
  background: transparent;
  color: var(--text-3);
  width: 30px;
  height: 24px;
  border-radius: 4px;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: default;
  padding: 0;
  transition: color var(--t-fast);
}
.theme-seg button:hover {
  color: var(--text-1);
}
.theme-seg button.active {
  color: var(--text-1);
}
.seg-icon {
  width: 13px;
  height: 13px;
}
.ver {
  font-size: 10px;
  color: var(--text-3);
  font-family: var(--font-mono);
}

/* ══════════ 内容区：外层不显示滚动条，滚动条只出现在卡片内部 ══════════ */
.content {
  flex: 1;
  min-width: 0;
  overflow-y: auto;
  scrollbar-width: none;
}
.content::-webkit-scrollbar {
  display: none;
}

/* 返回顶部：方一点，扁平 */
.to-top {
  position: absolute;
  right: 26px;
  bottom: 24px;
  z-index: 5;
  width: 34px;
  height: 34px;
  border-radius: 6px;
  border: 1px solid var(--line-strong);
  background: var(--bg-panel);
  color: var(--text-2);
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: default;
  padding: 0;
  transition: border-color var(--t-fast), color var(--t-fast), background var(--t-fast);
}
.to-top:hover {
  color: var(--accent);
  border-color: var(--accent);
}
.to-top:active {
  background: var(--bg-hover);
}
.to-top svg {
  width: 14px;
  height: 14px;
}
.pop-enter-active {
  transition: opacity 0.15s ease, transform 0.15s var(--ease);
}
.pop-leave-active {
  transition: opacity 0.1s ease;
}
.pop-enter-from,
.pop-leave-to {
  opacity: 0;
  transform: translateY(6px);
}
</style>
