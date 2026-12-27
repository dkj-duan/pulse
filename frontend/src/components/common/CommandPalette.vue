<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import type { ConnInfo, PageId, ProcInfo, ProfileId, WidgetMode } from "../../types";
import {
  applyProfile,
  closeCommandPalette,
  drillToProcess,
  goPage,
  latest,
  navState,
  PROFILES,
  pushToast,
  settingsState,
  updateSettings,
} from "../../store";
import { fmtBytes, parsePort } from "../../utils";
import DangerDialog from "./DangerDialog.vue";
import { t } from "../../i18n";

interface CmdItem {
  id: string;
  group: string;
  title: string;
  sub?: string;
  badge?: string;
  danger?: boolean;
  action: () => void | Promise<void>;
}

const inputEl = ref<HTMLInputElement | null>(null);
const query = ref("");
const activeIdx = ref(0);
const listEl = ref<HTMLElement>();
const pending = shallowRef<CmdItem>();
const executing = ref(false);
async function confirmAction() {
  if (!pending.value || executing.value) return;
  executing.value = true;
  try {
    await pending.value.action();
  } finally {
    executing.value = false;
    pending.value = undefined;
  }
}
const procs = shallowRef<ProcInfo[]>([]);
const conns = shallowRef<ConnInfo[]>([]);
const loading = ref(false);

async function fetchSnapshot(): Promise<void> {
  loading.value = true;
  try {
    const [p, c] = await Promise.all([
      invoke<ProcInfo[]>("get_processes", { sortBy: "cpu", desc: true }),
      invoke<ConnInfo[]>("get_netstat_connections"),
    ]);
    if (!navState.cmdOpen) return;
    procs.value = p;
    conns.value = c;
  } catch {
    // ignore
  } finally {
    loading.value = false;
  }
}

watch(
  () => navState.cmdOpen,
  (open) => {
    if (open) {
      query.value = "";
      activeIdx.value = 0;
      void fetchSnapshot();
      nextTick(() => inputEl.value?.focus());
    } else {
      procs.value = [];
      conns.value = [];
    }
  }
);

const procMap = computed(() => {
  const m = new Map<number, ProcInfo>();
  for (const p of procs.value) m.set(p.pid, p);
  return m;
});

