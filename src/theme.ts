import { computed, reactive, watchEffect } from "vue";

export type ThemeMode = "auto" | "light" | "dark";

const stored = localStorage.getItem("pulse-theme") as ThemeMode | null;

export const theme = reactive({
  mode: stored ?? "auto",
  systemDark: window.matchMedia("(prefers-color-scheme: dark)").matches,
});

window
  .matchMedia("(prefers-color-scheme: dark)")
  .addEventListener("change", (e) => {
    theme.systemDark = e.matches;
  });

export const isDark = computed(() =>
  theme.mode === "auto" ? theme.systemDark : theme.mode === "dark"
);

export function setMode(mode: ThemeMode): void {
  theme.mode = mode;
  localStorage.setItem("pulse-theme", mode);
}

watchEffect(() => {
  document.documentElement.dataset.theme = isDark.value ? "dark" : "light";
});

export interface ChartPalette {
  text: string;
  textFaint: string;
  grid: string;
  tooltipBg: string;
  tooltipBorder: string;
  tooltipText: string;
  blue: string;
  green: string;
  orange: string;
  pink: string;
  purple: string;
}

const lightPalette: ChartPalette = {
  text: "#8e8e93",
  textFaint: "#aeaeb2",
  grid: "rgba(0,0,0,0.06)",
  tooltipBg: "rgba(255,255,255,0.95)",
  tooltipBorder: "rgba(0,0,0,0.1)",
  tooltipText: "#1d1d1f",
  blue: "#007aff",
  green: "#34c759",
  orange: "#ff9500",
  pink: "#ff2d55",
  purple: "#af52de",
};

const darkPalette: ChartPalette = {
  text: "#98989d",
  textFaint: "#636366",
  grid: "rgba(255,255,255,0.08)",
  tooltipBg: "rgba(28,28,30,0.94)",
  tooltipBorder: "rgba(255,255,255,0.14)",
  tooltipText: "#f5f5f7",
  blue: "#0a84ff",
  green: "#30d158",
  orange: "#ff9f0a",
  pink: "#ff375f",
  purple: "#bf5af2",
};

/** ECharts 不能用 CSS 变量，这里给一份跟随主题的具体色值 */
export const palette = computed<ChartPalette>(() =>
  isDark.value ? darkPalette : lightPalette
);
