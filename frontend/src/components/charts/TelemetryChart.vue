<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { palette } from "../../theme";
import { fmtClock, fmtDateTime } from "../../utils";

export interface ChartSeries {
  name: string;
  color: string;
  data: [number, number][]; // [timestampMs, value]
  area?: boolean;
  dashed?: boolean;
  width?: number;
}

export interface ChartMarker {
  ts: number;
  value?: number;
  label: string;
  color?: string;
  payload?: unknown;
}

const props = withDefaults(
  defineProps<{
    series: ChartSeries[];
    markers?: ChartMarker[];
    height?: number;
    yMax?: number | null;
    yMin?: number;
    fmt?: (v: number) => string;
    timeMode?: "clock" | "datetime";
    compact?: boolean;
    showLegend?: boolean;
    revision?: number;
  }>(),
  {
    markers: () => [],
    height: 140,
    yMax: null,
    yMin: 0,
    fmt: (v: number) => `${v.toFixed(0)}`,
    timeMode: "clock",
    compact: false,
    showLegend: true,
    revision: 0,
  }
);

const emit = defineEmits<{
  (e: "select-marker", marker: ChartMarker): void;
}>();

const wrapEl = ref<HTMLElement | null>(null);
const canvasEl = ref<HTMLCanvasElement | null>(null);
const width = ref(0);

const hoverX = ref<number | null>(null);
const hoverY = ref<number | null>(null);
const hoveredMarker = ref<ChartMarker | null>(null);

interface PlotBounds {
  left: number;
  right: number;
  top: number;
  bottom: number;
  minT: number;
  maxT: number;
  minV: number;
  maxV: number;
}

let lastBounds: PlotBounds | null = null;
let markerHitboxes: { x: number; y: number; marker: ChartMarker }[] = [];
let rafId: number | null = null;
let ro: ResizeObserver | null = null;

function computeRange(): { minT: number; maxT: number; minV: number; maxV: number } {
  let minT = Infinity;
  let maxT = -Infinity;
  let dataMax = 0;

  for (const s of props.series) {
    for (const [ts, val] of s.data) {
      if (ts < minT) minT = ts;
      if (ts > maxT) maxT = ts;
      if (Number.isFinite(val) && val > dataMax) dataMax = val;
    }
  }

  if (!Number.isFinite(minT) || !Number.isFinite(maxT)) {
    const now = Date.now();
    minT = now - 60_000;
    maxT = now;
  } else if (minT === maxT) {
    minT -= 1000;
    maxT += 1000;
  }

  let maxV: number;
  if (props.yMax != null) {
    maxV = props.yMax;
  } else if (dataMax <= 0) {
    maxV = 10;
  } else {
    // 稍微向上取整留出呼吸余量
    const mag = Math.pow(10, Math.floor(Math.log10(dataMax)));
    const norm = dataMax / mag;
    const nice = norm <= 1.2 ? 1.25 : norm <= 2 ? 2 : norm <= 5 ? 5 : 10;
    maxV = nice * mag;
    if (maxV < dataMax * 1.08) maxV = dataMax * 1.15;
  }

  return { minT, maxT, minV: props.yMin, maxV: Math.max(props.yMin + 1e-6, maxV) };
}

