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
  axisPointer: string;
  tooltipBg: string;
  tooltipBorder: string;
  tooltipText: string;
  blue: string;
  green: string;
  orange: string;
  pink: string;
  teal: string;
}

const lightPalette: ChartPalette = {
  text: "#5b636c",
  textFaint: "#9aa2aa",
  grid: "#dcdad3",
  axisPointer: "#b6b4ac",
  tooltipBg: "#ffffff",
  tooltipBorder: "#cfcdc5",
  tooltipText: "#1b1e22",
  blue: "#1c6fd6",
  green: "#1d9a5b",
  orange: "#b97a17",
  pink: "#d5423a",
  teal: "#0e9494",
};

const darkPalette: ChartPalette = {
  text: "#9aa3ad",
  textFaint: "#626c76",
  grid: "#2b323a",
  axisPointer: "#4a545e",
  tooltipBg: "#1d2227",
  tooltipBorder: "#3a434c",
  tooltipText: "#e3e6ea",
  blue: "#4da3ff",
  green: "#42c878",
  orange: "#e0a23c",
  pink: "#e5544b",
  teal: "#3ac0c0",
};

/** ECharts 不能用 CSS 变量，这里给一份跟随主题的具体色值 */
export const palette = computed<ChartPalette>(() =>
  isDark.value ? darkPalette : lightPalette
);
