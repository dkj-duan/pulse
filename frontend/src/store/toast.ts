import { reactive } from "vue";

export type ToastKind = "info" | "success" | "warn" | "error";

export interface ToastItem {
  id: number;
  kind: ToastKind;
  title: string;
  detail?: string;
  durationMs: number;
}

export const toastState = reactive<{
  items: ToastItem[];
}>({
  items: [],
});

let seq = 1;
const timers = new Map<number, number>();

export function dismissToast(id: number): void {
  const timer = timers.get(id);
  if (timer != null) {
    window.clearTimeout(timer);
    timers.delete(id);
  }
  const idx = toastState.items.findIndex((x) => x.id === id);
  if (idx >= 0) toastState.items.splice(idx, 1);
}

export function pushToast(
  title: string,
  opts?: { kind?: ToastKind; detail?: string; durationMs?: number }
): number {
  const id = seq++;
  const durationMs = opts?.durationMs ?? 3200;
  toastState.items.push({
    id,
    kind: opts?.kind ?? "info",
    title,
    detail: opts?.detail,
    durationMs,
  });
  if (toastState.items.length > 4) {
    const oldest = toastState.items[0];
    if (oldest) dismissToast(oldest.id);
  }
  const timer = window.setTimeout(() => dismissToast(id), durationMs);
  timers.set(id, timer);
  return id;
}
