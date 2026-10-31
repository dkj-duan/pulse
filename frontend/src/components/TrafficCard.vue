<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, watchEffect } from "vue";
import { animate, motion, useMotionValue } from "motion-v";
import type { MinuteStat } from "../types";
import { palette } from "../theme";
import { fmtBytes, fmtSpeed } from "../utils";
import { t } from "../i18n";

/* ══ 网络流量堆叠卡（移植自 Bencho StackedBars，MIT）═════════
   每个小时（或天）一根柱：下载/上传两段堆叠，基线下反挂该时段
   的下载峰值速率——总量讲平衡，峰值讲异常，和原卡的 escalated 同构。

   ── 悬停 ────────────────────────────────────────────────
   指针下的列套上一圈 ring，其余各柱向卡底色退灰（color-mix 混色，
   不是淡出），tooltip 以弹簧滑到柱旁，带日期、总量与构成。

   ── 24 小时 / 7 天 ─────────────────────────────────────
   由页面右上角的分段控件驱动，本卡不自设开关；数据取历史库
   分钟采样：量 = netRx/TxBytes 累加，峰值 = 时段内 netRxAvg 最大。
   同一数据变化时柱体沿 transition 平滑变形；首次进入视口时
   全体柱从基线错峰长出。 */

const props = defineProps<{
  stats: MinuteStat[];
  mode: "24h" | "7d";
}>();

interface Bucket {
  ts: number;
  down: number; // 下载量（字节累加）
  up: number; // 上传量（字节累加）
  peak: number; // 下载峰值速率（B/s）
  label: string;
  short: string;
}

/* 分钟 → 小时/天桶：缺数据的时段不落桶（没有柱），与历史页口径一致 */
const buckets = computed<Bucket[]>(() => {
  const out = new Map<number, Bucket>();
  for (const s of props.stats) {
    const d = new Date(s.ts);
    let key: number;
    let label: string;
    if (props.mode === "24h") {
      d.setMinutes(0, 0, 0);
      key = d.getTime();
      label = `${String(d.getHours()).padStart(2, "0")}:00`;
    } else {
      d.setHours(0, 0, 0, 0);
      key = d.getTime();
      label = `${d.getMonth() + 1}/${d.getDate()}`;
    }
    let b = out.get(key);
    if (!b) {
      b = { ts: key, down: 0, up: 0, peak: 0, label, short: label };
      out.set(key, b);
    }
    b.down += s.netRxBytes;
    b.up += s.netTxBytes;
    if (s.netRxAvg > b.peak) b.peak = s.netRxAvg;
  }
  return [...out.values()].sort((a, b) => a.ts - b.ts).filter((b) => b.down + b.up > 0);
});

/* ── 几何常量：与原组件一致，别随手改 ── */
const CH = 104; // 基线上方绘图区
const BH = 22; // 基线下方峰值条区
const SEG_GAP = 2; // 堆叠段之间的缝
const LIFT = 2; // 基线与柱之间的空气
const TIP_W = 132;
const MAXCOL = 26; // 柱宽上限：卡片宽了也别变成色块
const SPRING = { type: "spring", stiffness: 420, damping: 40 } as const;

const n = computed(() => buckets.value.length);

/* 绘图区实测宽度 → 列距；gap 让位规则与原组件相同（柱最窄 3px）。
   plot 在首帧可能不存在（暂无数据走空态），元素出现/更替时都要重绑 RO */
const plotEl = ref<HTMLElement | null>(null);
const CW = ref(0);
let ro: ResizeObserver | null = null;
function bindRo(): void {
  ro?.disconnect();
  ro = null;
  const el = plotEl.value;
  if (!el) return;
  ro = new ResizeObserver((es) => {
    CW.value = es[0]?.contentRect.width ?? 0;
  });
  ro.observe(el);
}
watch(plotEl, () => nextTick(bindRo));
onMounted(bindRo);
onBeforeUnmount(() => ro?.disconnect());

const g = computed(() => Math.max(1, Math.min(6, (CW.value - 3 * n.value) / Math.max(1, n.value - 1))));
const bw = computed(() => {
  if (n.value === 0) return 0;
  const raw = (CW.value - g.value * (n.value - 1)) / n.value;
  return Math.min(MAXCOL, raw);
});
/* 柱宽被上限截断后整体居中，避免贴边 */
const origin = computed(() => Math.max(0, (CW.value - (bw.value * n.value + g.value * (n.value - 1))) / 2));
const r = computed(() => Math.min(2, bw.value / 2));

