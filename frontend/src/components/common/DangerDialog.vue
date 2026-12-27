<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { t } from "../../i18n";

defineProps<{ title: string; confirmLabel: string; busy?: boolean }>();
const emit = defineEmits<{ cancel: []; confirm: [] }>();
const dialog = ref<HTMLDialogElement>();
onMounted(() => dialog.value?.showModal());
onBeforeUnmount(() => dialog.value?.close());
</script>

<template>
  <Teleport to="body">
    <dialog ref="dialog" class="card" :aria-label="title" @keydown.stop @cancel.prevent="!busy && emit('cancel')">
      <h2>{{ title }}</h2>
      <div v-if="$slots.default" class="detail"><slot /></div>
      <footer>
        <button type="button" class="btn" autofocus :disabled="busy" @click="emit('cancel')">{{ t("common.cancel") }}</button>
        <button type="button" class="btn danger" :disabled="busy" @click="emit('confirm')">{{ busy ? "…" : confirmLabel }}</button>
      </footer>
    </dialog>
  </Teleport>
</template>

<style scoped>
dialog {
  width: min(390px, 80vw);
  padding: 20px;
  background: var(--bg-elevated);
  color: var(--text-1);
  overflow-wrap: anywhere;
  animation: confirm-in var(--t-page) var(--ease);
}
dialog::backdrop { background: color-mix(in srgb, var(--bg) 68%, transparent); }
h2 { margin: 0; font-size: var(--title-card); font-weight: 600; }
.detail { color: var(--text-2); margin-top: 9px; line-height: 1.55; font-size: 12px; }
footer { display: flex; justify-content: flex-end; gap: 8px; margin-top: 20px; }
.btn { min-width: 72px; }
@keyframes confirm-in { from { opacity: 0; transform: translateY(5px) scale(.98); } }
</style>
