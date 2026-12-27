import { reactive } from "vue";
import type { PageId } from "../types";

export interface ProcessDrillTarget {
  pid?: number;
  search?: string;
  sortBy?: "cpu" | "mem" | "disk" | "net";
  nonce: number;
}

export const navState = reactive<{
  page: PageId;
  sidebarCollapsed: boolean;
  cmdOpen: boolean;
  processDrill: ProcessDrillTarget | null;
}>({
  page: "overview",
  sidebarCollapsed: localStorage.getItem("pulse-sidebar-collapsed") === "1",
  cmdOpen: false,
  processDrill: null,
});

export function goPage(page: PageId): void {
  navState.page = page;
}

export function toggleSidebar(): void {
  navState.sidebarCollapsed = !navState.sidebarCollapsed;
  try {
    localStorage.setItem("pulse-sidebar-collapsed", navState.sidebarCollapsed ? "1" : "0");
  } catch {
    // ignore
  }
}

export function drillToProcess(opts: {
  pid?: number;
  search?: string;
  sortBy?: "cpu" | "mem" | "disk" | "net";
}): void {
  navState.processDrill = {
    ...opts,
    nonce: Date.now() + Math.random(),
  };
  navState.page = "process";
}

export function clearProcessDrill(): void {
  navState.processDrill = null;
}

export function openCommandPalette(): void {
  navState.cmdOpen = true;
}

export function closeCommandPalette(): void {
  navState.cmdOpen = false;
}
