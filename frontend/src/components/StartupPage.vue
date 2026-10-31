<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { StartupItem } from "../types";
import { t } from "../i18n";

const items = ref<StartupItem[]>([]);
const search = ref("");
const error = ref("");
const pending = ref<string | null>(null);

/* ---------------- 应用图标：从启动命令解析 exe 路径，批量取图标 ---------------- */

const iconCache = reactive(new Map<string, string | null>());

/** 带引号取引号内路径；否则取到第一个 .exe/.lnk 结尾的前缀（无引号路径含空格的场景） */
function exePathOf(command: string): string | null {
  const c = command.trim();
  if (c.startsWith('"')) {
    const end = c.indexOf('"', 1);
    if (end > 1) return c.slice(1, end);
  }
  const m = c.match(/^.*?\.(?:exe|lnk)/i);
  return m ? m[0] : null;
}

function iconOf(item: StartupItem): string | null {
  const p = exePathOf(item.command);
  return p ? (iconCache.get(p) ?? null) : null;
}

watch(items, async (list) => {
  const missing: string[] = [];
  for (const it of list) {
    const p = exePathOf(it.command);
    if (p && !iconCache.has(p) && !missing.includes(p)) missing.push(p);
  }
  if (missing.length === 0) return;
  for (const m of missing) iconCache.set(m, null);
  try {
    const res = await invoke<Record<string, string | null>>("get_icons", { paths: missing });
    for (const [k, v] of Object.entries(res)) iconCache.set(k, v ?? null);
  } catch {
    for (const m of missing) iconCache.set(m, null);
  }
});

async function refresh(): Promise<void> {
  try {
    items.value = await invoke<StartupItem[]>("get_startup_items");
    error.value = "";
  } catch (e) {
    error.value = String(e);
  }
}

onMounted(refresh);

async function toggle(item: StartupItem): Promise<void> {
  if (!item.canToggle) return;
  const next = !item.enabled;
  pending.value = item.id;
  try {
    await invoke("set_startup_enabled", {
      source: item.source,
      name: item.name,
      enabled: next,
    });
    item.enabled = next;
    error.value = "";
  } catch (e) {
    error.value = String(e);
  } finally {
    pending.value = null;
  }
}

const filtered = computed(() => {
  const q = search.value.trim().toLowerCase();
  if (!q) return items.value;
  return items.value.filter(
    (i) => i.name.toLowerCase().includes(q) || i.command.toLowerCase().includes(q)
  );
});

function sourceLabel(source: string): string {
  if (source === "HKCU") return t("startup.src.hkcu");
  if (source === "HKLM") return t("startup.src.hklm");
  if (source.startsWith("folder:用户")) return t("startup.src.folderUser");
  if (source.startsWith("folder:公共")) return t("startup.src.folderCommon");
  return source;
}
</script>

