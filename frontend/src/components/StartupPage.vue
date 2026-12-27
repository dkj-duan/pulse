<script setup lang="ts">
import { computed, onMounted, reactive, ref, shallowRef } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { StartupItem } from "../types";
import { i18n, t } from "../i18n";
import Seg from "./Seg.vue";

function parseItem(item: StartupItem) {
  const sourceKey = item.source.split(":")[0].toLowerCase();
  const command = item.command.trim();
  const prefix = sourceKey === "folder" ? command :
    command.match(/^(?:"[^"]+"|.*?\.(?:exe|lnk)(?=\s|$))/i)?.[0] ?? "";
  return {
    ...item, sourceKey, prefix,
    path: prefix.replace(/^"|"$/g, ""),
    args: command.slice(prefix.length),
  };
}

const items = shallowRef<ReturnType<typeof parseItem>[]>([]);
const icons = reactive(new Map<string, string | null>());
const search = ref("");
const filter = ref("all");
const filters = computed(() => ["all", "hkcu", "hklm", "folder"].map(value => ({
  value, label: t("start.source." + value),
})));
const summary = computed(() => {
  const total = items.value.length;
  const enabled = items.value.filter(item => item.enabled).length;
  return t("start.summary", { total, enabled, disabled: total - enabled });
});
const rows = computed(() => {
  const q = search.value.trim().toLowerCase();
  return items.value.filter(item => (filter.value === "all" || item.sourceKey === filter.value)
    && (item.name.toLowerCase().includes(q) || item.command.toLowerCase().includes(q)));
});

const error = ref("");
const pending = ref("");
const loading = ref(false);
async function refresh() {
  if (loading.value) return;
  loading.value = true;
  error.value = "";
  try {
    const list = await invoke<StartupItem[]>("get_startup_items");
    items.value = list.map(parseItem);
    const paths = [...new Set(items.value.map(i => i.path).filter(p => p && !icons.has(p)))];
    if (paths.length) {
      void invoke<Record<string, string | null>>("get_icons", { paths }).then(result => {
        for (const [path, icon] of Object.entries(result)) icons.set(path, icon);
      }).catch(() => {}); // 提取失败时显示首字母
    }
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
  }
}
onMounted(refresh);

async function toggle(item: StartupItem) {
  if (!item.canToggle || pending.value) return;
  pending.value = item.id;
  try {
    await invoke("set_startup_enabled", {
      source: item.source, name: item.name, enabled: !item.enabled,
    });
    // HKCU 和 HKLM 同名项可能共用 StartupApproved 标志。
    await refresh();
  } catch (e) {
    error.value = String(e);
  } finally {
    pending.value = "";
  }
}

async function locate(path: string) {
  error.value = "";
  try {
    await invoke("open_file_location", { path });
  } catch (e) {
    error.value = String(e);
  }
}
</script>

<template>
  <div class="page rise">
    <header class="toolbar">
      <div>
        <h1>{{ t("start.title") }}</h1>
        <div class="t-sub mono">{{ summary }}</div>
      </div>
      <div class="t-right">
        <Seg v-model="filter" :options="filters" />
        <input v-model="search" class="search" type="search" :placeholder="t('start.searchPlaceholder')" />
        <button class="btn" :disabled="loading || !!pending" @click="refresh">{{ t("common.refresh") }}</button>
      </div>
    </header>

    <div class="page-body">
      <div v-if="error" class="err-banner" role="alert">
        {{ error }} <button class="btn" @click="error = ''">{{ t("common.close") }}</button>
      </div>
      <div class="card table-card">
        <table>
          <thead><tr>
            <th style="width: 25%">{{ t("common.name") }}</th>
            <th style="width: 102px">{{ i18n.locale === 'zh' ? '来源' : 'Source' }}</th>
            <th>{{ t("proc.inspector.cmd") }}</th>
            <th style="width: 145px">{{ t("svc.col.action") }}</th>
            <th style="width: 78px">{{ i18n.locale === 'zh' ? '启用' : 'Enabled' }}</th>
          </tr></thead>
          <TransitionGroup tag="tbody" name="row">
            <tr v-for="item in rows" :key="item.id" :aria-busy="pending === item.id">
              <td :title="item.name">
                <div class="app-name">
                  <img v-if="icons.get(item.path)" :src="icons.get(item.path) ?? ''" alt="" />
                  <span v-else class="initial">{{ item.name[0]?.toUpperCase() || "?" }}</span>
                  <span class="clip">{{ item.name }}</span>
                </div>
              </td>
              <td :title="item.source">
                <span class="badge" :class="{ accent: item.source === 'HKCU', orange: item.source === 'HKLM' }">
                  {{ item.sourceKey === "folder" ? t("start.source.folder") : item.source }}
                </span>
              </td>
              <td class="mono selectable command" :title="item.command">
                <strong>{{ item.prefix }}</strong>{{ item.args }}
              </td>
              <td>
                <button class="btn" :disabled="!item.path" :title="item.path" @click="locate(item.path)">
                  {{ t("common.openLocation") }}
                </button>
              </td>
              <td :title="!item.canToggle ? t('start.folderHint') : item.name">
                <button class="switch" :class="{ on: item.enabled }" role="switch" :aria-checked="item.enabled"
                  :aria-label="item.name" :disabled="!item.canToggle || !!pending || loading" @click="toggle(item)">
                  <span class="knob"></span>
                </button>
              </td>
            </tr>
          </TransitionGroup>
        </table>
        <div v-if="!rows.length" class="empty">{{ loading ? "…" : t("common.none") }}</div>
      </div>
      <p v-if="rows.some(item => !item.canToggle)" class="t-sub">{{ t("start.folderHint") }}</p>
    </div>
  </div>
</template>

<style scoped>
.toolbar { flex-wrap: wrap; gap: 8px; }
.toolbar .search { width: clamp(150px, 18vw, 245px); }
.table-card { padding: 0; overflow-x: hidden; overflow-y: auto; }
table { width: 100%; table-layout: fixed; border-spacing: 0; font-size: 12px; }
th, td { padding: 9px 12px; text-align: left; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; border-bottom: 1px solid var(--line); }
th { position: sticky; top: 0; z-index: 1; background: var(--bg-inset); color: var(--text-2); font-size: 11px; font-weight: 500; }
tbody tr:last-child td { border-bottom: none; }
tbody tr:hover { background: var(--bg-hover); }
.empty { padding: 36px; text-align: center; color: var(--text-3); }
.row-move, .row-enter-active, .row-leave-active { transition: transform var(--t-med) var(--ease), opacity var(--t-fast); }
.row-enter-from, .row-leave-to { opacity: 0; }
.row-leave-active { position: absolute; pointer-events: none; }
.table-card { max-height: calc(100vh - 175px); }
.app-name { display: flex; align-items: center; gap: 9px; font-weight: 500; }
.clip { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.initial, img { width: 21px; height: 21px; flex: none; }
.initial { display: grid; place-items: center; background: var(--accent-soft); color: var(--accent); border-radius: 5px; }
.command { font-size: 11.5px; color: var(--text-3); }
.command strong { color: var(--text-1); font-weight: 500; }
</style>
