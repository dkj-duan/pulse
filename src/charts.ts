import { palette } from "./theme";

export interface LineSeries {
  name: string;
  color: string;
  area?: boolean;
  data: [number, number][];
}

export interface LineOpts {
  yMax?: number | null;
  fmt?: (v: number) => string;
  small?: boolean;
}

/** macOS 风格面积渐变 */
function areaGradient(color: string) {
  return {
    type: "linear" as const,
    x: 0,
    y: 0,
    x2: 0,
    y2: 1,
    colorStops: [
      { offset: 0, color: `${color}40` },
      { offset: 1, color: `${color}00` },
    ],
  };
}

/** 统一的 macOS 风格实时折线图（时间轴，跟随主题） */
export function makeLineOption(
  series: LineSeries[],
  opts: LineOpts = {}
): Record<string, unknown> {
  const p = palette.value;
  const fmt = opts.fmt ?? ((v: number) => v.toFixed(0));
  return {
    animation: false,
    grid: { left: 6, right: 12, top: opts.small ? 10 : 30, bottom: 2, containLabel: true },
    tooltip: {
      trigger: "axis",
      backgroundColor: p.tooltipBg,
      borderColor: p.tooltipBorder,
      textStyle: { color: p.tooltipText, fontSize: 12 },
      padding: [8, 12],
      extraCssText: "backdrop-filter: blur(20px); border-radius: 10px; box-shadow: 0 8px 32px rgba(0,0,0,0.18);",
      valueFormatter: (v: unknown) => (typeof v === "number" ? fmt(v) : "-"),
    },
    legend:
      series.length > 1
        ? {
            top: 0,
            right: 0,
            icon: "circle",
            itemWidth: 7,
            itemHeight: 7,
            itemGap: 16,
            textStyle: { color: p.text, fontSize: 11 },
          }
        : undefined,
    xAxis: {
      type: "time",
      axisLine: { show: false },
      axisTick: { show: false },
      axisLabel: {
        show: !opts.small,
        color: p.textFaint,
        fontSize: 10,
        hideOverlap: true,
        formatter: {
          millisecond: "{HH}:{mm}:{ss}",
          second: "{HH}:{mm}:{ss}",
          minute: "{HH}:{mm}",
          hour: "{HH}:{mm}",
          day: "{MM}-{dd}",
        },
      },
      splitLine: { show: false },
    },
    yAxis: {
      type: "value",
      max: opts.yMax ?? null,
      splitNumber: 4,
      axisLabel: { color: p.textFaint, fontSize: 10, formatter: (v: number) => fmt(v) },
      splitLine: { lineStyle: { color: p.grid } },
    },
    series: series.map((s) => ({
      name: s.name,
      type: "line",
      data: s.data,
      smooth: 0.35,
      symbol: "none",
      lineStyle: { width: 2, color: s.color },
      itemStyle: { color: s.color },
      areaStyle: s.area ? areaGradient(s.color) : undefined,
      sampling: "lttb",
    })),
  };
}

/** 百分比环形仪表（macOS 活动监视器风格） */
export function makeGaugeOption(
  pct: number,
  color: string,
  label: string
): Record<string, unknown> {
  const p = palette.value;
  return {
    animation: false,
    series: [
      {
        type: "gauge",
        startAngle: 90,
        endAngle: -270,
        radius: "92%",
        center: ["50%", "50%"],
        pointer: { show: false },
        progress: {
          show: true,
          roundCap: true,
          itemStyle: { color },
        },
        axisLine: {
          roundCap: true,
          lineStyle: { width: 10, color: [[1, "rgba(120,120,128,0.2)"]] },
        },
        splitLine: { show: false },
        axisTick: { show: false },
        axisLabel: { show: false },
        title: { show: true, offsetCenter: [0, "34%"], color: p.text, fontSize: 11 },
        detail: {
          fontSize: 21,
          fontWeight: 700,
          color: p.tooltipText,
          offsetCenter: [0, "-2%"],
          formatter: () => `${pct.toFixed(1)}%`,
        },
        data: [{ value: Math.max(0, Math.min(100, pct)), name: label }],
      },
    ],
  };
}
