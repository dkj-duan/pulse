import type { Directive } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";

const win = getCurrentWindow();

// 交互控件上按下鼠标不触发拖拽
function isInteractive(e: MouseEvent): boolean {
  const t = e.target as HTMLElement | null;
  return !!t?.closest("button, input, select, textarea, a, .seg, .switch, .theme-seg");
}

function onMousedown(e: MouseEvent): void {
  if (e.button !== 0 || isInteractive(e)) return;
  e.preventDefault();
  // 阻止冒泡到 document，避免 Tauri 注入的 drag-region 脚本重复触发
  e.stopPropagation();
  win.startDragging();
}

function onDblclick(e: MouseEvent): void {
  if (isInteractive(e)) return;
  e.stopPropagation();
  win.toggleMaximize();
}

/**
 * v-drag-region：按下即可拖动窗口，双击切换最大化。
 * 不依赖 Tauri 注入脚本的 e.detail 判定，合成事件与真实点击都有效。
 */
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

/** v-widget-drag：悬浮窗专用，只拖动、不双击最大化 */
export const vWidgetDrag: Directive<HTMLElement> = {
  mounted(el) {
    el.addEventListener("mousedown", (e) => {
      if (e.button !== 0) return;
      const t = e.target as HTMLElement | null;
      if (t?.closest("button")) return;
      e.preventDefault();
      e.stopPropagation();
      win.startDragging();
    });
  },
};