const totals = computed(() => buckets.value.map((b) => b.down + b.up));
const maxT = computed(() => Math.max(1, ...totals.value));
const maxP = computed(() => Math.max(1, ...buckets.value.map((b) => b.peak)));
const scale = computed(() => (CH - LIFT - 2 - SEG_GAP) / maxT.value);

const layout = computed(() =>
  buckets.value.map((b) => {
    const down = Math.max(2, b.down * scale.value);
    const up = Math.max(2, b.up * scale.value);
    return {
      down,
      up,
      top: down + SEG_GAP + up,
      peak: Math.max(3, (b.peak / maxP.value) * (BH - LIFT - 2)),
    };
  })
);

/* 总量数字：逐字符 pop——按代数 key，数字变了才是新元素，各自播一次入场。
   首帧不播；只有变化才播（gen 从 0 起）。 */
const totalStr = computed(() => fmtBytes(totals.value.reduce((s, v) => s + v, 0)));
const gen = ref(0);
let lastTotal = "";
watchEffect(() => {
  const t = totalStr.value;
  if (lastTotal !== "" && t !== lastTotal) gen.value++;
  lastTotal = t;
});

/* 进入视口一次后触发基线生长（IntersectionObserver，同原组件） */
const rootEl = ref<HTMLElement | null>(null);
const seen = ref(false);
let io: IntersectionObserver | null = null;
onMounted(() => {
  const el = rootEl.value;
  if (!el || seen.value) return;
  if (typeof IntersectionObserver === "undefined") {
    seen.value = true;
    return;
  }
  io = new IntersectionObserver(
    (es) => {
      if (es.some((e) => e.isIntersecting)) {
        seen.value = true;
        io?.disconnect();
      }
    },
    { threshold: 0.3 }
  );
  io.observe(el);
});
onBeforeUnmount(() => io?.disconnect());

/* 悬停列：ring 与 tooltip 的弹簧位移（motion-v 取代原 framer-motion） */
const at = ref<number | null>(null);
const cur = computed(() => (at.value !== null && at.value < n.value ? buckets.value[at.value] : null));

const ringX = useMotionValue(0);
const ringY = useMotionValue(0);
const ringH = useMotionValue(0);
const tipX = useMotionValue(0);
let placed = false; // 首次出现就地放好，之后才弹簧滑移

watchEffect(() => {
  const i = at.value;
  if (i === null || i >= n.value || !seen.value) {
    placed = false;
    return;
  }
  const L = layout.value[i];
  if (!L) return;
  const left = origin.value + i * (bw.value + g.value);
  const x = left - 3;
  const up = seen.value ? L.top : 0;
  const down = seen.value ? L.peak : 0;
  const y = CH - LIFT - up - 3;
  const h = up + LIFT + 1 + LIFT + down + 6;
  /* 贴在柱旁：右边放得下放右边，否则放左边（原组件规则） */
  const right = left + bw.value + 8;
  const tx =
    right + TIP_W <= CW.value || left - 8 - TIP_W < 0
      ? Math.min(CW.value - TIP_W, right)
      : left - 8 - TIP_W;
  if (!placed) {
    ringX.set(x);
    ringY.set(y);
    ringH.set(h);
    tipX.set(tx);
  } else {
    animate(ringX, x, SPRING);
    animate(ringY, y, SPRING);
    animate(ringH, h, SPRING);
    animate(tipX, tx, SPRING);
  }
  placed = true;
});