const items = computed<CmdItem[]>(() => {
  const raw = query.value.trim();
  const q = raw.toLowerCase();
  const out: CmdItem[] = [];

  // 1) 端口反查模式：:3000 或 port 3000
  const portMatch = raw.match(/^(?::|port\s+)(\d{1,5})$/i);
  if (portMatch) {
    const port = Number(portMatch[1]);
    const hits = conns.value.filter(
      (c) => parsePort(c.local) === port || parsePort(c.remote) === port
    );
    const seen = new Set<string>();
    for (const c of hits) {
      const k = `${c.pid}-${c.protocol}-${c.local}`;
      if (seen.has(k)) continue;
      seen.add(k);
      const p = procMap.value.get(c.pid);
      const pname = p?.display || p?.name || `PID ${c.pid}`;
      out.push({
        id: `port-inspect-${k}`,
        group: t("cmd.group.port"),
        title: `${pname}  (PID ${c.pid})`,
        sub: `${c.protocol} ${c.local} → ${c.remote} · ${c.state}`,
        badge: t("common.inspect"),
        action: () => {
          closeCommandPalette();
          drillToProcess({ pid: c.pid, search: `:${port}` });
        },
      });
      out.push({
        id: `port-kill-${k}`,
        group: t("cmd.group.port"),
        title: `${t("common.kill")} ${pname} (PID ${c.pid})`,
        sub: `:${port} · ${c.protocol} ${c.state}`,
        badge: t("common.kill"),
        danger: true,
        action: async () => {
          try {
            await invoke("kill_process", { pid: c.pid });
            pushToast(`${t("common.kill")} · ${pname}`, { kind: "success", detail: `PID ${c.pid} :${port}` });
          } catch (e) {
            pushToast(String(e), { kind: "error" });
          }
          closeCommandPalette();
        },
      });
    }
    return out;
  }

  // 2) 匹配进程（最多 6 条）
  if (q.length > 0) {
    const matchedProcs = procs.value
      .filter(
        (p) =>
          p.name.toLowerCase().includes(q) ||
          (p.display && p.display.toLowerCase().includes(q)) ||
          String(p.pid) === q
      )
      .slice(0, 6);
    for (const p of matchedProcs) {
      out.push({
        id: `proc-${p.pid}`,
        group: t("cmd.group.process"),
        title: p.display ? `${p.display} (${p.name})` : p.name,
        sub: `PID ${p.pid} · CPU ${p.cpu.toFixed(1)}% · ${fmtBytes(p.mem)}`,
        badge: t("common.inspect"),
        action: () => {
          closeCommandPalette();
          drillToProcess({ pid: p.pid });
        },
      });
    }
  }

  // 3) 情景模式
  for (const prof of PROFILES) {
    const label = t(prof.labelKey);
    const desc = t(prof.descKey);
    if (!q || label.toLowerCase().includes(q) || prof.id.includes(q) || desc.toLowerCase().includes(q)) {
      out.push({
        id: `prof-${prof.id}`,
        group: t("cmd.group.profile"),
        title: `${t("profile.title")}: ${label}`,
        sub: desc,
        badge: settingsState.data.activeProfile === prof.id ? "ACTIVE" : undefined,
        action: async () => {
          await applyProfile(prof.id as ProfileId).catch(() => {});
          closeCommandPalette();
        },
      });
    }
  }

  // 4) 快捷动作
  const actions: CmdItem[] = [
    {
      id: "act-widget-toggle",
      group: t("cmd.group.actions"),
      title: t("cmd.toggleWidget"),
      badge: "Ctrl+Alt+W",
      action: async () => {
        const vis = await invoke<boolean>("is_widget_visible").catch(() => false);
        await invoke("set_widget_visible", { visible: !vis }).catch(() => {});
        closeCommandPalette();
      },
    },
    ...(
      [
        ["card", "cmd.widgetCard"],
        ["pill", "cmd.widgetPill"],
        ["bar", "cmd.widgetBar"],
        ["ring", "cmd.widgetRing"],
      ] as [WidgetMode, string][]
    ).map(([mode, key]) => ({
      id: `act-wmode-${mode}`,
      group: t("cmd.group.actions"),
      title: t(key),
      badge: settingsState.data.widget.mode === mode ? "ACTIVE" : undefined,
      action: async () => {
        await updateSettings({ widget: { mode } }).catch(() => {});
        await invoke("set_widget_visible", { visible: true }).catch(() => {});
        closeCommandPalette();
      },
    })),
    {
      id: "act-export-html",
      group: t("cmd.group.actions"),
      title: t("cmd.exportHtml"),
      badge: "HTML",
      action: async () => {
        closeCommandPalette();
        try {
          const path = await save({
            defaultPath: `pulse-report-${new Date().toISOString().slice(0, 10)}.html`,
            filters: [{ name: "HTML", extensions: ["html"] }],
          });
          if (!path) return;
          await invoke("export_diagnostic_report", { path, format: "html" });
          pushToast(t("hist.reportSaved"), { kind: "success", detail: path });
        } catch (e) {
          pushToast(String(e), { kind: "error" });
        }
      },
    },
    {
      id: "act-export-md",
      group: t("cmd.group.actions"),
      title: t("cmd.exportMd"),
      badge: "MD",
      action: async () => {
        closeCommandPalette();
        try {
          const path = await save({
            defaultPath: `pulse-report-${new Date().toISOString().slice(0, 10)}.md`,
            filters: [{ name: "Markdown", extensions: ["md"] }],
          });
          if (!path) return;
          await invoke("export_diagnostic_report", { path, format: "md" });
          pushToast(t("hist.reportSaved"), { kind: "success", detail: path });
        } catch (e) {
          pushToast(String(e), { kind: "error" });
        }
      },
    },
    ...((latest.value?.gpus ?? []).length > 1
      ? (latest.value?.gpus ?? []).map((g, idx) => ({
          id: `act-gpu-${idx}`,
          group: t("cmd.group.actions"),
          title: `${t("ov.gpuSwitch")}: ${g.name}`,
          badge: settingsState.data.selectedGpuIndex === idx ? "ACTIVE" : g.source.toUpperCase(),
          action: async () => {
            await updateSettings({ selectedGpuIndex: idx }).catch(() => {});
            pushToast(`${t("ov.gpuSwitch")}: ${g.name}`, { kind: "success" });
            closeCommandPalette();
          },
        }))
      : []),
    {
      id: "act-theme-dark",
      group: t("cmd.group.actions"),
      title: t("cmd.themeDark"),
      action: async () => {
        await updateSettings({ themeMode: "dark" }).catch(() => {});
        closeCommandPalette();
      },
    },
    {
      id: "act-theme-light",
      group: t("cmd.group.actions"),
      title: t("cmd.themeLight"),
      action: async () => {
        await updateSettings({ themeMode: "light" }).catch(() => {});
        closeCommandPalette();
      },
    },
    {
      id: "act-theme-auto",
      group: t("cmd.group.actions"),
      title: t("cmd.themeAuto"),
      action: async () => {
        await updateSettings({ themeMode: "auto" }).catch(() => {});
        closeCommandPalette();
      },
    },
  ];

  for (const a of actions) {
    if (!q || a.title.toLowerCase().includes(q) || a.id.includes(q)) {
      out.push(a);
    }
  }

  // 5) 页面跳转
  const pages: PageId[] = [
    "overview",
    "process",
    "services",
    "netstat",
    "startup",
    "history",
    "settings",
  ];
  for (const p of pages) {
    const label = t(`nav.${p}`);
    if (!q || label.toLowerCase().includes(q) || p.includes(q)) {
      out.push({
        id: `nav-${p}`,
        group: t("cmd.group.nav"),
        title: label,
        badge: navState.page === p ? "CURRENT" : undefined,
        action: () => {
          goPage(p);
          closeCommandPalette();
        },
      });
    }
  }

  return out;
});