function draw(): void {
  rafId = null;
  const canvas = canvasEl.value;
  if (!canvas || width.value <= 0) return;
  const dpr = Math.min(2.5, window.devicePixelRatio || 1);
  const W = width.value;
  const H = props.height;

  if (canvas.width !== Math.round(W * dpr) || canvas.height !== Math.round(H * dpr)) {
    canvas.width = Math.round(W * dpr);
    canvas.height = Math.round(H * dpr);
  }

  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.save();
  ctx.scale(dpr, dpr);
  ctx.clearRect(0, 0, W, H);

  const pal = palette.value;
  const { minT, maxT, minV, maxV } = computeRange();

  const left = props.compact ? 4 : 48;
  const right = W - 8;
  const top = props.compact ? 6 : 10;
  const bottom = props.compact ? H - 6 : H - 20;
  const pw = Math.max(1, right - left);
  const ph = Math.max(1, bottom - top);

  lastBounds = { left, right, top, bottom, minT, maxT, minV, maxV };

  const xOf = (ts: number) => left + ((ts - minT) / (maxT - minT)) * pw;
  const yOf = (v: number) => {
    const clamped = Math.max(minV, Math.min(maxV, v));
    return bottom - ((clamped - minV) / (maxV - minV)) * ph;
  };

  // 水平网格线 + Y 轴刻度
  const ySteps = props.compact ? 2 : 3;
  ctx.font = '10px "Cascadia Mono", Consolas, ui-monospace, monospace';
  ctx.textBaseline = "middle";
  ctx.textAlign = "right";

  for (let i = 0; i <= ySteps; i++) {
    const ratio = i / ySteps;
    const y = Math.round(bottom - ratio * ph) + 0.5;
    ctx.beginPath();
    ctx.setLineDash(i === 0 ? [] : [2, 3]);
    ctx.strokeStyle = pal.grid;
    ctx.lineWidth = 1;
    ctx.moveTo(left, y);
    ctx.lineTo(right, y);
    ctx.stroke();

    if (!props.compact) {
      const val = minV + (maxV - minV) * ratio;
      ctx.fillStyle = pal.textFaint;
      ctx.fillText(props.fmt(val), left - 6, y);
    }
  }
  ctx.setLineDash([]);

  // X 轴时间标签
  if (!props.compact && pw > 120) {
    const xSteps = Math.max(2, Math.min(5, Math.floor(pw / 110)));
    ctx.fillStyle = pal.textFaint;
    ctx.textBaseline = "top";
    for (let i = 0; i <= xSteps; i++) {
      const ratio = i / xSteps;
      const ts = minT + (maxT - minT) * ratio;
      const x = left + ratio * pw;
      ctx.textAlign = i === 0 ? "left" : i === xSteps ? "right" : "center";
      const label = props.timeMode === "datetime" ? fmtDateTime(ts) : fmtClock(ts);
      ctx.fillText(label, x, bottom + 6);
    }
  }

  // 绘制折线与面积
  ctx.save();
  ctx.beginPath();
  ctx.rect(left, top - 2, pw, ph + 4);
  ctx.clip();

  for (const s of props.series) {
    if (s.data.length < 2) continue;

    // 抽稀：点数远超像素宽度时做步进采样，保证流畅度
    const stride = Math.max(1, Math.floor(s.data.length / Math.max(80, pw)));

    ctx.beginPath();
    let started = false;
    let firstX = 0;
    let lastX = 0;
    for (let i = 0; i < s.data.length; i += stride) {
      const [ts, val] = s.data[i];
      const x = xOf(ts);
      const y = yOf(val);
      if (!started) {
        ctx.moveTo(x, y);
        firstX = x;
        started = true;
      } else {
        ctx.lineTo(x, y);
      }
      lastX = x;
    }
    // 补上最后一个点
    const lastPt = s.data[s.data.length - 1];
    const endX = xOf(lastPt[0]);
    const endY = yOf(lastPt[1]);
    if (endX !== lastX) {
      ctx.lineTo(endX, endY);
      lastX = endX;
    }

    if (s.area && props.series.length <= 2) {
      ctx.save();
      ctx.lineTo(lastX, bottom);
      ctx.lineTo(firstX, bottom);
      ctx.closePath();
      const grad = ctx.createLinearGradient(0, top, 0, bottom);
      grad.addColorStop(0, `${s.color}28`);
      grad.addColorStop(1, `${s.color}02`);
      ctx.fillStyle = grad;
      ctx.fill();
      ctx.restore();

      // 重绘路径以描边
      ctx.beginPath();
      started = false;
      for (let i = 0; i < s.data.length; i += stride) {
        const [ts, val] = s.data[i];
        const x = xOf(ts);
        const y = yOf(val);
        if (!started) {
          ctx.moveTo(x, y);
          started = true;
        } else {
          ctx.lineTo(x, y);
        }
      }
      ctx.lineTo(endX, endY);
    }

    ctx.strokeStyle = s.color;
    ctx.lineWidth = s.width ?? (s.dashed ? 1.25 : 1.75);
    ctx.setLineDash(s.dashed ? [4, 3] : []);
    ctx.lineJoin = "round";
    ctx.lineCap = "round";
    ctx.stroke();
    ctx.setLineDash([]);
  }

  ctx.restore();

  // 绘制尖峰归因标记点
  markerHitboxes = [];
  if (props.markers.length > 0) {
    for (const m of props.markers) {
      if (m.ts < minT || m.ts > maxT) continue;
      const mx = xOf(m.ts);
      const my =
        m.value != null
          ? yOf(m.value)
          : top + 8;
      const mc = m.color ?? pal.red;
      const isHot = hoveredMarker.value === m;

      // 细垂直警示线
      ctx.beginPath();
      ctx.setLineDash([2, 2]);
      ctx.strokeStyle = `${mc}66`;
      ctx.lineWidth = 1;
      ctx.moveTo(Math.round(mx) + 0.5, top);
      ctx.lineTo(Math.round(mx) + 0.5, bottom);
      ctx.stroke();
      ctx.setLineDash([]);

      // 顶点圆环
      ctx.beginPath();
      ctx.arc(mx, my, isHot ? 5.5 : 4, 0, Math.PI * 2);
      ctx.fillStyle = mc;
      ctx.fill();
      ctx.lineWidth = 1.5;
      ctx.strokeStyle = pal.bg;
      ctx.stroke();

      markerHitboxes.push({ x: mx, y: my, marker: m });
    }
  }

  // 悬停十字准星与交点高光
  if (hoverX.value != null && hoverX.value >= left && hoverX.value <= right) {
    const hx = Math.round(hoverX.value) + 0.5;
    ctx.beginPath();
    ctx.strokeStyle = pal.axisPointer;
    ctx.lineWidth = 1;
    ctx.moveTo(hx, top);
    ctx.lineTo(hx, bottom);
    ctx.stroke();

    const targetTs = minT + ((hoverX.value - left) / pw) * (maxT - minT);
    for (const s of props.series) {
      const pt = nearestPoint(s.data, targetTs);
      if (!pt) continue;
      const px = xOf(pt[0]);
      const py = yOf(pt[1]);
      ctx.beginPath();
      ctx.arc(px, py, 3.5, 0, Math.PI * 2);
      ctx.fillStyle = s.color;
      ctx.fill();
      ctx.lineWidth = 1.5;
      ctx.strokeStyle = pal.bg;
      ctx.stroke();
    }
  }

  ctx.restore();
}

