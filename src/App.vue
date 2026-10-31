<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import OverviewPage from "./components/OverviewPage.vue";
import ProcessPage from "./components/ProcessPage.vue";
import NetstatPage from "./components/NetstatPage.vue";
import StartupPage from "./components/StartupPage.vue";
import HistoryPage from "./components/HistoryPage.vue";
import SettingsPage from "./components/SettingsPage.vue";
import { initStore } from "./store";
import { setMode, theme } from "./theme";

type Page = "overview" | "process" | "netstat" | "startup" | "history" | "settings";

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

const navIdx = computed(() => Math.max(0, navs.findIndex((n) => n.id === page.value)));

const showTop = ref(false);
const scrolled = ref(false);

function onScroll(): void {
  const top = contentEl.value?.scrollTop ?? 0;
  showTop.value = top > 240;
  scrolled.value = top > 12;
}

function toTop(): void {
  contentEl.value?.scrollTo({ top: 0, behavior: "smooth" });
}

const win = getCurrentWindow();

const pageComps = {
  overview: OverviewPage,
  process: ProcessPage,
  netstat: NetstatPage,
  startup: StartupPage,
  history: HistoryPage,
  settings: SettingsPage,
};
const pageComp = computed(() => pageComps[page.value]);

onMounted(() => {
  initStore();
  contentEl.value?.addEventListener("scroll", onScroll, { passive: true });
});
</script>

