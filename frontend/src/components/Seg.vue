<script setup lang="ts" generic="T extends string | number">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";

const props = defineProps<{
  modelValue: T;
  options: { value: T; label: string; swatch?: string }[];
}>();
const emit = defineEmits<{ (e: "update:modelValue", v: T): void }>();

const wrapEl = ref<HTMLElement>();
const thumb = ref({ left: 0, width: 0, show: false });
let ro: ResizeObserver | null = null;

function measure(): void {
  const wrap = wrapEl.value;
  if (!wrap) return;
  const idx = props.options.findIndex((o) => o.value === props.modelValue);
  const btn = wrap.querySelectorAll<HTMLButtonElement>("button")[idx];
  if (!btn) {
    thumb.value.show = false;
    return;
  }
  thumb.value = { left: btn.offsetLeft, width: btn.offsetWidth, show: true };
}

onMounted(() => {
  nextTick(measure);
  if (wrapEl.value) {
    ro = new ResizeObserver(measure);
    ro.observe(wrapEl.value);
  }
});
onBeforeUnmount(() => ro?.disconnect());
watch(() => [props.modelValue, props.options], measure, { flush: "post" });
</script>

<template>
  <div ref="wrapEl" class="seg" role="group">
    <span
      v-show="thumb.show"
      class="seg-thumb"
      :style="{ transform: `translateX(${thumb.left}px)`, width: `${thumb.width}px` }"
      aria-hidden="true"
    ></span>
    <button
      v-for="o in options"
      :key="String(o.value)"
      type="button"
      :class="{ active: modelValue === o.value }"
      :aria-pressed="modelValue === o.value"
      @click="emit('update:modelValue', o.value)"
    >
      <i v-if="o.swatch" aria-hidden="true" class="swatch" :style="{ background: o.swatch }" />{{ o.label }}
    </button>
  </div>
</template>

<style scoped>
.swatch {
  display: inline-block;
  width: 10px;
  height: 10px;
  margin-right: 5px;
  vertical-align: -1px;
  border: 1px solid var(--line-strong);
  border-radius: 50%;
}
</style>
