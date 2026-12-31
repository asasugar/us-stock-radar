import { useCallback, useEffect, useState } from 'react';
import { KlineChart } from './components/KlineChart';
import type {
  ConfigStatus,
  DecisionAction,
  DecisionCard,
  DecisionRecord,
  OhlcvBar,
  OutcomeSummary,
  WatchlistItem,
} from './types';

type TabKey = 'radar' | 'watchlist' | 'history';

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
  const [tab, setTab] = useState<TabKey>('radar');
  const [serverUrl, setServerUrl] = useState(() => localStorage.getItem('radar_server_url') || '');
  const [token, setToken] = useState(() => localStorage.getItem('radar_token') || '');
  const [showSettings, setShowSettings] = useState(false);

  const [symbol, setSymbol] = useState('NVDA');
  const [watchlist, setWatchlist] = useState<WatchlistItem[]>([]);
  const [newSym, setNewSym] = useState('');
  const [newNote, setNewNote] = useState('');

  const [loading, setLoading] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [card, setCard] = useState<DecisionCard | null>(null);
  const [bars, setBars] = useState<OhlcvBar[]>([]);

  const [history, setHistory] = useState<DecisionRecord[]>([]);
  const [outcome, setOutcome] = useState<OutcomeSummary | null>(null);
  const [status, setStatus] = useState<ConfigStatus | null>(null);

  const base = serverUrl.trim().replace(/\/$/, '');

  const authHeaders = useCallback((): Record<string, string> => {
    const h: Record<string, string> = { 'Content-Type': 'application/json' };
    if (token.trim()) h['X-Radar-Token'] = token.trim();
    return h;
  }, [token]);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3500);
  };

  const refreshData = useCallback(async () => {
    try {
      const [wRes, hRes, sRes] = await Promise.all([
        fetch(`${base}/api/watchlist`, { headers: authHeaders() }),
        fetch(`${base}/api/history?limit=30`, { headers: authHeaders() }),
        fetch(`${base}/api/config/status`, { headers: authHeaders() }),
      ]);
      if (wRes.ok) setWatchlist(await wRes.json());
      if (hRes.ok) setHistory(await hRes.json());
      if (sRes.ok) setStatus(await sRes.json());
    } catch {
      // Offline or unconfigured VPS URL
    }
  }, [base, authHeaders]);

  useEffect(() => {
    refreshData();
  }, [refreshData]);

  async function runAnalyze(target: string) {
    const clean = target.trim().toUpperCase();
    if (!clean) return;
    setTab('radar');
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
      if (!cardRes.ok) throw new Error(`HTTP ${cardRes.status}: ${await cardRes.text()}`);
      const cardData: DecisionCard = await cardRes.json();
      setCard(cardData);
      if (chartRes.ok) {
        const chartData = await chartRes.json();
        setBars(chartData.bars || []);
      } else {
        setBars([]);
      }
      refreshData();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  async function addWatchItem() {
    const clean = newSym.trim().toUpperCase();
    if (!clean) return;
    try {
      const res = await fetch(`${base}/api/watchlist`, {
        method: 'POST',
        headers: authHeaders(),
        body: JSON.stringify({ symbol: clean, note: newNote.trim() }),
      });
      if (!res.ok) throw new Error(await res.text());
      setNewSym('');
      setNewNote('');
      showToast(`已添加自选股 ${clean}`);
      refreshData();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function removeWatchItem(sym: string) {
    try {
      const res = await fetch(`${base}/api/watchlist/${encodeURIComponent(sym)}`, {
        method: 'DELETE',
        headers: authHeaders(),
      });
      if (!res.ok) throw new Error(await res.text());
      showToast(`已移除 ${sym}`);
      refreshData();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function triggerFullScan() {
    try {
      const res = await fetch(`${base}/api/scan`, { method: 'POST', headers: authHeaders() });
      if (!res.ok) throw new Error(await res.text());
      showToast('已触发后台自选股全盘扫描，命中信号将自动推送');
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function sendTestNotify() {
    try {
      const res = await fetch(`${base}/api/notify/test`, { method: 'POST', headers: authHeaders() });
      if (!res.ok) throw new Error(await res.text());
      const data = await res.json();
      showToast(data.sent ? '测试推送已发送 ✅' : '推送未发送，请检查 Token/Webhook');
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function runEvaluateOutcomes() {
    try {
      const res = await fetch(`${base}/api/outcomes/evaluate`, {
        method: 'POST',
        headers: authHeaders(),
      });
      if (!res.ok) throw new Error(await res.text());
      const summary: OutcomeSummary = await res.json();
      setOutcome(summary);
      showToast(`胜率回填完成：共评估 ${summary.evaluated_count} 条 BUY 信号`);
      refreshData();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  function saveSettings() {
    localStorage.setItem('radar_server_url', serverUrl.trim());
    localStorage.setItem('radar_token', token.trim());
    setShowSettings(false);
    refreshData();
    showToast('连接配置已保存');
  }

  const quickSymbols = watchlist.length > 0 ? watchlist.map((w) => w.symbol) : ['NVDA', 'AAPL', 'MSFT', 'TSLA', 'QQQ'];

  return (
    <div style={{ maxWidth: 720, margin: '0 auto', padding: '14px 14px 60px', fontFamily: '-apple-system, BlinkMacSystemFont, sans-serif' }}>
      <header style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12 }}>
        <div>
          <h1 style={{ fontSize: 18, margin: 0 }}>US Stock Radar</h1>
          {status && (
            <div style={{ fontSize: 11, color: '#9ca3af', marginTop: 2 }}>
              {status.market_time_et} · 盘中轮询 {status.intraday_poll_minutes > 0 ? `${status.intraday_poll_minutes}m` : '关'}
            </div>
          )}
        </div>
        <button
          onClick={() => setShowSettings((v) => !v)}
          style={{ background: '#1f2937', color: '#e5e7eb', border: 'none', borderRadius: 8, padding: '7px 12px', cursor: 'pointer', fontSize: 13 }}
        >
          设置
        </button>
      </header>

      <nav style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 6, marginBottom: 14, background: '#111827', padding: 4, borderRadius: 12, border: '1px solid #1f2937' }}>
        {([
          ['radar', '3秒判断'],
          ['watchlist', `自选盯盘 (${watchlist.length})`],
          ['history', '胜率复盘'],
        ] as Array<[TabKey, string]>).map(([k, label]) => (
          <button
            key={k}
            onClick={() => setTab(k)}
            style={{
              background: tab === k ? '#2563eb' : 'transparent',
              color: tab === k ? '#fff' : '#9ca3af',
              border: 'none',
              borderRadius: 9,
              padding: '9px 6px',
              fontSize: 13,
              fontWeight: 600,
              cursor: 'pointer',
            }}
          >
            {label}
          </button>
        ))}
      </nav>

      {toast && (
        <div style={{ background: '#064e3b', border: '1px solid #059669', color: '#a7f3d0', borderRadius: 10, padding: '9px 12px', marginBottom: 10, fontSize: 13 }}>
          {toast}
        </div>
      )}

      {error && (
        <div style={{ background: '#111827', border: '1px solid #7f1d1d', color: '#fca5a5', borderRadius: 10, padding: '10px 12px', marginBottom: 10, fontSize: 13 }}>
          {error}
        </div>
      )}

      {showSettings && (
        <div style={{ background: '#111827', border: '1px solid #1f2937', borderRadius: 12, padding: 14, marginBottom: 12 }}>
          <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 6 }}>
            VPS 后端地址（同域 PWA / 本地 dev 留空；独立 APK 填 https://你的域名）
          </div>
          <input
            value={serverUrl}
            onChange={(e) => setServerUrl(e.target.value)}
            placeholder="https://stock.yourdomain.com"
            style={{ width: '100%', padding: 10, borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', marginBottom: 8, boxSizing: 'border-box' }}
          />
          <input
            value={token}
            onChange={(e) => setToken(e.target.value)}
            placeholder="X-Radar-Token（若 VPS 启用了口令）"
            style={{ width: '100%', padding: 10, borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', marginBottom: 10, boxSizing: 'border-box' }}
          />
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <button onClick={saveSettings} style={{ background: '#2563eb', color: '#fff', border: 'none', borderRadius: 8, padding: '8px 14px', fontWeight: 600 }}>
              保存连接
            </button>
            <button onClick={sendTestNotify} style={{ background: '#1f2937', color: '#e5e7eb', border: '1px solid #374151', borderRadius: 8, padding: '8px 14px', fontSize: 13 }}>
              发送测试推送
            </button>
          </div>
          {status && (
            <div style={{ fontSize: 12, color: '#9ca3af', marginTop: 10, lineHeight: 1.6 }}>
              LLM: {status.llm_enabled ? '✅' : '❌'} · Finnhub: {status.finnhub_enabled ? '✅' : '❌'} ·
              Telegram: {status.telegram_enabled ? '✅' : '❌'} · Discord: {status.discord_enabled ? '✅' : '❌'}
              <br />
              定时扫描 (ET): {status.schedule_et_times.join(', ') || '未配置'}
            </div>
          )}
        </div>
      )}

      {tab === 'radar' && (
        <>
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
              style={{ background: '#2563eb', color: '#fff', border: 'none', borderRadius: 10, padding: '11px 16px', fontWeight: 600, opacity: loading ? 0.5 : 1 }}
            >
              {loading ? '分析中...' : '3秒判断'}
            </button>
          </div>

          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginBottom: 14 }}>
            {quickSymbols.map((s) => (
              <button
                key={s}
                onClick={() => runAnalyze(s)}
                style={{ background: '#1e293b', color: '#e2e8f0', border: '1px solid #334155', borderRadius: 999, padding: '6px 12px', fontSize: 13, cursor: 'pointer' }}
              >
                {s}
              </button>
            ))}
          </div>

          {card && (
            <div style={{ background: '#111827', border: '1px solid #1f2937', borderRadius: 14, padding: 16 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 8 }}>
                <div>
                  <strong style={{ fontSize: 20 }}>{card.symbol}</strong>{' '}
                  <span style={{ fontSize: 16 }}>${card.quote.price.toFixed(2)}</span>{' '}
                  <span style={{ fontSize: 13, color: card.quote.change_pct >= 0 ? '#10b981' : '#ef4444' }}>
                    ({card.quote.change_pct >= 0 ? '+' : ''}{card.quote.change_pct.toFixed(2)}%)
                  </span>
                </div>
                <span style={{ color: ACTION_COLORS[card.action], fontWeight: 700, fontSize: 13 }}>
                  {ACTION_LABELS[card.action]}
                </span>
              </div>

              <p style={{ margin: '8px 0', fontSize: 14, lineHeight: 1.5 }}>{card.one_liner}</p>
              <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 8 }}>
                置信度 {card.confidence}/100 · 技术分 {card.technical.technical_score}/100 · {card.llm_model || 'Deterministic'}
              </div>

              {card.overridden_by_guardrail && (
                <div style={{ background: 'rgba(245,158,11,0.12)', border: '1px solid rgba(245,158,11,0.35)', color: '#fbbf24', borderRadius: 8, padding: '8px 10px', fontSize: 12, marginBottom: 8 }}>
                  风控覆写：{card.override_reasons.join('；')}
                </div>
              )}

              {card.events.flags.length > 0 && (
                <div style={{ background: 'rgba(239,68,68,0.12)', border: '1px solid rgba(239,68,68,0.35)', color: '#fca5a5', borderRadius: 8, padding: '8px 10px', fontSize: 12, marginBottom: 10 }}>
                  事件护栏：{card.events.flags.join(' | ')}
                </div>
              )}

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

              <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 8 }}>
                EMA20 ${card.technical.ema20} (乖离 {card.technical.bias_ema20_pct >= 0 ? '+' : ''}{card.technical.bias_ema20_pct}%) · EMA50 ${card.technical.ema50} · RSI14 {card.technical.rsi14} · ATR14 ${card.technical.atr14}
              </div>
              <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 10 }}>大盘：{card.regime.summary}</div>

              <div style={{ fontSize: 13, fontWeight: 600 }}>多头依据</div>
              <ul style={{ margin: '4px 0 10px', paddingLeft: 18, fontSize: 13, color: '#d1d5db' }}>
                {card.bull_points.map((p, i) => <li key={i}>{p}</li>)}
              </ul>

              <div style={{ fontSize: 13, fontWeight: 600 }}>空头 / 风险</div>
              <ul style={{ margin: '4px 0 10px', paddingLeft: 18, fontSize: 13, color: '#d1d5db' }}>
                {card.bear_points.map((p, i) => <li key={i}>{p}</li>)}
              </ul>

              {card.events.recent_sec_filings.length > 0 && (
                <>
                  <div style={{ fontSize: 13, fontWeight: 600 }}>近 7 日 SEC 公告</div>
                  <ul style={{ margin: '4px 0 10px', paddingLeft: 18, fontSize: 12, color: '#cbd5e1' }}>
                    {card.events.recent_sec_filings.slice(0, 3).map((f, i) => (
                      <li key={i}>[{f.filing_date}] Form {f.form} — {f.description}</li>
                    ))}
                  </ul>
                </>
              )}

              {card.events.recent_news.length > 0 && (
                <>
                  <div style={{ fontSize: 13, fontWeight: 600 }}>近期美股新闻</div>
                  <ul style={{ margin: '4px 0 10px', paddingLeft: 18, fontSize: 12, color: '#cbd5e1' }}>
                    {card.events.recent_news.slice(0, 4).map((n, i) => (
                      <li key={i}>[{n.source}] {n.headline}</li>
                    ))}
                  </ul>
                </>
              )}

              <div style={{ fontSize: 11, color: '#6b7280' }}>
                Digest: {card.run_digest} · {card.market_time_et}
              </div>
            </div>
          )}
        </>
      )}

      {tab === 'watchlist' && (
        <div style={{ background: '#111827', border: '1px solid #1f2937', borderRadius: 14, padding: 14 }}>
          <div style={{ display: 'flex', gap: 8, marginBottom: 10 }}>
            <input
              value={newSym}
              onChange={(e) => setNewSym(e.target.value)}
              placeholder="美股代码 (如 AMD)"
              style={{ width: 120, padding: '9px 10px', borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', fontSize: 14 }}
            />
            <input
              value={newNote}
              onChange={(e) => setNewNote(e.target.value)}
              placeholder="备注（可选）"
              style={{ flex: 1, padding: '9px 10px', borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', fontSize: 14 }}
            />
            <button onClick={addWatchItem} style={{ background: '#2563eb', color: '#fff', border: 'none', borderRadius: 8, padding: '9px 14px', fontWeight: 600 }}>
              添加
            </button>
          </div>

          <div style={{ display: 'flex', gap: 8, marginBottom: 14, flexWrap: 'wrap' }}>
            <button onClick={triggerFullScan} style={{ background: '#059669', color: '#fff', border: 'none', borderRadius: 8, padding: '8px 14px', fontSize: 13, fontWeight: 600 }}>
              立即全盘扫描并推送
            </button>
            <button onClick={sendTestNotify} style={{ background: '#1f2937', color: '#e5e7eb', border: '1px solid #374151', borderRadius: 8, padding: '8px 14px', fontSize: 13 }}>
              测试推送通道
            </button>
          </div>

          {watchlist.length === 0 ? (
            <div style={{ color: '#9ca3af', fontSize: 13 }}>暂无自选股，请先添加。</div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              {watchlist.map((w) => (
                <div key={w.symbol} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', background: '#0f172a', padding: '10px 12px', borderRadius: 10 }}>
                  <div>
                    <strong style={{ fontSize: 15 }}>{w.symbol}</strong>
                    {w.note && <span style={{ fontSize: 12, color: '#9ca3af', marginLeft: 8 }}>{w.note}</span>}
                  </div>
                  <div style={{ display: 'flex', gap: 8 }}>
                    <button onClick={() => runAnalyze(w.symbol)} style={{ background: '#1d4ed8', color: '#fff', border: 'none', borderRadius: 7, padding: '6px 10px', fontSize: 12 }}>
                      分析
                    </button>
                    <button onClick={() => removeWatchItem(w.symbol)} style={{ background: '#374151', color: '#fca5a5', border: 'none', borderRadius: 7, padding: '6px 10px', fontSize: 12 }}>
                      删除
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {tab === 'history' && (
        <div>
          <div style={{ background: '#111827', border: '1px solid #1f2937', borderRadius: 14, padding: 14, marginBottom: 12 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: outcome ? 10 : 0 }}>
              <strong>历史 BUY 信号后验胜率</strong>
              <button onClick={runEvaluateOutcomes} style={{ background: '#2563eb', color: '#fff', border: 'none', borderRadius: 8, padding: '7px 12px', fontSize: 13, fontWeight: 600 }}>
                回填最新胜率
              </button>
            </div>
            {outcome && (
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: 8 }}>
                <div style={{ background: '#0f172a', borderRadius: 8, padding: 8, textAlign: 'center' }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>已评估</div>
                  <strong>{outcome.evaluated_count}</strong>
                </div>
                <div style={{ background: '#0f172a', borderRadius: 8, padding: 8, textAlign: 'center' }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>达目标</div>
                  <strong style={{ color: '#10b981' }}>{outcome.hit_target}</strong>
                </div>
                <div style={{ background: '#0f172a', borderRadius: 8, padding: 8, textAlign: 'center' }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>触止损</div>
                  <strong style={{ color: '#ef4444' }}>{outcome.hit_stop}</strong>
                </div>
                <div style={{ background: '#0f172a', borderRadius: 8, padding: 8, textAlign: 'center' }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>胜率</div>
                  <strong>{outcome.win_rate_pct != null ? `${outcome.win_rate_pct}%` : 'N/A'}</strong>
                </div>
              </div>
            )}
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {history.length === 0 ? (
              <div style={{ color: '#9ca3af', fontSize: 13, textAlign: 'center', padding: 20 }}>暂无历史分析记录</div>
            ) : (
              history.map((r) => (
                <div
                  key={r.id}
                  onClick={() => {
                    setCard(r.card);
                    setSymbol(r.symbol);
                    setTab('radar');
                    fetch(`${base}/api/chart/${encodeURIComponent(r.symbol)}?range=6mo`, { headers: authHeaders() })
                      .then((res) => (res.ok ? res.json() : null))
                      .then((d) => d && setBars(d.bars || []))
                      .catch(() => {});
                  }}
                  style={{ background: '#111827', border: '1px solid #1f2937', borderRadius: 12, padding: 12, cursor: 'pointer' }}
                >
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <div>
                      <strong>{r.symbol}</strong> <span style={{ fontSize: 13 }}>${r.spot_price.toFixed(2)}</span>
                      <span style={{ fontSize: 12, color: '#9ca3af', marginLeft: 8 }}>R:R {r.risk_reward}:1</span>
                    </div>
                    <span style={{ color: ACTION_COLORS[r.action], fontWeight: 700, fontSize: 12 }}>
                      {ACTION_LABELS[r.action]}
                    </span>
                  </div>
                  <div style={{ fontSize: 12, color: '#d1d5db', marginTop: 4 }}>{r.one_liner}</div>
                  <div style={{ fontSize: 11, color: '#9ca3af', marginTop: 4 }}>
                    {r.created_at.slice(0, 16).replace('T', ' ')} UTC
                    {r.outcome_status && (
                      <span style={{ marginLeft: 10, color: r.outcome_status === 'HIT_TARGET' ? '#10b981' : r.outcome_status === 'HIT_STOP' ? '#ef4444' : '#f59e0b' }}>
                        回填: {r.outcome_status} ({r.outcome_return_pct != null ? `${r.outcome_return_pct >= 0 ? '+' : ''}${r.outcome_return_pct}%` : '—'})
                      </span>
                    )}
                  </div>
                </div>
              ))
            )}
          </div>
        </div>
      )}
    </div>
  );
}
