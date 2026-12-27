<script setup lang="ts">
import { AnimatePresence, motion, useReducedMotion } from "motion-v";
import { dismissToast, toastState } from "../../store/toast";
const reduced = useReducedMotion();
</script>

<template>
  <Teleport to="body">
    <div class="toast-stack" aria-live="polite">
      <AnimatePresence>
        <motion.div
          v-for="item in toastState.items"
          :key="item.id"
          class="toast"
          :class="item.kind"
          :initial="{ opacity: 0, y: 16, scale: 0.96 }"
          :animate="{ opacity: 1, y: 0, scale: 1 }"
          :exit="{ opacity: 0, x: 24, scale: 0.96 }"
          :transition="reduced ? { duration: 0 } : { type: 'spring', stiffness: 460, damping: 34 }"
          @click="dismissToast(item.id)"
        >
          <span class="toast-dot"></span>
          <div class="toast-body">
            <div class="toast-title">{{ item.title }}</div>
            <div v-if="item.detail" class="toast-detail mono">{{ item.detail }}</div>
          </div>
          <span
            class="toast-life"
            :style="{ animationDuration: `${item.durationMs}ms` }"
          ></span>
        </motion.div>
      </AnimatePresence>
    </div>
  </Teleport>
</template>

<style scoped>
.toast-stack {
  position: fixed;
  right: 18px;
  bottom: 18px;
  z-index: 80;
  display: flex;
  flex-direction: column;
  gap: 8px;
  pointer-events: none;
  max-width: 340px;
}
.toast {
  position: relative;
  overflow: hidden;
  pointer-events: auto;
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 9px 12px 10px;
  border-radius: 8px;
  border: 1px solid var(--line-strong);
  background: var(--bg-elevated);
  color: var(--text-1);
  box-shadow: 0 8px 20px color-mix(in srgb, var(--text-1) 10%, transparent);
  cursor: pointer;
}
.toast-dot {
  width: 7px;
  height: 7px;
  margin-top: 4px;
  border-radius: 50%;
  flex: 0 0 auto;
  background: var(--accent);
}
.toast.success .toast-dot { background: var(--green); }
.toast.warn .toast-dot { background: var(--orange); }
.toast.error .toast-dot { background: var(--red); }

.toast-body {
  min-width: 0;
  flex: 1;
}
.toast-title {
  font-size: 12px;
  font-weight: 600;
  line-height: 1.35;
}
.toast-detail {
  margin-top: 2px;
  font-size: 10.5px;
  color: var(--text-2);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.toast-life {
  position: absolute;
  left: 0;
  bottom: 0;
  height: 2px;
  width: 100%;
  transform-origin: left center;
  background: var(--accent);
  opacity: 0.65;
  animation: life-shrink linear forwards;
}
.toast.success .toast-life { background: var(--green); }
.toast.warn .toast-life { background: var(--orange); }
.toast.error .toast-life { background: var(--red); }

@keyframes life-shrink {
  from { transform: scaleX(1); }
  to { transform: scaleX(0); }
}
</style>
