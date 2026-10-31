import { createApp } from "vue";
import App from "./App.vue";
import WidgetView from "./components/WidgetView.vue";
import { vDragRegion, vWidgetDrag } from "./drag";

const isWidget =
  new URLSearchParams(window.location.search).get("view") === "widget";

if (isWidget) {
  document.documentElement.style.background = "transparent";
  document.body.style.background = "transparent";
  createApp(WidgetView).directive("widget-drag", vWidgetDrag).mount("#app");
} else {
  createApp(App).directive("drag-region", vDragRegion).mount("#app");
}
