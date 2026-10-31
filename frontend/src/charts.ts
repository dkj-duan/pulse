import { palette } from "./theme";

export const FONT_MONO =
  '"Cascadia Mono", "Cascadia Code", Consolas, "SF Mono", ui-monospace, monospace';

export interface LineSeries {
  name: string;
  color: string;
  area?: boolean;
  /** 峰值/次要系列用细虚线，主系列实线 */
  dashed?: boolean;
  data: [number, number][];
}

export interface LineOpts {
  yMax?: number | null;
  fmt?: (v: number) => string;
  small?: boolean;
  /** 入场/更新动画：只给低频刷新的历史图开，每秒更新的实时图必须保持 false（防闪烁） */
  animate?: boolean;
}

/** 统一的仪器风折线图（时间轴，跟随主题）：
    直线（不做平滑美化）、细实线、扁平底色、点状网格、等宽轴标 */
export function makeLineOption(
  series: LineSeries[],
  opts: LineOpts = {}
): Record<string, unknown> {
  const p = palette.value;
  const fmt = opts.fmt ?? ((v: number) => v.toFixed(0));
  return {
    animation: opts.animate === true,
    animationDuration: 400,
    animationEasing: "linear",
    animationDurationUpdate: 400,
    animationEasingUpdate: "linear",
    grid: { left: 4, right: 10, top: opts.small ? 8 : 26, bottom: 0, containLabel: true },
    tooltip: {
      trigger: "axis",
      transitionDuration: 0.15,
      backgroundColor: p.tooltipBg,
      borderColor: p.tooltipBorder,
      borderWidth: 1,
      textStyle: { color: p.tooltipText, fontSize: 11, fontFamily: FONT_MONO },
      padding: [6, 10],
      extraCssText: "border-radius: 6px; box-shadow: 0 4px 14px rgba(0,0,0,0.22);",
      valueFormatter: (v: unknown) => (typeof v === "number" ? fmt(v) : "-"),
    },
    axisPointer: {
      type: "line",
      lineStyle: { color: p.axisPointer, width: 1 },
      label: { show: false },
    },
    legend:
      series.length > 1
        ? {
            top: 0,
            right: 0,
            icon: "rect",
            itemWidth: 10,
            itemHeight: 3,
            itemGap: 14,
            textStyle: { color: p.text, fontSize: 10.5, fontFamily: FONT_MONO },
          }
        : undefined,
    xAxis: {
      type: "time",
      axisLine: { show: false },
      axisTick: { show: false },
      axisLabel: {
        show: !opts.small,
        color: p.textFaint,
        fontSize: 9.5,
        fontFamily: FONT_MONO,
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
      splitNumber: 3,
      axisLabel: {
        color: p.textFaint,
        fontSize: 9.5,
        fontFamily: FONT_MONO,
        formatter: (v: number) => fmt(v),
      },
      splitLine: { lineStyle: { color: p.grid, type: "dotted" } },
    },
    series: series.map((s) => ({
      name: s.name,
      type: "line",
      data: s.data,
      smooth: false,
      symbol: "none",
      lineStyle: {
        width: s.dashed ? 1.2 : 1.6,
        color: s.color,
        type: s.dashed ? [3, 3] : "solid",
      },
      itemStyle: { color: s.color },
      /* 单系列才铺底色；多系列铺底会糊 */
      areaStyle:
        s.area && series.length === 1
          ? { color: `${s.color}14`, origin: "start" }
          : undefined,
      sampling: "lttb",
      emphasis: { disabled: true },
    })),
  };
}
