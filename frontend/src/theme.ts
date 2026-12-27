import { computed, reactive, watchEffect } from "vue";
import type { ThemeMode } from "./types";

export type { ThemeMode };

const STORAGE_KEY = "pulse-theme";
const initial = (localStorage.getItem(STORAGE_KEY) as ThemeMode | null) ?? "auto";

export const theme = reactive({
  mode: initial as ThemeMode,
  systemDark:
    typeof window !== "undefined"
      ? window.matchMedia("(prefers-color-scheme: dark)").matches
      : true,
});

if (typeof window !== "undefined") {
  window
    .matchMedia("(prefers-color-scheme: dark)")
    .addEventListener("change", (e) => {
      theme.systemDark = e.matches;
    });
}

export const isDark = computed(() =>
  theme.mode === "auto" ? theme.systemDark : theme.mode === "dark"
);

export function applyThemeMode(mode: ThemeMode): void {
  if (theme.mode === mode) return;
  theme.mode = mode;
  try {
    localStorage.setItem(STORAGE_KEY, mode);
  } catch {
    // ignore
  }
}

export function setMode(mode: ThemeMode): void {
  applyThemeMode(mode);
}

watchEffect(() => {
  if (typeof document !== "undefined") {
    document.documentElement.dataset.theme = isDark.value ? "dark" : "light";
  }
});

export interface ChartPalette {
  bg: string;
  text: string;
  textFaint: string;
  grid: string;
  axisPointer: string;
  tooltipBg: string;
  tooltipBorder: string;
  tooltipText: string;
  accent: string;
  blue: string;
  green: string;
  orange: string;
  red: string;
  pink: string;
  teal: string;
  purple: string;
}

const lightPalette: ChartPalette = {
  bg: "#ffffff",
  text: "#4e5660",
  textFaint: "#8b949e",
  grid: "#e3e1da",
  axisPointer: "#9aa2aa",
  tooltipBg: "rgba(255, 255, 255, 0.96)",
  tooltipBorder: "#d0cec6",
  tooltipText: "#16191d",
  accent: "#1b6be0",
  blue: "#1b6be0",
  green: "#169457",
  orange: "#c47c14",
  red: "#d63f38",
  pink: "#cc446b",
  teal: "#0c8f8f",
  purple: "#7c52d6",
};

const darkPalette: ChartPalette = {
  bg: "#15181d",
  text: "#98a2ae",
  textFaint: "#5f6975",
  grid: "#232830",
  axisPointer: "#4c5664",
  tooltipBg: "rgba(21, 24, 29, 0.96)",
  tooltipBorder: "#343c47",
  tooltipText: "#e6eaef",
  accent: "#4da3ff",
  blue: "#4da3ff",
  green: "#3dd080",
  orange: "#e6a43c",
  red: "#f0564e",
  pink: "#e6678d",
  teal: "#39c4c4",
  purple: "#a282ff",
};

export const palette = computed<ChartPalette>(() =>
  isDark.value ? darkPalette : lightPalette
);