function pick(e: PointerEvent): void {
  const rect = plotEl.value?.getBoundingClientRect();
  if (!rect || rect.width === 0 || n.value === 0) return;
  const i = Math.floor(((e.clientX - rect.left) / rect.width) * n.value);
  at.value = Math.max(0, Math.min(n.value - 1, i));
}
function down(e: PointerEvent): void {
  try {
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  } catch {
    /* 脚本化触发时可能没有 pointerId */
  }
  pick(e);
}
function up(e: PointerEvent): void {
  try {
    (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
  } catch {
    /* 同上 */
  }
  if (e.pointerType !== "mouse") at.value = null;
}
function clear(): void {
  at.value = null;
}

const sub = computed(() => (props.mode === "24h" ? t("hist.trafficSub24") : t("hist.trafficSub7d")));
</script>

<template>
  <div ref="rootEl" class="stb" :data-scrub="cur ? '' : undefined" :style="{ '--stb-r': `${r}px`, '--stb-rr': `${r + 3}px` }">
    <div class="stb-head">
      <div class="stb-titles">
        <div class="stb-title">{{ t("hist.traffic") }}</div>
        <div class="stb-sub">{{ sub }}</div>
      </div>
    </div>

    <div class="stb-figure">
      <span class="stb-num" :aria-label="totalStr">
        <span
          v-for="(ch, i) in totalStr"
          :key="`${gen}-${i}`"
          class="stb-digit"
          :data-pop="gen > 0 || undefined"
          :style="{ '--i': i }"
          aria-hidden="true"
          >{{ ch }}</span
        >
      </span>
      <span class="stb-unit">{{ t("hist.trafficTotal") }}</span>
    </div>

    <div v-if="n === 0" class="stb-empty">{{ t("hist.empty") }}</div>
    <div
      v-else
      ref="plotEl"
      class="stb-plot"
      :style="{ height: `${CH + 1 + BH}px` }"
      @pointerdown="down"
      @pointermove="pick"
      @pointerup="up"
      @pointercancel="clear"
      @pointerleave="clear"
    >
      <span class="stb-base" :style="{ top: `${CH}px` }" />
      <div
        v-for="(b, i) in buckets"
        :key="b.ts"
        class="stb-col"
        :data-on="at === i || undefined"
        :style="{ left: `${origin + i * (bw + g)}px`, width: `${bw}px`, '--i': i }"
      >
        <span
          class="stb-bar"
          :style="{ '--c': palette.green, bottom: `${BH + 1 + LIFT}px`, height: `${seen ? layout[i].down : 0}px` }"
        />
        <span
          class="stb-bar"
          :style="{ '--c': palette.blue, bottom: `${BH + 1 + LIFT + (seen ? layout[i].down + SEG_GAP : 0)}px`, height: `${seen ? layout[i].up : 0}px` }"
        />
        <span
          class="stb-esc"
          :style="{ top: `${CH + 1 + LIFT}px`, height: `${seen ? layout[i].peak : 0}px` }"
        />
      </div>

      <motion.span
        class="stb-ring"
        aria-hidden="true"
        :style="{ x: ringX, y: ringY, height: ringH, width: `${bw + 6}px` }"
      />

      <motion.div class="stb-tip" :style="{ x: tipX, width: `${TIP_W}px` }" :aria-hidden="cur ? undefined : 'true'">
        <template v-if="cur">
          <div class="stb-tip-head">
            <span>{{ cur.label }}</span>
            <b>{{ fmtBytes(cur.down + cur.up) }}</b>
          </div>
          <div class="stb-tip-row">
            <i :style="{ '--c': palette.green }" />
            <span>{{ t("hist.down") }}</span>
            <b>{{ fmtBytes(cur.down) }}</b>
          </div>
          <div class="stb-tip-row">
            <i :style="{ '--c': palette.blue }" />
            <span>{{ t("hist.up") }}</span>
            <b>{{ fmtBytes(cur.up) }}</b>
          </div>
          <div class="stb-tip-row" data-esc>
            <i />
            <span>{{ t("hist.peakRate") }}</span>
            <b>{{ fmtSpeed(cur.peak) }}</b>
          </div>
        </template>
      </motion.div>
    </div>

    <div class="stb-axis">
      <span>{{ buckets[0]?.short }}</span>
      <span>{{ buckets[n - 1]?.short }}</span>
    </div>
  </div>
</template>

<style scoped>
/* ══ StackedBars → TrafficCard（仪器面板版）═══
   令牌映射（原组件读 Bencho 的全局令牌，这里全部落在组件根上，不外泄）：
   --fill-on   → var(--text-1)
   --fill-slab → var(--bg-panel)（实底面板；退灰混色也回到面板色）
   --pane-edge → var(--border-card) → var(--line)
   --font-ui   → 继承全局字体栈
   类别色走 theme.ts 调色板（下载=绿、上传=蓝），峰值=--orange */
.stb {
  --stb-slab: var(--bg-panel);
  --stb-soft: var(--text-2);
  --stb-mute: var(--text-3);
  --stb-faint: var(--text-3);
  --stb-w12: var(--line);
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 12px 14px;
  border-radius: 8px;
  background: var(--bg-panel);
  border: 1px solid var(--line);
  color: var(--text-1);
  font-size: 13px;
  user-select: none;
  -webkit-user-select: none;
  transition: border-color var(--t-fast) ease;
}
.stb:hover {
  border-color: var(--line-strong);
}

/* 头部：标题 + 数据窗说明 */
.stb-head {
  display: flex;
  align-items: center;
  gap: 12px;
}
.stb-titles {
  flex: 1;
  min-width: 0;
}
.stb-title {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-2);
  line-height: 18px;
}
.stb-sub {
  font-size: 11px;
  color: var(--stb-mute);
  line-height: 15px;
  font-variant-numeric: tabular-nums;
}

