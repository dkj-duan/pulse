<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch, watchEffect } from "vue";
import { animate, motion, useMotionValue } from "motion-v";
import type { MinuteStat } from "../types";
import { palette } from "../theme";
import { fmtBytes, fmtSpeed } from "../utils";
import { i18n, t } from "../i18n";

// 网络流量堆叠卡，沿用 Bencho StackedBars（MIT）的双向柱图和弹簧指示器。
const props = defineProps<{ stats: MinuteStat[]; mode: "24h" | "7d" | "14d" }>();
interface Bucket {
  ts: number;
  label: string;
  down: number;
  up: number;
  peak: number;
}

const hourly = computed(() => props.mode === "24h");
const buckets = computed(() => {
  const groups = new Map<number, Bucket>();
  for (const s of props.stats) {
    const d = new Date(s.ts);
    if (hourly.value) d.setMinutes(0, 0, 0);
    else d.setHours(0, 0, 0, 0);
    const ts = d.getTime();
    let bucket = groups.get(ts);
    if (!bucket) {
      const date = (d.getMonth() + 1) + "/" + d.getDate();
      const hour = String(d.getHours()).padStart(2, "0") + ":00";
      bucket = { ts, label: hourly.value ? date + " " + hour : date, down: 0, up: 0, peak: 0 };
      groups.set(ts, bucket);
    }
    bucket.down += s.netRxBytes;
    bucket.up += s.netTxBytes;
    bucket.peak = Math.max(bucket.peak, s.netRxAvg);
  }
  return [...groups.values()].sort((a, b) => a.ts - b.ts);
});
const totals = computed(() => buckets.value.reduce((sum, b) => ({
  down: sum.down + b.down, up: sum.up + b.up, peak: Math.max(sum.peak, b.peak),
}), { down: 0, up: 0, peak: 0 }));

const above = 108;
const below = 27;
const tipWidth = 178;
const plot = ref<HTMLElement>();
const width = ref(0);
const count = computed(() => buckets.value.length);
const pitch = computed(() => width.value / Math.max(1, count.value));
const barWidth = computed(() => Math.min(36, pitch.value * 0.72));
const layout = computed(() => {
  const max = buckets.value.reduce((v, b) => Math.max(v, b.down + b.up), 1);
  const scale = (above - 6) / max;
  return buckets.value.map((b, i) => {
    const down = b.down ? Math.max(1, b.down * scale) : 0;
    const up = b.up ? Math.max(1, b.up * scale) : 0;
    const offset = down + (down && up ? 2 : 0);
    return {
      ...b, downH: down, upH: up, offset, top: offset + up,
      peakH: b.peak ? Math.max(1, b.peak / totals.value.peak * (below - 5)) : 0,
      x: (i + 0.5) * pitch.value - barWidth.value / 2,
    };
  });
});

const seen = ref(false);
let ro: ResizeObserver | undefined;
let io: IntersectionObserver | undefined;
onMounted(() => {
  if (!plot.value) return;
  ro = new ResizeObserver(([entry]) => { width.value = entry.contentRect.width; });
  ro.observe(plot.value);
  io = new IntersectionObserver(([entry]) => {
    if (entry.isIntersecting) {
      seen.value = true;
      io?.disconnect();
    }
  });
  io.observe(plot.value);
});
onBeforeUnmount(() => {
  ro?.disconnect();
  io?.disconnect();
});

const at = ref<number | null>(null);
const cur = computed(() => at.value == null ? null : layout.value[at.value]);
function clear() { at.value = null; }
watch(() => props.mode, clear);
function pick(event: PointerEvent) {
  if (!plot.value || !pitch.value || !count.value) return;
  const local = event.clientX - plot.value.getBoundingClientRect().left;
  at.value = Math.max(0, Math.min(count.value - 1, Math.floor(local / pitch.value)));
}
function move(step: number) {
  if (!count.value) return;
  at.value = Math.max(0, Math.min(count.value - 1, (at.value ?? 0) + step));
}

const ringX = useMotionValue(0);
const ringY = useMotionValue(0);
const tipX = useMotionValue(0);
const spring = { type: "spring", stiffness: 440, damping: 39 } as const;
let placed = false;
watchEffect((onCleanup) => {
  const b = cur.value;
  if (!b || !seen.value) {
    placed = false;
    return;
  }
  const right = b.x + barWidth.value + 10;
  const tx = right + tipWidth <= width.value ? right : Math.max(0, b.x - tipWidth - 10);
  const y = above - b.top - 5;
  if (!placed || window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    ringX.set(b.x - 3);
    ringY.set(y);
    tipX.set(tx);
  } else {
    const transitions = [
      animate(ringX, b.x - 3, spring),
      animate(ringY, y, spring),
      animate(tipX, tx, spring),
    ];
    onCleanup(() => transitions.forEach(anim => anim.stop()));
  }
  placed = true;
});

const peakLabel = computed(() => i18n.locale === "zh" ? "下载峰值速率" : "Peak down");
</script>