function nearestPoint(data: [number, number][], ts: number): [number, number] | null {
  if (data.length === 0) return null;
  let lo = 0;
  let hi = data.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (data[mid][0] < ts) lo = mid + 1;
    else hi = mid;
  }
  if (lo > 0 && Math.abs(data[lo - 1][0] - ts) < Math.abs(data[lo][0] - ts)) {
    return data[lo - 1];
  }
  return data[lo];
}

const tooltipData = computed(() => {
  if (hoverX.value == null || !lastBounds) return null;
  const { left, right, minT, maxT } = lastBounds;
  if (hoverX.value < left || hoverX.value > right) return null;
  const ratio = (hoverX.value - left) / Math.max(1, right - left);
  const targetTs = minT + ratio * (maxT - minT);
  const rows: { name: string; color: string; value: string }[] = [];
  let snappedTs = targetTs;
  for (const s of props.series) {
    const pt = nearestPoint(s.data, targetTs);
    if (pt) {
      snappedTs = pt[0];
      rows.push({ name: s.name, color: s.color, value: props.fmt(pt[1]) });
    }
  }
  if (rows.length === 0) return null;
  const flipLeft = hoverX.value > width.value - 155;
  return {
    time: props.timeMode === "datetime" ? fmtDateTime(snappedTs) : fmtClock(snappedTs),
    rows,
    x: flipLeft ? Math.max(4, hoverX.value - 144) : hoverX.value + 10,
    marker: hoveredMarker.value,
  };
});

function scheduleDraw(): void {
  if (rafId == null) {
    rafId = requestAnimationFrame(draw);
  }
}

function onMove(e: MouseEvent): void {
  const rect = canvasEl.value?.getBoundingClientRect();
  if (!rect) return;
  const mx = e.clientX - rect.left;
  const my = e.clientY - rect.top;
  hoverX.value = mx;
  hoverY.value = my;

  let hit: ChartMarker | null = null;
  let bestDist = 14;
  for (const hb of markerHitboxes) {
    const d = Math.hypot(hb.x - mx, hb.y - my);
    if (d < bestDist) {
      bestDist = d;
      hit = hb.marker;
    }
  }
  hoveredMarker.value = hit;
  scheduleDraw();
}

