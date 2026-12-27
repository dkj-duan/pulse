import type { Directive } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";

const win = getCurrentWindow();

function isInteractive(e: MouseEvent): boolean {
  const t = e.target as HTMLElement | null;
  return !!t?.closest(
    "button, input, select, textarea, a, .seg, .switch, .theme-seg, [data-no-drag]"
  );
}

function onMousedown(e: MouseEvent): void {
  if (e.button !== 0 || isInteractive(e)) return;
  e.preventDefault();
  e.stopPropagation();
  void win.startDragging().catch(() => {});
}

function onDblclick(e: MouseEvent): void {
  if (isInteractive(e)) return;
  e.stopPropagation();
  void win.toggleMaximize().catch(() => {});
}

export const vDragRegion: Directive<HTMLElement> = {
  mounted(el) {
    el.addEventListener("mousedown", onMousedown);
    el.addEventListener("dblclick", onDblclick);
  },
  unmounted(el) {
    el.removeEventListener("mousedown", onMousedown);
    el.removeEventListener("dblclick", onDblclick);
  },
};

export const vWidgetDrag: Directive<HTMLElement, boolean | undefined> = {
  mounted(el, binding) {
    const handler = (e: MouseEvent) => {
      if (e.button !== 0) return;
      if ((el as HTMLElement & { __dragLocked?: boolean }).__dragLocked) return;
      if (isInteractive(e)) return;
      e.preventDefault();
      e.stopPropagation();
      void win.startDragging().catch(() => {});
    };
    (el as HTMLElement & { __dragLocked?: boolean; __dragHandler?: (e: MouseEvent) => void }).__dragLocked =
      Boolean(binding.value);
    (el as HTMLElement & { __dragHandler?: (e: MouseEvent) => void }).__dragHandler = handler;
    el.addEventListener("mousedown", handler);
  },
  updated(el, binding) {
    (el as HTMLElement & { __dragLocked?: boolean }).__dragLocked = Boolean(binding.value);
  },
  unmounted(el) {
    const h = (el as HTMLElement & { __dragHandler?: (e: MouseEvent) => void }).__dragHandler;
    if (h) el.removeEventListener("mousedown", h);
  },
};
