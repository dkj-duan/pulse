<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { PhysicalSize, PhysicalPosition } from "@tauri-apps/api/dpi";
import { availableMonitors, getCurrentWindow, primaryMonitor, type Monitor } from "@tauri-apps/api/window";
import type { DockSide } from "../../types";
import { settingsState, updateSettings } from "../../store/settings";

const props = defineProps<{ width: number; height: number }>();
const cfg = computed(() => settingsState.data.widget);
const win = getCurrentWindow();
const dock = ref<DockSide>("none");
const hidden = ref(false);
const ready = ref(false);
const HANDLE = 10;
const LEAVE_DELAY = 900;

type Point = { x: number; y: number };
let anchor: Point = { x: 0, y: 0 };
let position = anchor;
let currentSize = new PhysicalSize(0, 0);
let targetSize = currentSize;
let travel = 0;
let frame = 0;
let generation = 0;
let settling: number | undefined;
let leaving: number | undefined;
let unlisten: (() => void) | undefined;
let disposed = false;
let hovered = false;

// 窗口尺寸使用逻辑像素，位置、显示器工作区和持久化坐标均使用物理像素。
function nearest(monitors: Monitor[], center: Point) {
  const distance = ({ position: p, size: s }: Monitor) =>
    Math.max(p.x - center.x, center.x - p.x - s.width, 0) ** 2 +
    Math.max(p.y - center.y, center.y - p.y - s.height, 0) ** 2;
  return monitors.reduce((a, b) => distance(a) <= distance(b) ? a : b);
}

function stopMotion() {
  generation++;
  cancelAnimationFrame(frame);
  frame = 0;
  window.clearTimeout(leaving);
  window.clearTimeout(settling);
}

async function setBounds(x: number, y: number, width: number, height: number) {
  const pending: Promise<void>[] = [];
  if (currentSize.width !== width || currentSize.height !== height) {
    currentSize = new PhysicalSize(width, height);
    pending.push(win.setSize(currentSize));
  }
  if (position.x !== x || position.y !== y) {
    position = { x, y };
    pending.push(win.setPosition(new PhysicalPosition(x, y)));
  }
  await Promise.all(pending);
}

// 位置与尺寸共用时间轴。等待上帧 IPC 完成后再发下一帧，反向悬停也从当前边界继续。
function slide(conceal: boolean) {
  stopMotion();
  const id = generation;
  hidden.value = conceal;
  const from = position;
  const startSize = currentSize;
  const resizing = startSize.width !== targetSize.width || startSize.height !== targetSize.height;
  const duration = resizing ? 220 : conceal ? 200 : 160;
  const target = { x: anchor.x + (conceal ? travel : 0), y: anchor.y };
  const start = performance.now();
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  async function step(now: number) {
    if (id !== generation) return;
    const t = reduced ? 1 : clamp((now - start) / duration, 0, 1);
    const ease = 1 - (1 - t) ** 3;
    const lerp = (a: number, b: number) => Math.round(a + (b - a) * ease);
    await setBounds(
      lerp(from.x, target.x), lerp(from.y, target.y),
      lerp(startSize.width, targetSize.width), lerp(startSize.height, targetSize.height),
    ).catch(console.warn);
    if (id === generation) frame = t < 1 ? requestAnimationFrame(step) : 0;
  }
  frame = requestAnimationFrame(step);
}

function enter() {
  hovered = true;
  window.clearTimeout(leaving);
  if (hidden.value && !cfg.value.clickThrough) slide(false);
}

function leave() {
  hovered = false;
  window.clearTimeout(leaving);
  if (dock.value !== "none" && !hidden.value && !cfg.value.clickThrough) {
    leaving = window.setTimeout(() => slide(true), LEAVE_DELAY);
  }
}

function clamp(n: number, min: number, max: number) {
  return Math.max(min, Math.min(n, max));
}

