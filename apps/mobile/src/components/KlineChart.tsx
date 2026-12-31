import { useEffect, useRef } from 'react';
import { CandlestickSeries, createChart, ColorType, LineStyle } from 'lightweight-charts';
import { COPY, type Lang } from '../i18n';
import type { ResolvedTheme } from '../theme';
import type { OhlcvBar } from '../types';

interface Props {
  bars: OhlcvBar[];
  lang: Lang;
  theme: ResolvedTheme;
  entryLow?: number;
  entryHigh?: number;
  stopLoss?: number;
  takeProfit?: number;
}

export function KlineChart({ bars, lang, theme, entryLow, entryHigh, stopLoss, takeProfit }: Props) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const labels = COPY[lang].chartLines;

  useEffect(() => {
    const el = containerRef.current;
    if (!el || bars.length === 0) return;

    const isDark = theme === 'dark';
    const bg = isDark ? '#1c1c1e' : '#ffffff';
    const grid = isDark ? 'rgba(255, 255, 255, 0.06)' : 'rgba(60, 60, 67, 0.08)';
    const border = isDark ? 'rgba(84, 84, 88, 0.45)' : 'rgba(60, 60, 67, 0.18)';
    const textColor = isDark ? 'rgba(235, 235, 245, 0.66)' : 'rgba(60, 60, 67, 0.73)';
    const upColor = isDark ? '#30d158' : '#34c759';
    const downColor = isDark ? '#ff453a' : '#ff3b30';
    const accentColor = isDark ? '#0a84ff' : '#007aff';

    const chart = createChart(el, {
      layout: {
        background: { type: ColorType.Solid, color: bg },
        textColor,
      },
      grid: {
        vertLines: { color: grid },
        horzLines: { color: grid },
      },
      width: el.clientWidth,
      height: 256,
      rightPriceScale: { borderColor: border },
      timeScale: { borderColor: border },
      handleScroll: {
        mouseWheel: true,
        pressedMouseMove: true,
        horzTouchDrag: true,
        vertTouchDrag: false,
      },
      handleScale: {
        axisPressedMouseMove: true,
        mouseWheel: true,
        pinch: true,
      },
    });

    const series = chart.addSeries(CandlestickSeries, {
      upColor,
      downColor,
      borderVisible: false,
      wickUpColor: upColor,
      wickDownColor: downColor,
    });

    series.setData(
      bars.map((b) => ({
        time: b.date,
        open: b.open,
        high: b.high,
        low: b.low,
        close: b.close,
      })),
    );

    if (entryLow) {
      series.createPriceLine({
        price: entryLow,
        color: accentColor,
        lineWidth: 1,
        lineStyle: LineStyle.Dashed,
        title: labels.entryLow,
      });
    }
    if (entryHigh) {
      series.createPriceLine({
        price: entryHigh,
        color: accentColor,
        lineWidth: 1,
        lineStyle: LineStyle.Dashed,
        title: labels.entryHigh,
      });
    }
    if (stopLoss) {
      series.createPriceLine({
        price: stopLoss,
        color: downColor,
        lineWidth: 2,
        lineStyle: LineStyle.Solid,
        title: labels.stopLoss,
      });
    }
    if (takeProfit) {
      series.createPriceLine({
        price: takeProfit,
        color: upColor,
        lineWidth: 2,
        lineStyle: LineStyle.Solid,
        title: labels.target,
      });
    }

    chart.timeScale().fitContent();

    const onResize = () => {
      if (containerRef.current) {
        chart.applyOptions({ width: containerRef.current.clientWidth });
      }
    };
    window.addEventListener('resize', onResize);
    return () => {
      window.removeEventListener('resize', onResize);
      chart.remove();
    };
  }, [bars, labels, theme, entryLow, entryHigh, stopLoss, takeProfit]);

  return (
    <div
      ref={containerRef}
      style={{
        width: '100%',
        borderRadius: 16,
        overflow: 'hidden',
        border: '0.5px solid var(--separator)',
        touchAction: 'pan-y',
      }}
    />
  );
}
