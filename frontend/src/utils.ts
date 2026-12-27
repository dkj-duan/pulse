import { i18n } from "./i18n";

const SPEED_UNITS = ["B/s", "KB/s", "MB/s", "GB/s"];
const SIZE_UNITS = ["B", "KB", "MB", "GB", "TB", "PB"];

function human(value: number, units: string[], binary = true): string {
  if (!Number.isFinite(value) || value <= 0) return `0 ${units[0]}`;
  const base = binary ? 1024 : 1000;
  let v = value;
  let i = 0;
  while (v >= base && i < units.length - 1) {
    v /= base;
    i++;
  }
  return `${v >= 100 || i === 0 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`;
}

export function fmtSpeed(bps: number): string {
  return human(bps, SPEED_UNITS);
}

export function fmtSpeedCompact(bps: number): string {
  if (!Number.isFinite(bps) || bps <= 0 || bps > 1e14) return "0B/s";
  const units = ["B/s", "K/s", "M/s", "G/s"];
  let v = bps;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 100 || i === 0 ? v.toFixed(0) : v.toFixed(1)}${units[i]}`;
}

export function fmtBytes(bytes: number): string {
  return human(bytes, SIZE_UNITS);
}

export function fmtUptime(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (i18n.locale === "en") {
    if (d > 0) return `${d}d ${h}h ${m}m`;
    if (h > 0) return `${h}h ${m}m`;
    return `${m}m`;
  }
  if (d > 0) return `${d} 天 ${h} 小时 ${m} 分`;
  if (h > 0) return `${h} 小时 ${m} 分`;
  return `${m} 分钟`;
}

export function fmtDurationShort(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${s % 60}s`;
  return `${s}s`;
}

export function pctColor(v: number): string {
  if (v < 50) return "var(--green)";
  if (v < 80) return "var(--orange)";
  return "var(--red)";
}

export function pctHex(v: number, dark = true): string {
  if (v < 50) return dark ? "#3dd080" : "#169457";
  if (v < 80) return dark ? "#e6a43c" : "#c47c14";
  return dark ? "#f0564e" : "#d63f38";
}

export function fmtClock(ts: number): string {
  const d = new Date(ts);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}

export function fmtDateTime(ts: number): string {
  const d = new Date(ts);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

export function fmtMhz(mhz: number): string {
  return mhz >= 1000 ? `${(mhz / 1000).toFixed(2)} GHz` : `${mhz} MHz`;
}

export function parsePort(addr: string): number {
  if (!addr || addr === "—") return 0;
  const idx = addr.lastIndexOf(":");
  if (idx < 0) return 0;
  const n = Number(addr.slice(idx + 1));
  return Number.isFinite(n) ? n : 0;
}