/* 总量数字 */
.stb-figure {
  display: flex;
  align-items: baseline;
  gap: 8px;
  margin-bottom: -4px;
}
.stb-num {
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
  font-size: 26px;
  font-weight: 600;
  letter-spacing: -0.5px;
  line-height: 30px;
}
.stb-unit {
  font-size: 11px;
  color: var(--stb-mute);
}

/* 每个字符轻轻上浮就位，从左到右 30ms 错开——
   只报数据更新，不抢戏 */
.stb-digit {
  display: inline-block;
}
.stb-digit[data-pop] {
  animation: stb-pop 0.24s var(--ease) both;
  animation-delay: calc(var(--i, 0) * 30ms);
}
@media (prefers-reduced-motion: reduce) {
  .stb-digit[data-pop] {
    animation: none;
  }
}

/* 绘图区：绝对定位的列，每段各自一个圆角小块 */
.stb-plot {
  position: relative;
  width: 100%;
  touch-action: none;
  cursor: crosshair;
}
.stb-empty {
  padding: 36px 0;
  text-align: center;
  font-size: 12px;
  color: var(--stb-faint);
}
.stb-base {
  position: absolute;
  left: 0;
  right: 0;
  height: 1px;
  background: var(--stb-w12);
}
.stb-col {
  position: absolute;
  top: 0;
  bottom: 0;
}
.stb-bar,
.stb-esc {
  position: absolute;
  left: 0;
  right: 0;
  border-radius: var(--stb-r);
  transition:
    height 400ms var(--ease) calc(var(--i) * 10ms),
    bottom 400ms var(--ease) calc(var(--i) * 10ms),
    background-color 130ms ease;
}
.stb-bar {
  background-color: var(--c);
}
/* 基线下的峰值条：独立一色，与堆叠段区分 */
.stb-esc {
  background-color: var(--orange);
}

/* 刷选时其余柱向面板底色退灰（混色而非淡出） */
.stb[data-scrub] .stb-col:not([data-on]) .stb-bar {
  background-color: color-mix(in srgb, var(--c) 30%, var(--stb-slab));
}
.stb[data-scrub] .stb-col:not([data-on]) .stb-esc {
  background-color: color-mix(in srgb, var(--orange) 30%, var(--stb-slab));
}

.stb-ring {
  position: absolute;
  top: 0;
  left: 0;
  box-sizing: border-box;
  border: 1px solid var(--text-3);
  border-radius: var(--stb-rr);
  pointer-events: none;
  opacity: 0;
  transition: opacity 130ms ease;
}
.stb[data-scrub] .stb-ring {
  opacity: 1;
}

/* tooltip：贴柱滑动（弹簧由 motion-v 驱动），实底面板保证可读 */
.stb-tip {
  position: absolute;
  top: 0;
  left: 0;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 7px 10px;
  border-radius: 6px;
  background: var(--stb-slab);
  border: 1px solid var(--line-strong);
  box-shadow: 0 6px 18px rgba(0, 0, 0, 0.18);
  font-size: 11.5px;
  line-height: 15px;
  pointer-events: none;
  opacity: 0;
  transition: opacity 130ms ease;
}
.stb[data-scrub] .stb-tip {
  opacity: 1;
}
.stb-tip-head,
.stb-tip-row {
  display: flex;
  align-items: center;
  gap: 6px;
  white-space: nowrap;
}
.stb-tip-head {
  justify-content: space-between;
  color: var(--stb-mute);
  margin-bottom: 2px;
}
.stb-tip b {
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
  font-weight: 500;
  color: var(--text-1);
}
.stb-tip-row span {
  flex: 1;
  color: var(--stb-soft);
}
.stb-tip-row b {
  font-weight: 500;
}
.stb-tip-row i {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 1px;
  background-color: var(--c);
}
.stb-tip-row[data-esc] i {
  background-color: var(--orange);
}

/* 页脚：首末时间刻度 */
.stb-axis {
  display: flex;
  justify-content: space-between;
  margin-top: -4px;
  font-size: 10px;
  line-height: 13px;
  color: var(--stb-faint);
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
}

@keyframes stb-pop {
  from {
    transform: translateY(0.15em);
    opacity: 0;
  }
  to {
    transform: none;
    opacity: 1;
  }
}
</style>