<template>
  <div class="page rise">
    <header class="toolbar">
      <h1>{{ t("startup.title") }}</h1>
      <span class="t-sub">{{ t("startup.sub") }}</span>
      <div class="t-right">
        <input v-model="search" class="search" type="text" :placeholder="t('startup.search')" />
        <button class="btn" @click="refresh">{{ t("common.refresh") }}</button>
      </div>
    </header>

    <div class="page-body table-page">
    <div v-if="error" class="error">{{ error }}</div>

    <div class="table-card">
      <div class="group-head">
        <svg viewBox="0 0 24 24" class="g-icon">
          <path d="M13 2 L4.5 13.5 h5.2 L8.6 22 L19.5 9.5 h-5.4 L15.4 2 Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" />
        </svg>
        <span class="g-title">{{ t("startup.group") }}</span>
        <span class="g-count mono">{{ items.length }}</span>
        <span class="g-sub">{{ t("startup.instant") }}</span>
      </div>
      <table>
        <thead>
          <tr>
            <th>{{ t("startup.col.name") }}</th>
            <th>{{ t("startup.col.cmd") }}</th>
            <th>{{ t("startup.col.src") }}</th>
            <th class="op">{{ t("startup.col.toggle") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="item in filtered" :key="item.id">
            <td class="name" :title="item.name">
              <img
                v-if="iconOf(item)"
                class="s-icon"
                :src="iconOf(item) ?? ''"
                alt=""
                draggable="false"
              />
              <span v-else class="s-icon placeholder">{{ (item.name[0] ?? "?").toUpperCase() }}</span>
              {{ item.name }}
            </td>
            <td class="cmd" :title="item.command">{{ item.command }}</td>
            <td>
              <span class="src-badge" :class="item.source.startsWith('folder') ? 'f' : 'r'">
                {{ sourceLabel(item.source) }}
              </span>
            </td>
            <td class="op">
              <button
                v-if="item.canToggle"
                class="switch"
                :class="{ on: item.enabled }"
                :disabled="pending === item.id"
                @click="toggle(item)"
              >
                <span class="knob"></span>
              </button>
              <span v-else class="ro">—</span>
            </td>
          </tr>
          <tr v-if="filtered.length === 0">
            <td colspan="4" class="none">{{ t("startup.none") }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    </div>
  </div>
</template>

<style scoped>
.error {
  background: color-mix(in srgb, var(--red) 10%, var(--bg-panel));
  border: 1px solid color-mix(in srgb, var(--red) 35%, var(--line));
  color: var(--red);
  border-radius: 6px;
  padding: 7px 12px;
  font-size: 12px;
  margin-bottom: 10px;
}
/* 表格页：flex 列撑满剩余高度，滚动只发生在表格卡内部 */
.page {
  height: 100%;
  display: flex;
  flex-direction: column;
}
.table-page {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.table-card {
  flex: 1 1 auto;
  min-height: 0;
  background: var(--bg-panel);
  border: 1px solid var(--line);
  border-radius: 8px;
  overflow: auto;
}
.group-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--line);
}
.g-icon {
  width: 14px;
  height: 14px;
  color: var(--text-3);
}
.g-title {
  font-size: 12.5px;
  font-weight: 600;
}
.g-count {
  font-size: 11px;
  color: var(--text-3);
}
.g-sub {
  margin-left: auto;
  font-size: 11px;
  color: var(--text-3);
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}
thead th {
  position: sticky;
  top: 0;
  background: var(--bg-inset);
  color: var(--text-3);
  font-weight: 600;
  font-size: 10.5px;
  letter-spacing: 0.6px;
  text-align: left;
  padding: 6px 12px;
  border-bottom: 1px solid var(--line);
  z-index: 1;
}
tbody td {
  padding: 6px 12px;
  border-bottom: 1px solid var(--line);
  color: var(--text-1);
}
tbody tr:last-child td {
  border-bottom: none;
}
tbody tr:hover {
  background: var(--bg-hover);
}
td.name {
  font-weight: 500;
  max-width: 240px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.s-icon {
  display: inline-block;
  width: 15px;
  height: 15px;
  border-radius: 3px;
  object-fit: contain;
  vertical-align: -2.5px;
  margin-right: 8px;
}
.s-icon.placeholder {
  text-align: center;
  background: var(--bg-inset);
  color: var(--text-2);
  font-size: 8.5px;
  font-weight: 600;
  line-height: 15px;
}
td.cmd {
  color: var(--text-2);
  font-family: var(--font-mono);
  font-size: 11px;
  max-width: 460px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.src-badge {
  font-family: var(--font-mono);
  font-size: 10px;
  border-radius: 3px;
  padding: 1.5px 7px;
  background: var(--bg-inset);
  color: var(--text-2);
  border: 1px solid var(--line);
  white-space: nowrap;
}
.src-badge.r {
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 35%, var(--line));
}
.op,
th.op {
  text-align: right;
  white-space: nowrap;
  width: 100px;
}
.ro {
  color: var(--text-3);
}
.none {
  text-align: center;
  color: var(--text-3);
  padding: 44px 0 !important;
}
</style>
