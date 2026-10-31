<script setup lang="ts">
import * as echarts from "echarts";
import { onBeforeUnmount, onMounted, ref, watch } from "vue";

const props = defineProps<{
  option: Record<string, unknown>;
  height?: string;
}>();

const el = ref<HTMLDivElement>();
let chart: echarts.ECharts | null = null;
let ro: ResizeObserver | null = null;

onMounted(() => {
  if (!el.value) return;
  chart = echarts.init(el.value);
  chart.setOption(props.option as echarts.EChartsOption, true);
  ro = new ResizeObserver(() => chart?.resize());
  ro.observe(el.value);
});

watch(
  () => props.option,
  (o) => chart?.setOption(o as echarts.EChartsOption, true),
  { deep: true }
);

onBeforeUnmount(() => {
  ro?.disconnect();
  chart?.dispose();
  chart = null;
});
</script>

<template>
  <div ref="el" class="line-chart" :style="{ height: height ?? '100%' }"></div>
</template>

<style scoped>
.line-chart {
  width: 100%;
  min-height: 0;
}
</style>
