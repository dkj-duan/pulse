<script setup lang="ts" generic="T extends string | number | boolean">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";

/** 通用分段控件：滑块 thumb 用 transform 滑到当前项（外观由 .seg 全局样式提供） */
const props = defineProps<{
  options: { value: T; label: string }[];
  modelValue: T;
}>();
const emit = defineEmits<{ (e: "update:modelValue", v: T): void }>();

const root = ref<HTMLElement | null>(null);
/* thumb 首次定位前不显示，避免从 (0,0) 飞入；后续切换由 transform 过渡接管 */
const ready = ref(false);
const x = ref(0);
const w = ref(0);
let ro: ResizeObserver | null = null;

function place(): void {
  const el = root.value?.querySelector<HTMLElement>(".seg button.active");
  if (!el) return;
  x.value = el.offsetLeft;
  w.value = el.offsetWidth;
  ready.value = true;
}

watch(
  () => [props.modelValue, props.options] as const,
  () => nextTick(place)
);
onMounted(() => {
  place();
  ro = new ResizeObserver(place);
  if (root.value) ro.observe(root.value);
});
onBeforeUnmount(() => ro?.disconnect());
</script>

<template>
  <div ref="root" class="seg">
    <span
      v-show="ready"
      class="seg-thumb"
      :style="{ width: `${w}px`, transform: `translateX(${x}px)` }"
      aria-hidden="true"
    ></span>
    <button
      v-for="o in options"
      :key="String(o.value)"
      :class="{ active: modelValue === o.value }"
      @click="emit('update:modelValue', o.value)"
    >
      {{ o.label }}
    </button>
  </div>
</template>