async function place(reason: "restore" | "resize" | "drag") {
  stopMotion();
  const id = generation;
  const c = cfg.value;
  const firstPlace = reason === "restore" && (c.posX == null || c.posY == null);
  const [monitors, actualSize, actual, primary] = await Promise.all([
    availableMonitors(), win.outerSize(), win.outerPosition(),
    firstPlace ? primaryMonitor().catch(() => null) : null,
  ]);
  if (id !== generation || !monitors.length) return;
  position = actual;
  currentSize = actualSize;
  const origin = reason === "restore" ? { x: c.posX ?? actual.x, y: c.posY ?? actual.y }
    : reason === "drag" ? actual : anchor;
  // 在变宽之前选屏，防止靠右的窗口切入相邻屏。主显示器不一定是枚举的第一项。
  const previous = reason === "resize" ? targetSize : actualSize;
  const mon = firstPlace
    ? monitors.find((m) => m.position.x === primary?.position.x && m.position.y === primary?.position.y) ?? monitors[0]
    : nearest(monitors, { x: origin.x + previous.width / 2, y: origin.y + previous.height / 2 });
  const size = reason === "drag" ? actualSize : new PhysicalSize(
    Math.round(props.width * mon.scaleFactor), Math.round(props.height * mon.scaleFactor),
  );
  targetSize = size;
  const { position: area, size: extent } = mon.workArea;
  // 首次启动尚无坐标，保持主屏工作区右上角 24px 留白，直到用户拖动。
  const p = firstPlace || (reason === "resize" && (c.posX == null || c.posY == null))
    ? { x: area.x + extent.width - size.width - 24, y: area.y + 24 }
    : origin;
  const left = mon.position.x;
  const right = left + mon.size.width;
  const y = clamp(p.y, area.y, area.y + extent.height - size.height);
  const freeX = clamp(p.x, area.x, area.x + extent.width - size.width);
  let side: DockSide = firstPlace ? "none" : reason === "restore" ? c.dock : dock.value;
  if (reason === "drag") {
    const threshold = size.width * 0.4;
    side = left - p.x >= threshold ? "left" : p.x + size.width - right >= threshold ? "right" : "none";
  }

  // 只在外侧屏边隐藏，避免把窗口滑进相邻屏幕或盖住另一屏的可点击区域。
  const tab = Math.round(HANDLE * mon.scaleFactor);
  const concealedX = side === "left" ? left - size.width + tab : right - tab;
  if (side !== "none" && monitors.some((other) =>
    other !== mon && other.position.x < concealedX + size.width &&
    other.position.x + other.size.width > concealedX &&
    other.position.y < y + size.height && other.position.y + other.size.height > y
  )) side = "none";
  dock.value = side;
  anchor = { x: side === "left" ? area.x : side === "right" ? area.x + extent.width - size.width : freeX, y };
  travel = concealedX - anchor.x;
  const conceal = side !== "none" && !c.clickThrough && (reason !== "resize" || hidden.value);
  if ((reason === "drag" && conceal) || (reason === "resize" && !document.hidden)) {
    slide(conceal);
    if (!conceal && !hovered) leave();
  } else {
    hidden.value = conceal;
    const x = conceal ? concealedX : anchor.x;
    await setBounds(x, y, size.width, size.height);
    if (id !== generation) return;
    if (!conceal && !hovered) leave();
  }
  // 只保存停稳后的展开位置。悬停、收起、配置广播均不产生位置写入。
  if (reason === "drag" || (reason === "restore" && c.posX != null &&
      (c.posX !== anchor.x || c.posY !== anchor.y || c.dock !== side))) {
    await updateSettings({ widget: { posX: anchor.x, posY: anchor.y, dock: side } });
  }
}

watch([() => props.width, () => props.height, () => cfg.value.clickThrough], () => {
  if (ready.value) void place("resize").catch(console.warn);
});

onMounted(async () => {
  await place("restore").catch(console.warn);
  if (disposed) return;
  ready.value = true;
  unlisten = await win.onMoved(({ payload: p }) => {
    if (frame || (p.x === position.x && p.y === position.y)) return;
    stopMotion();
    position = p;
    dock.value = "none";
    hidden.value = false;
    settling = window.setTimeout(() => void place("drag").catch(console.warn), 240);
  });
  if (disposed) unlisten();
});

onBeforeUnmount(() => {
  disposed = true;
  stopMotion();
  unlisten?.();
});
</script>

<template>
  <div
    class="widget-frame"
    v-widget-drag="cfg.locked"
    :data-edge="hidden ? dock : undefined"
    :style="{ visibility: ready ? 'visible' : 'hidden' }"
    @mouseenter="enter"
    @mouseleave="leave"
  >
    <slot />
  </div>
</template>

<style scoped>
.widget-frame { position: fixed; inset: 0; overflow: hidden; }
.widget-frame[data-edge] :deep(.face) { opacity: 0; pointer-events: none; animation: none; }
.widget-frame[data-edge] :deep(.widget)::after {
  content: "";
  position: absolute;
  top: 50%;
  transform: translateY(-50%);
  height: min(36px, 48%);
  width: 3px;
  border-radius: 3px;
  background: var(--accent);
  box-shadow: 0 0 6px color-mix(in srgb, var(--accent) 50%, transparent);
}
.widget-frame[data-edge="left"] :deep(.widget)::after { right: 3px; }
.widget-frame[data-edge="right"] :deep(.widget)::after { left: 3px; }
@media (prefers-reduced-motion: no-preference) {
  .widget-frame[data-edge] :deep(.widget)::after { animation: edge-glow 2.8s var(--ease) infinite; }
  @keyframes edge-glow {
    50% { opacity: 0.6; transform: translateY(-50%) scaleY(0.84); }
  }
}
</style>
