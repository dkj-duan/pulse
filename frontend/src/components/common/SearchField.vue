<script setup lang="ts">
defineProps<{ placeholder: string }>();
const query = defineModel<string>({ required: true });
</script>

<template>
  <label class="search-field">
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
      <circle cx="10" cy="10" r="7" /><path d="m15 15 6 6" />
    </svg>
    <input v-model="query" class="search" type="search" :placeholder="placeholder" :aria-label="placeholder" />
  </label>
</template>

<style scoped>
.search-field { position: relative; width: clamp(226px, 23vw, 340px); min-width: 0; }
svg { position: absolute; left: 9px; top: 7px; width: 14px; color: var(--text-3); pointer-events: none; }
input { width: 100%; padding-left: 29px; }
</style>