function onLeave(): void {
  hoverX.value = null;
  hoverY.value = null;
  hoveredMarker.value = null;
  scheduleDraw();
}

function onClick(): void {
  if (hoveredMarker.value) {
    emit("select-marker", hoveredMarker.value);
  }
}

onMounted(() => {
  if (wrapEl.value) {
    width.value = wrapEl.value.clientWidth;
    ro = new ResizeObserver((entries) => {
      const w = entries[0]?.contentRect.width ?? 0;
      if (Math.abs(w - width.value) > 0.5) {
        width.value = w;
        scheduleDraw();
      }
    });
    ro.observe(wrapEl.value);
  }
  scheduleDraw();
});

onBeforeUnmount(() => {
  ro?.disconnect();
  if (rafId != null) cancelAnimationFrame(rafId);
});

watch(
  [() => props.series, () => props.markers, () => props.revision, () => props.yMax, palette],
  scheduleDraw
);
</script>

<template>
  <div class="tchart">
    <div v-if="showLegend && series.length > 1" class="tchart-legend">
      <span v-for="s in series" :key="s.name" class="tchart-leg-item">
        <i
          class="tchart-leg-swatch"
          :style="{
            background: s.dashed ? 'transparent' : s.color,
            borderTop: s.dashed ? `2px dashed ${s.color}` : 'none',
          }"
        ></i>
        {{ s.name }}
      </span>
    </div>
    <div ref="wrapEl" class="tchart-wrap" :style="{ height: `${height}px` }">
      <canvas
        ref="canvasEl"
        class="tchart-canvas"
        :class="{ pointer: !!hoveredMarker }"
        :style="{ width: `${width}px`, height: `${height}px` }"
        @mousemove="onMove"
        @mouseleave="onLeave"
        @click="onClick"
      ></canvas>
      <div
        v-if="tooltipData"
        class="tchart-tip"
        :style="{ left: `${tooltipData.x}px` }"
      >
        <div class="tchart-tip-time mono">{{ tooltipData.time }}</div>
        <div v-for="r in tooltipData.rows" :key="r.name" class="tchart-tip-row">
          <i class="tchart-tip-dot" :style="{ background: r.color }"></i>
          <span class="tchart-tip-name">{{ r.name }}</span>
          <b class="mono">{{ r.value }}</b>
        </div>
        <div v-if="tooltipData.marker" class="tchart-tip-marker">
          ● {{ tooltipData.marker.label }}
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.tchart {
  position: relative;
  width: 100%;
}
.tchart-legend {
  display: flex;
  justify-content: flex-end;
  gap: 12px;
  margin-bottom: 4px;
  font-size: 10.5px;
  color: var(--text-2);
}
.tchart-leg-item {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.tchart-leg-swatch {
  width: 10px;
  height: 2px;
  border-radius: 1px;
  display: inline-block;
}
.tchart-wrap {
  position: relative;
  width: 100%;
  overflow: hidden;
}
.tchart-canvas {
  display: block;
}
.tchart-canvas.pointer {
  cursor: pointer;
}
.tchart-tip {
  position: absolute;
  top: 6px;
  min-width: 126px;
  pointer-events: none;
  background: var(--bg-elevated);
  border: 1px solid var(--line-strong);
  border-radius: 6px;
  padding: 6px 8px;
  font-size: 11px;
  z-index: 4;
  box-shadow: 0 6px 18px rgba(0, 0, 0, 0.22);
}
.tchart-tip-time {
  font-size: 10px;
  color: var(--text-3);
  margin-bottom: 3px;
}
.tchart-tip-row {
  display: flex;
  align-items: center;
  gap: 6px;
  line-height: 1.5;
}
.tchart-tip-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex: 0 0 auto;
}
.tchart-tip-name {
  color: var(--text-2);
  margin-right: auto;
}
.tchart-tip-marker {
  margin-top: 4px;
  padding-top: 4px;
  border-top: 1px solid var(--line);
  color: var(--red);
  font-size: 10.5px;
  font-weight: 600;
}
</style>
