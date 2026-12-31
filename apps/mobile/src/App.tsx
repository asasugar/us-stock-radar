import { useEffect, useState } from 'react';
import { KlineChart } from './components/KlineChart';
import type { DecisionAction, DecisionCard, OhlcvBar } from './types';

const ACTION_LABELS: Record<DecisionAction, string> = {
  BUY: '🟢 可分批建仓',
  WAIT_PULLBACK: '🟡 等待回踩',
  SELL_REDUCE: '🔴 减仓/止损',
  AVOID: '⛔ 暂回避',
};

const ACTION_COLORS: Record<DecisionAction, string> = {
  BUY: '#10b981',
  WAIT_PULLBACK: '#f59e0b',
  SELL_REDUCE: '#ef4444',
  AVOID: '#ef4444',
};

export function App() {
  const [serverUrl, setServerUrl] = useState(() => localStorage.getItem('radar_server_url') || '');
  const [token, setToken] = useState(() => localStorage.getItem('radar_token') || '');
  const [showSettings, setShowSettings] = useState(false);

  const [symbol, setSymbol] = useState('NVDA');
  const [watchlist, setWatchlist] = useState<string[]>(['NVDA', 'AAPL', 'MSFT', 'TSLA', 'QQQ']);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [card, setCard] = useState<DecisionCard | null>(null);
  const [bars, setBars] = useState<OhlcvBar[]>([]);

  const base = serverUrl.trim().replace(/\/$/, '');
  const authHeaders = (): Record<string, string> => {
    const h: Record<string, string> = { 'Content-Type': 'application/json' };
    if (token.trim()) h['X-Radar-Token'] = token.trim();
    return h;
  };

  useEffect(() => {
    fetch(`${base}/api/watchlist`, { headers: authHeaders() })
      .then((r) => (r.ok ? r.json() : null))
      .then((items: Array<{ symbol: string }> | null) => {
        if (items && items.length > 0) setWatchlist(items.map((i) => i.symbol));
      })
      .catch(() => {});
  }, [base, token]);

  async function runAnalyze(target: string) {
    const clean = target.trim().toUpperCase();
    if (!clean) return;
    setSymbol(clean);
    setLoading(true);
    setError(null);
    try {
      const [cardRes, chartRes] = await Promise.all([
        fetch(`${base}/api/analyze/${encodeURIComponent(clean)}`, {
          method: 'POST',
          headers: authHeaders(),
        }),
        fetch(`${base}/api/chart/${encodeURIComponent(clean)}?range=6mo`, {
          headers: authHeaders(),
        }),
      ]);
      if (!cardRes.ok) throw new Error(`分析接口 HTTP ${cardRes.status}`);
      const cardData: DecisionCard = await cardRes.json();
      setCard(cardData);
      if (chartRes.ok) {
        const chartData = await chartRes.json();
        setBars(chartData.bars || []);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  function saveSettings() {
    localStorage.setItem('radar_server_url', serverUrl.trim());
    localStorage.setItem('radar_token', token.trim());
    setShowSettings(false);
  }

  return (
    <div style={{ maxWidth: 680, margin: '0 auto', padding: '16px 14px 48px', fontFamily: '-apple-system, BlinkMacSystemFont, sans-serif' }}>
      <header style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 14 }}>
        <h1 style={{ fontSize: 18, margin: 0 }}>US Stock Radar</h1>
        <button
          onClick={() => setShowSettings((v) => !v)}
          style={{ background: '#1f2937', color: '#e5e7eb', border: 'none', borderRadius: 8, padding: '7px 12px', cursor: 'pointer' }}
        >
          VPS 设置
        </button>
      </header>

      {showSettings && (
        <div style={{ background: '#111827', border: '1px solid #1f2937', borderRadius: 12, padding: 14, marginBottom: 12 }}>
          <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 6 }}>VPS 后端地址（本地开发留空走代理；打包 APK 填 https://你的域名）</div>
          <input
            value={serverUrl}
            onChange={(e) => setServerUrl(e.target.value)}
            placeholder="https://stock.yourdomain.com"
            style={{ width: '100%', padding: 10, borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', marginBottom: 8, boxSizing: 'border-box' }}
          />
          <input
            value={token}
            onChange={(e) => setToken(e.target.value)}
            placeholder="X-Radar-Token（可选）"
            style={{ width: '100%', padding: 10, borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', marginBottom: 10, boxSizing: 'border-box' }}
          />
          <button
            onClick={saveSettings}
            style={{ background: '#3b82f6', color: '#fff', border: 'none', borderRadius: 8, padding: '8px 14px', fontWeight: 600 }}
          >
            保存连接
          </button>
        </div>
      )}

      <div style={{ display: 'flex', gap: 8, marginBottom: 12 }}>
        <input
          value={symbol}
          onChange={(e) => setSymbol(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && runAnalyze(symbol)}
          placeholder="输入美股代码如 NVDA / AAPL"
          style={{ flex: 1, padding: '11px 12px', borderRadius: 10, background: '#1f2937', border: '1px solid #374151', color: '#fff', fontSize: 15 }}
        />
        <button
          disabled={loading}
          onClick={() => runAnalyze(symbol)}
          style={{ background: '#3b82f6', color: '#fff', border: 'none', borderRadius: 10, padding: '11px 16px', fontWeight: 600, opacity: loading ? 0.5 : 1 }}
        >
          {loading ? '分析中...' : '3秒判断'}
        </button>
      </div>

      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginBottom: 14 }}>
        {watchlist.map((s) => (
          <button
            key={s}
            onClick={() => runAnalyze(s)}
            style={{ background: '#1e293b', color: '#e2e8f0', border: '1px solid #334155', borderRadius: 999, padding: '6px 12px', fontSize: 13, cursor: 'pointer' }}
          >
            {s}
          </button>
        ))}
      </div>

      {error && (
        <div style={{ background: '#111827', border: '1px solid #7f1d1d', color: '#fca5a5', borderRadius: 12, padding: 12, marginBottom: 12 }}>
          请求失败：{error}
        </div>
      )}

      {card && (
        <div style={{ background: '#111827', border: '1px solid #1f2937', borderRadius: 14, padding: 16 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 8 }}>
            <div>
              <strong style={{ fontSize: 20 }}>{card.symbol}</strong>{' '}
              <span style={{ fontSize: 16 }}>${card.quote.price.toFixed(2)}</span>{' '}
              <span style={{ fontSize: 13, color: '#9ca3af' }}>
                ({card.quote.change_pct >= 0 ? '+' : ''}{card.quote.change_pct.toFixed(2)}%)
              </span>
            </div>
            <span style={{ color: ACTION_COLORS[card.action], fontWeight: 700, fontSize: 13 }}>
              {ACTION_LABELS[card.action]}
            </span>
          </div>

          <p style={{ margin: '8px 0', fontSize: 14, lineHeight: 1.5 }}>{card.one_liner}</p>
          <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 10 }}>
            置信度 {card.confidence}/100 · 技术分 {card.technical.technical_score}/100 · {card.llm_model || 'Deterministic'}
          </div>

          {bars.length > 0 && (
            <div style={{ marginBottom: 12 }}>
              <KlineChart
                bars={bars}
                entryLow={card.trade_plan.entry_low}
                entryHigh={card.trade_plan.entry_high}
                stopLoss={card.trade_plan.stop_loss}
                takeProfit={card.trade_plan.take_profit}
              />
            </div>
          )}

          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 8, marginBottom: 12 }}>
            <div style={{ background: '#0f172a', borderRadius: 10, padding: 10 }}>
              <div style={{ fontSize: 11, color: '#9ca3af' }}>建议入场带</div>
              <strong>${card.trade_plan.entry_low} ~ ${card.trade_plan.entry_high}</strong>
            </div>
            <div style={{ background: '#0f172a', borderRadius: 10, padding: 10 }}>
              <div style={{ fontSize: 11, color: '#9ca3af' }}>盈亏比 (R:R)</div>
              <strong>{card.trade_plan.risk_reward}:1 {card.trade_plan.rr_pass ? '✅' : '⚠️'}</strong>
            </div>
            <div style={{ background: '#0f172a', borderRadius: 10, padding: 10 }}>
              <div style={{ fontSize: 11, color: '#9ca3af' }}>止损位 (-{card.trade_plan.risk_pct}%)</div>
              <strong style={{ color: '#ef4444' }}>${card.trade_plan.stop_loss}</strong>
            </div>
            <div style={{ background: '#0f172a', borderRadius: 10, padding: 10 }}>
              <div style={{ fontSize: 11, color: '#9ca3af' }}>目标位 (+{card.trade_plan.reward_pct}%)</div>
              <strong style={{ color: '#10b981' }}>${card.trade_plan.take_profit}</strong>
            </div>
          </div>

          <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 8 }}>大盘：{card.regime.summary}</div>

          <div style={{ fontSize: 13, fontWeight: 600 }}>多头依据</div>
          <ul style={{ margin: '4px 0 10px', paddingLeft: 18, fontSize: 13, color: '#d1d5db' }}>
            {card.bull_points.map((p, i) => <li key={i}>{p}</li>)}
          </ul>

          <div style={{ fontSize: 13, fontWeight: 600 }}>空头 / 风险</div>
          <ul style={{ margin: '4px 0 10px', paddingLeft: 18, fontSize: 13, color: '#d1d5db' }}>
            {card.bear_points.map((p, i) => <li key={i}>{p}</li>)}
          </ul>

          <div style={{ fontSize: 11, color: '#6b7280' }}>
            Digest: {card.run_digest} · {card.market_time_et}
          </div>
        </div>
      )}
    </div>
  );
}
