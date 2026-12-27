<script setup lang="ts">
import { computed } from "vue";

const props = withDefaults(
  defineProps<{
    values: number[];
    max?: number | null;
    width?: number;
    height?: number;
    color?: string;
    fill?: boolean;
  }>(),
  {
    max: 100,
    width: 84,
    height: 22,
    color: "var(--accent)",
    fill: true,
  }
);

const geom = computed(() => {
  const vals = props.values;
  const W = props.width;
  const H = props.height;
  if (vals.length < 2) return { line: "", area: "" };
  const top = props.max != null ? props.max : Math.max(1, ...vals);
  const stepX = W / (vals.length - 1);
  const pts: string[] = [];
  for (let i = 0; i < vals.length; i++) {
    const v = Math.max(0, Math.min(top, vals[i]));
    const x = (i * stepX).toFixed(1);
    const y = (H - 2 - (v / top) * (H - 4)).toFixed(1);
    pts.push(`${x},${y}`);
  }
  const line = pts.join(" ");
  const area = `0,${H} ${line} ${W},${H}`;
  return { line, area };
});
</script>

<template>
  <svg
    :width="width"
    :height="height"
    :viewBox="`0 0 ${width} ${height}`"
    class="spark"
    aria-hidden="true"
  >
    <polygon
      v-if="fill && geom.area"
      :points="geom.area"
      :fill="color"
      fill-opacity="0.14"
    />
    <polyline
      v-if="geom.line"
      :points="geom.line"
      fill="none"
      :stroke="color"
      stroke-width="1.5"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
  </svg>
</template>

<style scoped>
.spark {
  display: block;
  overflow: visible;
  flex: 0 0 auto;
}
</style>
