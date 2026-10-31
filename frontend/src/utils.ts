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

export function fmtBytes(bytes: number): string {
  return human(bytes, SIZE_UNITS);
}

export function fmtUptime(secs: number): string {
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  if (i18n.locale === "en") {
    if (d > 0) return `${d}d ${h}h ${m}m`;
    if (h > 0) return `${h}h ${m}m`;
    return `${m}m`;
  }
  if (d > 0) return `${d} 天 ${h} 小时 ${m} 分`;
  if (h > 0) return `${h} 小时 ${m} 分`;
  return `${m} 分钟`;
}

export function pctColor(v: number): string {
  // 占用等级：绿 / 橙 / 红，深浅两套主题下都可读
  if (v < 50) return "#42c878";
  if (v < 80) return "#e0a23c";
  return "#e5544b";
}

export function fmtClock(ts: number): string {
  const d = new Date(ts);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}

export function fmtMhz(mhz: number): string {
  return mhz >= 1000 ? `${(mhz / 1000).toFixed(2)} GHz` : `${mhz} MHz`;
}
