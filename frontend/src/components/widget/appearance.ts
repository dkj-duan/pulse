import type { Sample, WidgetConfig, WidgetMode, WidgetSurface, WidgetTheme, WidgetTick } from "../../types";
import { isDark } from "../../theme";

export const modes: WidgetMode[] = ["card", "pill", "bar", "ring"];
export const surfaces: WidgetSurface[] = ["glass", "frosted", "solid"];
export const styles: WidgetTheme[] = ["auto", "obsidian", "frost", "midnight", "emerald"];
export const tones = {
  obsidian: { panel: "#10141b", text: "#f5f8ff", accent: "#83bcff", second: "#61e1cd" },
  frost: { panel: "#f4f9ff", text: "#101c30", accent: "#115cc7", second: "#006e69" },
  midnight: { panel: "#101936", text: "#ecf2ff", accent: "#9faaff", second: "#65ddff" },
  emerald: { panel: "#05241f", text: "#e0fff3", accent: "#64efbb", second: "#85d5ff" },
};

export function widgetTokens(cfg: WidgetConfig) {
  const style = cfg.themeStyle === "auto" ? (isDark.value ? "obsidian" : "frost") : cfg.themeStyle;
  const light = style === "frost";
  const tone = tones[style];
  const color = cfg.accentColor || tone.accent;
  const [r, g, b] = [1, 3, 5].map(i => parseInt(color.slice(i, i + 2), 16));
  const luma = (299 * r + 587 * g + 114 * b) / 1000;
  // Keep custom white-on-ice and black-on-obsidian accents legible.
  const strength = light ? Math.min(1, 68 / Math.max(1, luma - 22))
    : Math.min(1, 78 / Math.max(1, 240 - luma));
  const ink = strength < 1
    ? `color-mix(in srgb, ${color} ${Math.round(strength * 100)}%, var(--text-1))` : color;
  const opacity = cfg.surface === "glass" ? 0.49 + cfg.opacity * 0.3
    : cfg.surface === "solid" ? 1 : 0.52 + cfg.opacity * 0.43;
  return {
    "--panel": tone.panel, "--text-1": tone.text, "--accent": ink, "--teal": tone.second,
    "--green": light ? "#08784c" : "#64e8a4", "--orange": light ? "#a75408" : "#ffbf69",
    "--red": light ? "#be283f" : "#ff8089", "--opacity": `${opacity * 100}%`,
    "--radius": cfg.mode === "pill" ? "999px" : `${({ sharp: 8, normal: 14, round: 20 })[cfg.radius] * cfg.fontScale}px`,
    "--shine": light ? "28%" : "8%",
  };
}

export const barSlots: Record<string, [string, number]> = {
  cpu: ["CPU", 54], mem: ["MEM", 54], gpu: ["GPU", 54], battery: ["BAT", 54],
  temp: ["TEMP", 68], disk: ["DISK", 60], ping: ["PING", 76], net: ["NET", 94],
};
export const barGap = 14;
export function widgetSize(cfg: WidgetConfig) {
  const { mode, showSpark, fontScale } = cfg;
  const [w, h] = mode === "card" ? [252, 44 + (showSpark ? 62 : 0) + cfg.items.length * 23]
    : mode === "pill" ? [224, showSpark ? 82 : 58]
    : mode === "ring" ? [216, 104]
    : [38 + cfg.barItems.reduce((sum, key) => sum + barGap + barSlots[key][1], 0), 34];
  return { width: Math.ceil(w * fontScale), height: Math.ceil(h * fontScale) };
}

export function toWidgetTick(s: Sample): WidgetTick {
  return {
    ts: s.ts, cpuTotal: s.cpuTotal, memUsed: s.memUsed, memTotal: s.memTotal,
    memPct: s.memTotal ? s.memUsed / s.memTotal * 100 : 0,
    gpuUtil: s.gpu?.util ?? null, gpuTemp: s.gpu?.temp || null,
    gpuName: s.gpu?.name ?? null, gpuCount: s.gpus?.length ?? (s.gpu ? 1 : 0),
    gpuMemPct: s.gpu?.memTotal ? s.gpu.memUsed / s.gpu.memTotal * 100 : null,
    netRxBps: s.nets.reduce((sum, n) => sum + n.rxBps, 0),
    netTxBps: s.nets.reduce((sum, n) => sum + n.txBps, 0),
    diskReadBps: s.diskReadBps, diskWriteBps: s.diskWriteBps, diskActivePct: s.diskActivePct,
    uptimeSecs: s.uptimeSecs, procCount: s.procCount, battery: s.battery, profile: s.profile,
  };
}
