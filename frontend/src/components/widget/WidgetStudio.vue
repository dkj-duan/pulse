<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { latest } from "../../store/telemetry";
import { t } from "../../i18n";
import type { WidgetConfig, WidgetRadius } from "../../types";
import Seg from "../Seg.vue";
import { useWidgetReadings } from "./useWidgetReadings";
import WidgetFace from "./WidgetFace.vue";
import { modes, styles, surfaces, tones, toWidgetTick, widgetSize, widgetTokens } from "./appearance";

const props = defineProps<{ cfg: WidgetConfig }>();
const emit = defineEmits<{ change: [Partial<WidgetConfig>] }>();
const wallpaper = ref<"light" | "dark" | "color">("color");
const options = <T extends string>(group: string, values: T[]) =>
  values.map(value => ({ value, label: t(`set.${group}.${value}`) }));
const layouts = computed(() => options("widgetMode", modes));
const materials = computed(() => options("surface", surfaces));
const corners = computed(() => options<WidgetRadius>("radius", ["sharp", "normal", "round"]));
const backgrounds = computed(() => options<"light" | "dark" | "color">("wallpaper", ["light", "dark", "color"]));
const palettes = computed(() => options("tone", styles).map(opt => ({
  ...opt,
  swatch: opt.value === "auto" ? "linear-gradient(120deg, #f4f9ff 50%, #10141b 50%)"
    : `linear-gradient(135deg, ${tones[opt.value].panel} 35%, ${tones[opt.value].accent})`,
})));
const accents = ["#488fff", "#916dff", "#ed75a2", "#ff9f43", "#26bf89", "#20b8c6"];
const tint = ref("");
const live = computed(() => tint.value ? { ...props.cfg, accentColor: tint.value } : props.cfg);
const { ping, hz } = useWidgetReadings(live, true);
const currentColor = computed(() => props.cfg.accentColor || widgetTokens(props.cfg)["--accent"]);
const tick = computed(() => latest.value ? toWidgetTick(latest.value) : null);
const stage = ref<HTMLDivElement>();
const width = ref(0);
const size = computed(() => widgetSize(props.cfg));
const fit = computed(() => Math.min(1, (width.value || 320) / size.value.width));
const observer = new ResizeObserver(([entry]) => { width.value = entry.contentRect.width; });
onMounted(() => { if (stage.value) observer.observe(stage.value); });
onBeforeUnmount(() => observer.disconnect());

function commitColor(accentColor: string) {
  tint.value = "";
  emit("change", { accentColor });
}
</script>

<template>
  <div class="studio">
    <div class="stage" :class="wallpaper">
      <div ref="stage" class="sample" :style="{ minHeight: Math.max(222, size.height * fit + 24) + 'px' }">
        <div class="model" inert :style="{ width: size.width + 'px', height: size.height + 'px', zoom: fit }">
          <WidgetFace preview :cfg="live" :tick="tick" :ping="ping" :hz="hz" />
        </div>
      </div>
      <Seg v-model="wallpaper" :options="backgrounds" role="group" :aria-label="t('set.wallpaper')" />
    </div>
    <div class="choices">
      <div>
        {{ t("set.widgetMode") }}
        <Seg :model-value="cfg.mode" :options="layouts" @update:model-value="emit('change', { mode: $event })" />
      </div>
      <div>
        {{ t("set.surface") }}
        <Seg :model-value="cfg.surface" :options="materials" @update:model-value="emit('change', { surface: $event })" />
      </div>
      <div>
        {{ t("set.tone") }}
        <Seg :model-value="cfg.themeStyle" :options="palettes" @update:model-value="emit('change', { themeStyle: $event })" />
      </div>
      <div>
        {{ t("set.accent") }}
        <div class="colors">
          <button v-for="color in accents" :key="color" :title="color" :aria-label="color"
            :aria-pressed="live.accentColor.toLowerCase() === color" :style="{ background: color }"
            @click="commitColor(color)" />
          <label class="picker" :title="t('set.customColor')" :style="live.accentColor && !accents.includes(live.accentColor)
            ? { boxShadow: '0 0 0 2px ' + live.accentColor } : undefined">
            <input type="color" :aria-label="t('set.customColor')" :value="currentColor"
              @input="tint = ($event.target as HTMLInputElement).value"
              @change="commitColor(($event.target as HTMLInputElement).value)" />
            <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.6">
              <path d="M8 2v12M2 8h12" />
            </svg>
          </label>
          <button class="btn ghost" :disabled="!live.accentColor" @click="commitColor('')">
            {{ t("set.defaultColor") }}
          </button>
        </div>
      </div>
      <div v-if="cfg.mode !== 'pill'">
        {{ t("set.radius") }}
        <Seg :model-value="cfg.radius" :options="corners" @update:model-value="emit('change', { radius: $event })" />
      </div>
    </div>
  </div>
</template>

<style scoped>
.studio { display: grid; grid-template-columns: minmax(268px, 2fr) minmax(438px, 3fr); gap: 20px; padding: 6px 0 16px; }
.stage {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  border-radius: 10px;
  padding: 5px 12px 12px;
  overflow: hidden;
  box-shadow: inset 0 0 0 1px var(--line);
}
.stage.color {
  background: radial-gradient(ellipse at 12% 116%, #183b72 8%, transparent 57%),
    radial-gradient(ellipse at 85% -40%, #ffb692 4%, transparent 60%),
    linear-gradient(137deg, #4775c2 12%, #95d4eb 46%, #8274c1 46.3%, #3a437e 91%);
}
.stage.dark { background: linear-gradient(135deg, #0b1224, #28324a 62%, #1c2437 62%, #0e121b); }
.stage.light { background: linear-gradient(140deg, #cad8eb, #f7fbff 45%, #dce7f1 45%, #f1f8fb); }
.sample { display: grid; place-items: center; width: 100%; flex: 1; }
.model { position: relative; }
.choices { display: flex; flex-direction: column; padding-top: 12px; }
.choices > div { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 47px; }
.choices > div + div { border-top: 1px solid var(--line); }
.colors { display: flex; align-items: center; gap: 10px; }
.colors button:not(.btn), .picker {
  cursor: pointer;
  position: relative;
  display: grid;
  place-items: center;
  border-radius: 50%;
  width: 18px;
  height: 18px;
  padding: 0;
  border: 1px solid var(--line);
}
.colors button[aria-pressed=true] { outline: 1px solid var(--text-1); outline-offset: 2px; }
.colors button:hover, .picker:is(:focus-within,:hover) { outline: 1px solid var(--accent); outline-offset: 2px; }
.picker { background: var(--bg-inset); color: var(--text-1); }
.picker input { position: absolute; inset: 0; width: 100%; height: 100%; opacity: 0; cursor: pointer; }
.colors .btn { font-size: 11.5px; padding: 4px; }
@media (max-width: 1150px) {
  .studio { gap: 12px; grid-template-columns: minmax(242px, 2fr) minmax(396px, 3fr); }
  .choices :deep(.seg button) { padding-inline: 5px; }
}
</style>
