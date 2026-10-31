<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { StartupItem } from "../types";

const items = ref<StartupItem[]>([]);
const search = ref("");
const error = ref("");
const pending = ref<string | null>(null);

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
  if (source === "HKCU") return "当前用户";
  if (source === "HKLM") return "所有用户";
  if (source.startsWith("folder:用户")) return "启动文件夹（用户）";
  if (source.startsWith("folder:公共")) return "启动文件夹（公共）";
  return source;
}
</script>

<template>
  <div class="page rise">
    <div class="page-head">
      <div>
        <h1>启动项</h1>
        <p class="sub">与任务管理器「启动应用」状态同步</p>
      </div>
      <div class="page-head-right">
        <input v-model="search" class="search" type="text" placeholder="搜索启动项…" />
        <button class="btn" @click="refresh">刷新</button>
      </div>
    </div>

    <div v-if="error" class="error">{{ error }}</div>

    <div class="table-card">
      <div class="group-head">
        <svg viewBox="0 0 24 24" class="g-icon">
          <path d="M13 2 L4.5 13.5 h5.2 L8.6 22 L19.5 9.5 h-5.4 L15.4 2 Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" />
        </svg>
        <span class="g-title">自启动项</span>
        <span class="g-count">{{ items.length }}</span>
        <span class="g-sub">来自注册表与启动文件夹 · 开关即时生效</span>
      </div>
      <table>
        <thead>
          <tr>
            <th>名称</th>
            <th>命令 / 路径</th>
            <th>来源</th>
            <th class="op">开机启动</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="item in filtered" :key="item.id">
            <td class="name" :title="item.name">{{ item.name }}</td>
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
            <td colspan="4" class="none">没有启动项</td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>
</template>

<style scoped>
.search {
  width: 230px;
  background: var(--bg-inset);
  border: 1px solid transparent;
  border-radius: 8px;
  color: var(--text-1);
  font-size: 12.5px;
  font-family: inherit;
  padding: 6px 12px;
  outline: none;
  transition: all 0.15s;
}
.search::placeholder {
  color: var(--text-3);
}
.search:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
  background: var(--bg-card);
}
.error {
  background: color-mix(in srgb, var(--red) 12%, var(--bg-card));
  border: 1px solid color-mix(in srgb, var(--red) 30%, transparent);
  color: var(--red);
  border-radius: 10px;
  padding: 8px 14px;
  font-size: 12px;
  margin-bottom: 12px;
}
.table-card {
  background: var(--bg-card);
  border: 1px solid var(--border-card);
  border-radius: 14px;
  box-shadow: var(--shadow-card);
  overflow: auto;
  height: calc(100vh - 196px);
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}
thead th {
  position: sticky;
  top: 0;
  background: var(--bg-card);
  color: var(--text-2);
  font-weight: 500;
  font-size: 11.5px;
  text-align: left;
  padding: 11px 16px;
  border-bottom: 1px solid var(--separator);
  z-index: 1;
}
tbody td {
  padding: 9px 16px;
  border-bottom: 1px solid var(--separator);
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
td.cmd {
  color: var(--text-2);
  max-width: 460px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.src-badge {
  font-size: 10.5px;
  border-radius: 20px;
  padding: 2.5px 9px;
  background: var(--bg-inset);
  color: var(--text-2);
  white-space: nowrap;
}
.src-badge.r {
  color: var(--accent);
  background: var(--accent-soft);
}
.op,
th.op {
  text-align: right;
  white-space: nowrap;
  width: 100px;
}
.switch {
  width: 40px;
  height: 23px;
  border-radius: 12px;
  border: none;
  background: var(--bg-active);
  position: relative;
  cursor: default;
  transition: background 0.2s;
  padding: 0;
  vertical-align: middle;
}
.switch .knob {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 19px;
  height: 19px;
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 1px 3px rgba(0, 0, 0, 0.25);
  transition: left 0.2s cubic-bezier(0.3, 0.9, 0.4, 1.2);
}
.switch.on {
  background: var(--green);
}
.switch.on .knob {
  left: 19px;
}
.switch:disabled {
  opacity: 0.5;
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