<template>
  <div class="aurora" aria-hidden="true">
    <div class="orb o1"></div>
    <div class="orb o2"></div>
    <div class="orb o3"></div>
  </div>

  <div class="shell">
    <!-- 顶部工具条：拖动窗口 + Windows 风格窗口按钮 -->
    <div class="titlebar" v-drag-region>
      <div class="tb-title">
        <svg viewBox="0 0 24 24" class="tb-logo">
          <polyline
            points="2,12 6,12 8,6 11,18 13,9 15,12 22,12"
            fill="none"
            stroke="currentColor"
            stroke-width="2.2"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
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
          <div class="logo-badge">
            <svg viewBox="0 0 24 24">
              <polyline
                points="2,12 6,12 8,6 11,18 13,9 15,12 22,12"
                fill="none"
                stroke="currentColor"
                stroke-width="2.2"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
          </div>
          <span class="brand-name">Pulse</span>
        </div>

        <nav class="nav">
          <div class="nav-ind" :style="{ top: `${navIdx * 40}px` }"></div>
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
                stroke-width="1.8"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
            {{ n.label }}
          </button>
        </nav>

        <div class="side-foot">
          <div class="theme-seg" role="group" aria-label="外观">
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

      <main ref="contentEl" class="content" :class="{ scrolled }">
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
/* ---------- macOS 设计令牌 ---------- */
:root {
  color-scheme: light;
  --bg: #f2f4f8;
  --bg-sidebar: rgba(240, 241, 246, 0.72);
  --bg-card: rgba(255, 255, 255, 0.74);
  --bg-inset: rgba(120, 120, 128, 0.1);
  --bg-hover: rgba(0, 0, 0, 0.045);
  --bg-active: rgba(0, 0, 0, 0.08);
  --separator: rgba(0, 0, 0, 0.08);
  --border-card: rgba(255, 255, 255, 0.65);
  --text-1: #1d1d1f;
  --text-2: #6e6e73;
  --text-3: #aeaeb2;
  --accent: #007aff;
  --accent-soft: rgba(0, 122, 255, 0.12);
  --green: #34c759;
  --orange: #ff9f0a;
  --red: #ff453a;
  --shadow-card: 0 1px 2px rgba(16, 24, 40, 0.04), 0 12px 32px rgba(16, 24, 40, 0.07);
  --shadow-card-hover: 0 2px 4px rgba(16, 24, 40, 0.05), 0 18px 44px rgba(16, 24, 40, 0.11);
  --seg-active-bg: #ffffff;
  --seg-active-shadow: 0 1px 3px rgba(0, 0, 0, 0.14);
  --w-bg: rgba(255, 255, 255, 0.96);
}
:root[data-theme="dark"] {
  color-scheme: dark;
  --bg: #0c0d12;
  --bg-sidebar: rgba(17, 18, 24, 0.66);
  --bg-card: rgba(28, 30, 38, 0.66);
  --bg-inset: rgba(120, 120, 128, 0.22);
  --bg-hover: rgba(255, 255, 255, 0.055);
  --bg-active: rgba(255, 255, 255, 0.09);
  --separator: rgba(255, 255, 255, 0.09);
  --border-card: rgba(255, 255, 255, 0.09);
  --text-1: #f5f5f7;
  --text-2: #98989d;
  --text-3: #636366;
  --accent: #0a84ff;
  --accent-soft: rgba(10, 132, 255, 0.2);
  --green: #30d158;
  --orange: #ff9f0a;
  --red: #ff453a;
  --shadow-card: 0 1px 2px rgba(0, 0, 0, 0.35), 0 14px 36px rgba(0, 0, 0, 0.35);
  --shadow-card-hover: 0 2px 4px rgba(0, 0, 0, 0.4), 0 20px 48px rgba(0, 0, 0, 0.45);
  --seg-active-bg: #5a5a5f;
  --seg-active-shadow: 0 1px 3px rgba(0, 0, 0, 0.45);
  --w-bg: rgba(17, 19, 27, 0.95);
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
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI Variable Text",
    "Segoe UI", "Microsoft YaHei UI", "Microsoft YaHei", sans-serif;
  font-size: 13px;
  overflow: hidden;
  -webkit-font-smoothing: antialiased;
  user-select: none;
  transition: background 0.3s ease, color 0.3s ease;
}
:root[data-theme="light"] body {
  background: linear-gradient(160deg, #edf1f8 0%, #f7f5f1 45%, #ebf3ef 100%);
}
:root[data-theme="dark"] body {
  background: radial-gradient(1100px 700px at 75% -10%, #131a2c 0%, #0c0d12 55%);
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
  width: 9px;
  height: 9px;
}
::-webkit-scrollbar-thumb {
  background: var(--bg-active);
  border-radius: 5px;
  border: 2px solid transparent;
  background-clip: padding-box;
}
::-webkit-scrollbar-track {
  background: transparent;
}

/* ---------- 极光背景 ---------- */
.aurora {
  position: fixed;
  inset: 0;
  overflow: hidden;
  z-index: 0;
  pointer-events: none;
}
.orb {
  position: absolute;
  border-radius: 50%;
  filter: blur(90px);
  opacity: 0.5;
}
:root[data-theme="light"] .orb {
  opacity: 0.4;
}
.orb.o1 {
  width: 460px;
  height: 460px;
  left: -130px;
  top: -150px;
  background: radial-gradient(circle, rgba(10, 132, 255, 0.55), transparent 65%);
  animation: drift1 22s ease-in-out infinite alternate;
}
.orb.o2 {
  width: 420px;
  height: 420px;
  right: -110px;
  top: 28%;
  background: radial-gradient(circle, rgba(191, 90, 242, 0.42), transparent 65%);
  animation: drift2 26s ease-in-out infinite alternate;
}
.orb.o3 {
  width: 380px;
  height: 380px;
  left: 34%;
  bottom: -170px;
  background: radial-gradient(circle, rgba(48, 209, 88, 0.38), transparent 65%);
  animation: drift3 30s ease-in-out infinite alternate;
}
@keyframes drift1 {
  to {
    transform: translate(70px, 46px) scale(1.16);
  }
}
@keyframes drift2 {
  to {
    transform: translate(-56px, 64px) scale(1.12);
  }
}
@keyframes drift3 {
  to {
    transform: translate(46px, -56px) scale(1.14);
  }
}

/* ---------- 通用控件 ---------- */
.seg {
  display: inline-flex;
  background: var(--bg-inset);
  border-radius: 9px;
  padding: 2px;
  gap: 2px;
}
.seg button {
  border: none;
  background: transparent;
  color: var(--text-2);
  font-size: 12px;
  font-family: inherit;
  padding: 4px 14px;
  border-radius: 7px;
  cursor: default;
  transition: color 0.15s;
}
.seg button.active {
  background: var(--seg-active-bg);
  color: var(--text-1);
  font-weight: 500;
  box-shadow: var(--seg-active-shadow);
}

.card {
  background: var(--bg-card);
  -webkit-backdrop-filter: blur(20px) saturate(1.35);
  backdrop-filter: blur(20px) saturate(1.35);
  border: 1px solid var(--border-card);
  border-radius: 16px;
  box-shadow: var(--shadow-card);
  padding: 16px 18px;
  min-width: 0;
  transition: transform 0.3s cubic-bezier(0.22, 1, 0.36, 1), box-shadow 0.3s ease,
    border-color 0.3s ease;
}
.card:hover {
  transform: translateY(-2px);
  box-shadow: var(--shadow-card-hover);
  border-color: color-mix(in srgb, var(--accent) 24%, var(--border-card));
}

.btn {
  background: var(--bg-card);
  border: 1px solid var(--separator);
  color: var(--text-1);
  border-radius: 7px;
  font-size: 11.5px;
  font-family: inherit;
  padding: 4px 12px;
  cursor: default;
  transition: background 0.15s, transform 0.1s;
}
.btn:hover {
  background: var(--bg-hover);
}
.btn:active {
  transform: scale(0.96);
}
.btn.danger {
  color: var(--red);
  border-color: color-mix(in srgb, var(--red) 45%, transparent);
}
.btn.danger:hover {
  background: color-mix(in srgb, var(--red) 12%, var(--bg-card));
}

/* 页面标题吸顶：静止时融入页面，滚动后才浮现玻璃工具条（全页统一）
   浮现状态由 .content.scrolled 驱动；负边距与 .content 的 padding 保持一致 */
.page-head {
  position: sticky;
  top: 0;
  z-index: 6;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin: -18px -22px 16px;
  padding: 13px 22px 12px;
  background: transparent;
  border-bottom: 1px solid transparent;
  transition: background 0.25s ease, border-color 0.25s ease, box-shadow 0.25s ease;
}
.content.scrolled .page-head {
  background: var(--bg-sidebar);
  -webkit-backdrop-filter: blur(20px) saturate(1.35);
  backdrop-filter: blur(20px) saturate(1.35);
  border-bottom-color: var(--separator);
  box-shadow: 0 6px 20px rgba(0, 0, 0, 0.06);
}
:root[data-theme="dark"] .content.scrolled .page-head {
  box-shadow: 0 6px 20px rgba(0, 0, 0, 0.3);
}
.page-head h1 {
  margin: 0;
  font-size: 18px;
  font-weight: 700;
  letter-spacing: 0.2px;
}
.page-head .sub {
  margin: 2px 0 0;
  font-size: 11.5px;
  color: var(--text-2);
}
.page-head-right {
  display: flex;
  align-items: center;
  gap: 12px;
}

/* 列表页统一分组头（进程/网络/启动项共用） */
.group-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 16px 10px;
}
.g-icon {
  width: 15px;
  height: 15px;
  color: var(--accent);
}
.g-title {
  font-size: 13px;
  font-weight: 700;
}
.g-count {
  font-size: 11px;
  font-weight: 600;
  color: var(--accent);
  background: var(--accent-soft);
  border-radius: 20px;
  padding: 1px 8px;
}
.g-sub {
  margin-left: auto;
  font-size: 11px;
  color: var(--text-2);
}

/* 页面切换过渡 */
.page-enter-active {
  transition: opacity 0.25s ease, transform 0.25s cubic-bezier(0.22, 1, 0.36, 1);
}
.page-leave-active {
  transition: opacity 0.12s ease;
}
.page-enter-from {
  opacity: 0;
  transform: translateY(10px);
}
.page-leave-to {
  opacity: 0;
}

/* 子元素入场编排：给容器加 .rise */
.rise > * {
  animation: rise 0.55s cubic-bezier(0.22, 1, 0.36, 1) backwards;
}
.rise > *:nth-child(2) {
  animation-delay: 50ms;
}
.rise > *:nth-child(3) {
  animation-delay: 100ms;
}
.rise > *:nth-child(4) {
  animation-delay: 150ms;
}
.rise > *:nth-child(5) {
  animation-delay: 200ms;
}
.rise > *:nth-child(6) {
  animation-delay: 250ms;
}
.rise > *:nth-child(7) {
  animation-delay: 300ms;
}
.rise > *:nth-child(n + 8) {
  animation-delay: 350ms;
}
@keyframes rise {
  from {
    opacity: 0;
    transform: translateY(16px);
  }
}

/* 大卡片组的玻璃质感（各页面复用） */
.group-card,
.table-card,
.panel {
  -webkit-backdrop-filter: blur(20px) saturate(1.35);
  backdrop-filter: blur(20px) saturate(1.35);
}
</style>

<style scoped>
.shell {
  position: relative;
  z-index: 1;
  display: flex;
  flex-direction: column;
  height: 100vh;
}

/* ---------- 顶部工具条（Windows 风格标题栏） ---------- */
.titlebar {
  flex: 0 0 36px;
  display: flex;
  align-items: stretch;
  background: var(--bg-sidebar);
  border-bottom: 1px solid var(--separator);
  transition: background 0.3s ease;
}
.tb-title {
  flex: 1;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 14px;
  font-size: 12px;
  color: var(--text-2);
  overflow: hidden;
  white-space: nowrap;
}
.tb-logo {
  width: 14px;
  height: 14px;
  color: var(--accent);
  flex: 0 0 auto;
}
.win-controls {
  display: flex;
  align-items: stretch;
}
.win-btn {
  width: 46px;
  border: none;
  background: transparent;
  color: var(--text-2);
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: default;
  padding: 0;
  transition: background 0.12s, color 0.12s;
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
  background: #e81123;
  color: #fff;
}

.body {
  flex: 1;
  display: flex;
  min-height: 0;
  position: relative;
}

/* ---------- 返回顶部 ---------- */
.to-top {
  position: absolute;
  right: 30px;
  bottom: 28px;
  z-index: 5;
  width: 38px;
  height: 38px;
  border-radius: 50%;
  border: 1px solid var(--border-card);
  background: var(--bg-card);
  -webkit-backdrop-filter: blur(16px) saturate(1.3);
  backdrop-filter: blur(16px) saturate(1.3);
  color: var(--text-2);
  display: flex;
  align-items: center;
  justify-content: center;
  box-shadow: var(--shadow-card);
  cursor: default;
  padding: 0;
  transition: transform 0.2s cubic-bezier(0.22, 1, 0.36, 1), background 0.2s, color 0.2s,
    box-shadow 0.2s;
}
.to-top:hover {
  color: var(--accent);
  transform: translateY(-2px);
  box-shadow: var(--shadow-card-hover);
}
.to-top:active {
  transform: scale(0.94);
}
.to-top svg {
  width: 15px;
  height: 15px;
}
.pop-enter-active {
  transition: opacity 0.25s ease, transform 0.25s cubic-bezier(0.22, 1, 0.36, 1);
}
.pop-leave-active {
  transition: opacity 0.15s ease;
}
.pop-enter-from,
.pop-leave-to {
  opacity: 0;
  transform: translateY(10px) scale(0.85);
}

/* ---------- 侧栏 ---------- */
.sidebar {
  flex: 0 0 212px;
  display: flex;
  flex-direction: column;
  background: var(--bg-sidebar);
  -webkit-backdrop-filter: blur(24px) saturate(1.3);
  backdrop-filter: blur(24px) saturate(1.3);
  border-right: 1px solid var(--separator);
  padding-top: 14px;
  transition: background 0.3s ease;
}
.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 4px 14px 16px;
}
.logo-badge {
  width: 30px;
  height: 30px;
  border-radius: 8.5px;
  background: linear-gradient(135deg, #0a84ff, #64d2ff);
  color: #fff;
  display: flex;
  align-items: center;
  justify-content: center;
  box-shadow: 0 2px 10px rgba(10, 132, 255, 0.45);
}
.logo-badge svg {
  width: 19px;
  height: 19px;
}
.logo-badge svg polyline {
  stroke-dasharray: 34;
  animation: ecg 2.8s linear infinite;
}
@keyframes ecg {
  0% {
    stroke-dashoffset: 68;
  }
  100% {
    stroke-dashoffset: 0;
  }
}
.brand-name {
  font-size: 16px;
  font-weight: 700;
  letter-spacing: 0.3px;
}

/* ---------- 导航（滑动指示条） ---------- */
.nav {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 0 10px;
}
.nav-ind {
  position: absolute;
  left: 10px;
  right: 10px;
  height: 36px;
  border-radius: 10px;
  background: var(--accent);
  box-shadow: 0 4px 16px color-mix(in srgb, var(--accent) 45%, transparent);
  transition: top 0.42s cubic-bezier(0.3, 1.25, 0.45, 1);
}
.nav-item {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  gap: 9px;
  height: 36px;
  border: none;
  background: transparent;
  color: var(--text-1);
  font-size: 13px;
  font-family: inherit;
  padding: 0 11px;
  border-radius: 10px;
  cursor: default;
  text-align: left;
  transition: color 0.2s;
}
.nav-item:hover:not(.active) {
  color: var(--accent);
}
.nav-item.active {
  color: #fff;
}
.nav-icon {
  width: 16px;
  height: 16px;
  flex: 0 0 auto;
}

/* ---------- 侧栏底部 ---------- */
.side-foot {
  margin-top: auto;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 12px 14px;
}
.theme-seg {
  display: inline-flex;
  background: var(--bg-inset);
  border-radius: 8px;
  padding: 2px;
  gap: 2px;
}
.theme-seg button {
  border: none;
  background: transparent;
  color: var(--text-2);
  width: 34px;
  height: 24px;
  border-radius: 6px;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: default;
  padding: 0;
}
.theme-seg button.active {
  background: var(--seg-active-bg);
  color: var(--text-1);
  box-shadow: var(--seg-active-shadow);
}
.seg-icon {
  width: 13px;
  height: 13px;
}
.ver {
  font-size: 10.5px;
  color: var(--text-3);
}

/* ---------- 内容区（滚动条局部化：外层不显示，滚动条只出现在卡片内部） ---------- */
.content {
  flex: 1;
  min-width: 0;
  overflow-y: auto;
  padding: 18px 22px 22px;
  scrollbar-width: none;
}
.content::-webkit-scrollbar {
  display: none;
}
</style>
