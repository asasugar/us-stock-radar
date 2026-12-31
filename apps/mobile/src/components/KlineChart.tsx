import { useEffect, useRef } from 'react';
import { CandlestickSeries, createChart, ColorType, LineStyle } from 'lightweight-charts';
import { COPY, type Lang } from '../i18n';
import type { OhlcvBar } from '../types';

interface Props {
  bars: OhlcvBar[];
  lang: Lang;
  entryLow?: number;
  entryHigh?: number;
  stopLoss?: number;
  takeProfit?: number;
}

export function KlineChart({ bars, lang, entryLow, entryHigh, stopLoss, takeProfit }: Props) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const labels = COPY[lang].chartLines;

  useEffect(() => {
    const el = containerRef.current;
    if (!el || bars.length === 0) return;

    const chart = createChart(el, {
      layout: {
        background: { type: ColorType.Solid, color: '#0f172a' },
        textColor: '#94a3b8',
      },
      grid: {
        vertLines: { color: '#1e293b' },
        horzLines: { color: '#1e293b' },
      },
      width: el.clientWidth,
      height: 260,
      rightPriceScale: { borderColor: '#1e293b' },
      timeScale: { borderColor: '#1e293b' },
    });

    const series = chart.addSeries(CandlestickSeries, {
      upColor: '#10b981',
      downColor: '#ef4444',
      borderVisible: false,
      wickUpColor: '#10b981',
      wickDownColor: '#ef4444',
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
        color: '#3b82f6',
        lineWidth: 1,
        lineStyle: LineStyle.Dashed,
        title: labels.entryLow,
      });
    }
    if (entryHigh) {
      series.createPriceLine({
        price: entryHigh,
        color: '#60a5fa',
        lineWidth: 1,
        lineStyle: LineStyle.Dashed,
        title: labels.entryHigh,
      });
    }
    if (stopLoss) {
      series.createPriceLine({
        price: stopLoss,
        color: '#ef4444',
        lineWidth: 2,
        lineStyle: LineStyle.Solid,
        title: labels.stopLoss,
      });
    }
    if (takeProfit) {
      series.createPriceLine({
        price: takeProfit,
        color: '#10b981',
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
  }, [bars, labels, entryLow, entryHigh, stopLoss, takeProfit]);

  return <div ref={containerRef} style={{ width: '100%', borderRadius: 12, overflow: 'hidden' }} />;
}
