import { ref, watch, type Ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { DEFAULT_WIDGET_CONFIG } from "../../store/settings";
import type { WidgetConfig } from "../../types";

// These metrics are outside WidgetTick. Probe only for the visible layout.
export function useWidgetReadings(cfg: Readonly<Ref<WidgetConfig>>, preview = false) {
  const ping = ref<number | null>(null);
  const hz = ref<number | null>(null);
  watch(() => {
    const { mode, items, barItems, pingHost } = cfg.value;
    const visible = (mode === "card" && items.includes("ping")) || (mode === "bar" && barItems.includes("ping"));
    return visible ? pingHost || DEFAULT_WIDGET_CONFIG.pingHost : null;
  },
    (host, _, cleanup) => {
      ping.value = null;
      if (!host) return;
      let expired = false;
      let pending = false;
      async function probe() {
        if (pending) return;
        pending = true;
        const ms = await invoke<number | null>("ping_latency", { host }).catch(() => null);
        if (!expired) ping.value = ms;
        pending = false;
      }
      void probe();
      // The desktop owns recurring probes. The studio samples once when
      // opened or when the target changes, even if the desktop is hidden.
      const timer = preview ? undefined : window.setInterval(probe, 4000);
      cleanup(() => {
        expired = true;
        window.clearInterval(timer);
      });
    }, { immediate: true });

  watch(() => cfg.value.mode === "card" && cfg.value.items.includes("hz"), (enabled, _, cleanup) => {
    hz.value = null;
    if (!enabled) return;
    let expired = false;
    cleanup(() => { expired = true; });
    void invoke<number | null>("get_refresh_rate").then((rate) => {
      if (!expired) hz.value = rate;
    }).catch(console.warn);
  }, { immediate: true });
  return { ping, hz };
}
