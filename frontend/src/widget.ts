import { createApp } from "vue";
import WidgetView from "./components/WidgetView.vue";
import { vWidgetDrag } from "./drag";

createApp(WidgetView).directive("widget-drag", vWidgetDrag).mount("#app");