watch(query, () => {
  activeIdx.value = 0;
  listEl.value?.scrollTo(0, 0);
}, { flush: "post" });
// 快照刷新不应打断键盘导航，保持仍然存在的选项。
watch(items, (next, prev) => {
  const id = prev[activeIdx.value]?.id;
  activeIdx.value = Math.max(0, next.findIndex(item => item.id === id));
});

function runItem(item: CmdItem): void {
  if (item.danger) pending.value = item;
  else void item.action();
}

function moveSelection(step: number) {
  const count = items.value.length;
  if (!count) return;
  activeIdx.value = (activeIdx.value + step + count) % count;
  nextTick(() => listEl.value?.querySelector(".active")?.scrollIntoView({ block: "nearest" }));
}

function onKeydown(e: KeyboardEvent): void {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    navState.cmdOpen = !navState.cmdOpen;
    return;
  }
  if (!navState.cmdOpen) return;
  if (e.key === "Escape") {
    e.preventDefault();
    closeCommandPalette();
  } else if (e.key === "ArrowDown") {
    e.preventDefault();
    moveSelection(1);
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    moveSelection(-1);
  } else if (e.key === "Enter") {
    e.preventDefault();
    const hit = items.value[activeIdx.value];
    if (hit) runItem(hit);
  }
}

onMounted(() => window.addEventListener("keydown", onKeydown));
onBeforeUnmount(() => window.removeEventListener("keydown", onKeydown));
</script>

<template>
  <Teleport to="body">
    <Transition name="cmd-fade">
      <div
        v-if="navState.cmdOpen"
        class="cmd-backdrop"
        @mousedown.self="closeCommandPalette"
      >
        <div class="cmd-modal" role="dialog" aria-modal="true">
          <div class="cmd-head">
            <svg viewBox="0 0 24 24" class="cmd-search-icon">
              <circle cx="11" cy="11" r="7" fill="none" stroke="currentColor" stroke-width="1.8" />
              <path d="M16.5 16.5 L21 21" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
            </svg>
            <input
              ref="inputEl"
              v-model="query"
              class="cmd-input"
              :placeholder="t('cmd.placeholder')"
              spellcheck="false"
            />
            <span v-if="loading" class="cmd-loading mono">SYNC</span>
            <kbd class="kbd">ESC</kbd>
          </div>

          <div ref="listEl" class="cmd-list">
            <div v-if="items.length === 0" class="cmd-empty">
              {{ t("cmd.empty") }}
            </div>
            <template v-for="(it, idx) in items" :key="it.id">
              <div
                v-if="idx === 0 || items[idx - 1].group !== it.group"
                class="cmd-group"
              >
                {{ it.group }}
              </div>
              <button
                type="button"
                class="cmd-row"
                :class="{ active: idx === activeIdx, danger: it.danger }"
                @pointermove="activeIdx = idx"
                @click="runItem(it)"
              >
                <div class="cmd-row-main">
                  <div class="cmd-row-title">{{ it.title }}</div>
                  <div v-if="it.sub" class="cmd-row-sub mono">{{ it.sub }}</div>
                </div>
                <span v-if="it.badge" class="cmd-badge mono" :class="{ danger: it.danger }">
                  {{ it.badge }}
                </span>
                <kbd class="kbd enter" aria-hidden="true">↵</kbd>
              </button>
            </template>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
  <DangerDialog v-if="pending" :title="pending.title" :confirm-label="t('common.killConfirm')" :busy="executing"
    @cancel="pending = undefined" @confirm="confirmAction">{{ pending.sub }}</DangerDialog>