<template>
  <section class="card traffic" :class="{ inspecting: !!cur }"
    :style="{ '--down': palette.green, '--up': palette.accent, '--peak': palette.orange }">
    <header>
      <h2>{{ t("hist.trafficCard") }}</h2>
      <span class="badge">{{ hourly ? (i18n.locale === 'zh' ? '按小时' : 'Hourly') : (i18n.locale === 'zh' ? '按天' : 'Daily') }}</span>
      <strong class="mono">{{ fmtBytes(totals.down + totals.up) }}</strong>
      <span class="legend down">{{ t("hist.trafficDown") }} <b class="mono">{{ fmtBytes(totals.down) }}</b></span>
      <span class="legend up">{{ t("hist.trafficUp") }} <b class="mono">{{ fmtBytes(totals.up) }}</b></span>
      <span class="legend peak">{{ peakLabel }} <b class="mono">{{ fmtSpeed(totals.peak) }}</b></span>
    </header>
    <div ref="plot" class="plot" :style="{ height: above + below + 'px' }"
      tabindex="0" :aria-label="t('hist.trafficCard')"
      @pointerdown="pick" @pointermove="pick" @pointercancel="clear" @pointerleave="clear"
      @keydown.left.prevent="move(-1)" @keydown.right.prevent="move(1)" @keydown.esc="clear" @blur="clear">
      <div class="base" :style="{ top: above + 'px' }"></div>
      <div v-for="(b, index) in layout" :key="b.ts" class="col" :class="{ hot: at === index }"
        :style="{ width: barWidth + 'px', transform: 'translateX(' + b.x + 'px)', '--delay': index * 4 + 'ms' }">
        <i class="down" :style="{ bottom: below + 2 + 'px', transform: 'scaleY(' + (seen ? b.downH : 0) + ')' }"></i>
        <i class="up" :style="{ bottom: below + 2 + 'px', transform: 'translateY(' + (seen ? -b.offset : 0) + 'px) scaleY(' + (seen ? b.upH : 0) + ')' }"></i>
        <i class="peak" :style="{ top: above + 3 + 'px', transform: 'scaleY(' + (seen ? b.peakH : 0) + ')' }"></i>
      </div>
      <motion.span class="ring" :style="{ x: ringX, y: ringY, width: barWidth + 6, height: cur ? cur.top + cur.peakH + 11 : 0 }" />
      <motion.div class="tip" :style="{ x: tipX, width: tipWidth }" aria-live="polite">
        <template v-if="cur">
          <div class="mono">{{ cur.label }} <b>{{ fmtBytes(cur.down + cur.up) }}</b></div>
          <div class="legend down">{{ t("hist.trafficDown") }} <b class="mono">{{ fmtBytes(cur.down) }}</b></div>
          <div class="legend up">{{ t("hist.trafficUp") }} <b class="mono">{{ fmtBytes(cur.up) }}</b></div>
          <div class="legend peak">{{ peakLabel }} <b class="mono">{{ fmtSpeed(cur.peak) }}</b></div>
        </template>
      </motion.div>
    </div>
    <footer class="mono">
      <span v-for="(b, i) in buckets" :key="b.ts" :style="{ width: pitch + 'px' }">
        {{ pitch >= 42 || i % 2 === 0 ? (hourly ? b.label.slice(-5, -3) + 'h' : b.label) : '' }}
      </span>
    </footer>
  </section>
</template>

<style scoped>
header, .legend, .tip > div, footer { display: flex; align-items: center; gap: 6px; }
header { min-height: var(--ctrl-h-sm); gap: 8px 12px; flex-wrap: wrap; color: var(--text-2); font-size: 11px; }
h2 { margin: 0; font-size: var(--title-card); font-weight: 600; color: var(--text-1); }
strong { margin-right: auto; font-size: 17px; color: var(--text-1); }
b { margin-left: auto; font-weight: 500; color: var(--text-1); }
.down { --color: var(--down); }
.up { --color: var(--up); }
.peak { --color: var(--peak); }
.legend::before { content: ""; height: 7px; width: 7px; border-radius: 2px; background: var(--color); }
.plot { position: relative; margin: var(--gap) 0 4px; touch-action: pan-y; cursor: crosshair; }
.base, .col, .col i, .ring, .tip { position: absolute; left: 0; }
.base { right: 0; height: 1px; background: var(--line-strong); }
.col { top: 0; bottom: 0; }
.col i { width: 100%; height: 1px; transform-origin: bottom; background: var(--color); transition: transform var(--t-slow) var(--ease) var(--delay); }
.col i.peak { transform-origin: top; }
.inspecting .col:not(.hot) i { background: color-mix(in srgb, var(--color) 32%, var(--bg-panel)); }
.ring, .tip { top: 0; border-radius: 5px; pointer-events: none; opacity: 0; transition: opacity var(--t-fast); }
.ring { border: 1px solid var(--text-2); }
.tip { display: grid; gap: 5px; padding: 9px; font-size: 11px; background: var(--bg-elevated); border: 1px solid var(--line-strong); color: var(--text-2); }
.inspecting .ring, .inspecting .tip { opacity: 1; }
footer { gap: 0; text-align: center; color: var(--text-3); font-size: 10.5px; }
@media (prefers-reduced-motion: reduce) { .col i { transition: none; } }
</style>
