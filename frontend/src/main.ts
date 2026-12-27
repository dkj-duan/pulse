import { createApp } from "vue";
import App from "./App.vue";
import { vDragRegion } from "./drag";

createApp(App).directive("drag-region", vDragRegion).mount("#app");