</template>

<style scoped>
.cmd-backdrop {
  position: fixed;
  inset: 0;
  z-index: 60;
  background: color-mix(in srgb, var(--bg) 68%, transparent);
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding-top: 11vh;
}
.cmd-modal {
  width: min(580px, calc(100vw - 32px));
  max-height: 70vh;
  background: var(--bg-elevated);
  border: 1px solid var(--line-strong);
  border-radius: 10px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  box-shadow: 0 14px 38px color-mix(in srgb, var(--text-1) 12%, transparent);
}
.cmd-head {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 11px 14px;
  border-bottom: 1px solid var(--line);
}
.cmd-search-icon {
  width: 16px;
  height: 16px;
  color: var(--text-3);
  flex: 0 0 auto;
}
.cmd-input {
  flex: 1;
  border: none;
  background: transparent;
  color: var(--text-1);
  font-size: 13.5px;
  font-family: inherit;
  min-width: 0;
}
.cmd-input::placeholder {
  color: var(--text-3);
}
.cmd-loading {
  font-size: 10px;
  color: var(--accent);
  letter-spacing: 0.6px;
}
.cmd-list {
  overflow-y: auto;
  padding: 6px;
  max-height: 420px;
}
.cmd-group {
  font-size: 10.5px;
  font-weight: 600;
  color: var(--text-3);
  padding: 12px 10px 6px;
  letter-spacing: 0.4px;
}
.cmd-row {
  width: 100%;
  border: none;
  background: transparent;
  color: var(--text-1);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 7px 10px;
  border-radius: 6px;
  text-align: left;
  font-family: inherit;
  position: relative;
  isolation: isolate;
}
.cmd-row::before {
  content: "";
  position: absolute;
  inset: 0;
  z-index: -1;
  border-radius: var(--radius-ctrl);
  background: var(--accent-soft);
  opacity: 0;
  transition: opacity var(--t-fast) var(--ease);
}
.cmd-row.active::before { opacity: 1; }
.cmd-row-main { transition: transform var(--t-fast) var(--ease); }
.cmd-row.active .cmd-row-main { transform: translateX(3px); }
.kbd { display: inline-grid; place-items: center; width: 32px; height: 20px; }
.enter { opacity: 0; transition: opacity var(--t-fast) var(--ease); }
.active .enter { opacity: 1; }
.cmd-group:first-child { padding-top: 5px; }
.cmd-list { scroll-padding-block: 6px; }

.cmd-row.danger .cmd-row-title {
  color: var(--red);
}
.cmd-row-main {
  min-width: 0;
  flex: 1;
}
.cmd-row-title {
  font-size: 12.5px;
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.cmd-row-sub {
  font-size: 11px;
  color: var(--text-3);
  margin-top: 2px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.cmd-badge {
  font-size: 10px;
  padding: 2px 6px;
  border-radius: 4px;
  border: 1px solid var(--line-strong);
  color: var(--text-2);
  flex: 0 0 auto;
}
.cmd-badge.danger {
  color: var(--red);
  border-color: color-mix(in srgb, var(--red) 45%, transparent);
}
.cmd-empty {
  padding: 28px 16px;
  text-align: center;
  color: var(--text-3);
  font-size: 12.5px;
}
.cmd-fade-enter-active,
.cmd-fade-leave-active {
  transition: opacity var(--t-fast) var(--ease);
}
.cmd-fade-enter-from,
.cmd-fade-leave-to {
  opacity: 0;
}
.cmd-modal { transition: transform var(--t-page) var(--ease); }
.cmd-fade-enter-from .cmd-modal, .cmd-fade-leave-to .cmd-modal { transform: translateY(-6px) scale(.985); }
</style>
