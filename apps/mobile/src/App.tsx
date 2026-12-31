import { useCallback, useEffect, useState } from 'react';
import { KlineChart } from './components/KlineChart';
import { SettingsPanel } from './components/SettingsPanel';
import { COPY, getInitialLang, type Lang } from './i18n';
import type {
  ConfigStatus,
  DecisionAction,
  DecisionCard,
  DecisionRecord,
  OhlcvBar,
  OutcomeSummary,
  WatchlistItem,
} from './types';

type TabKey = 'radar' | 'watchlist' | 'history' | 'settings';

const ACTION_COLORS: Record<DecisionAction, string> = {
  BUY: '#10b981',
  WAIT_PULLBACK: '#f59e0b',
  SELL_REDUCE: '#ef4444',
  AVOID: '#ef4444',
};

export function App() {
  const [lang, setLang] = useState<Lang>(getInitialLang);
  const t = COPY[lang];

  const [tab, setTab] = useState<TabKey>('radar');
  const [serverUrl, setServerUrl] = useState(() => localStorage.getItem('radar_server_url') || '');
  const [token, setToken] = useState(() => localStorage.getItem('radar_token') || '');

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

  const toggleLang = () => {
    const next: Lang = lang === 'en' ? 'zh' : 'en';
    setLang(next);
    localStorage.setItem('radar_lang', next);
  };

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
      showToast(t.watchlist.addedToast(clean));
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
      showToast(t.watchlist.removedToast(sym));
      refreshData();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function triggerFullScan() {
    try {
      const res = await fetch(`${base}/api/scan`, { method: 'POST', headers: authHeaders() });
      if (!res.ok) throw new Error(await res.text());
      showToast(t.watchlist.scanToast);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function sendTestNotify() {
    try {
      const res = await fetch(`${base}/api/notify/test`, { method: 'POST', headers: authHeaders() });
      if (!res.ok) throw new Error(await res.text());
      const data = await res.json();
      showToast(data.sent ? t.watchlist.testOk : t.watchlist.testFail);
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
      showToast(t.history.evalToast(summary.evaluated_count));
      refreshData();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  function saveConnection(nextUrl: string, nextToken: string) {
    const cleanUrl = nextUrl.trim();
    const cleanToken = nextToken.trim();
    setServerUrl(cleanUrl);
    setToken(cleanToken);
    localStorage.setItem('radar_server_url', cleanUrl);
    localStorage.setItem('radar_token', cleanToken);
    showToast(t.settings.connUpdated);
  }

  const quickSymbols = watchlist.length > 0 ? watchlist.map((w) => w.symbol) : ['NVDA', 'AAPL', 'MSFT', 'TSLA', 'QQQ'];

  return (
    <div style={{ maxWidth: 720, margin: '0 auto', padding: '14px 14px 60px', fontFamily: '-apple-system, BlinkMacSystemFont, sans-serif' }}>
      <header style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12 }}>
        <div>
          <h1 style={{ fontSize: 18, margin: 0 }}>US Stock Radar</h1>
          {status && (
            <div style={{ fontSize: 11, color: '#9ca3af', marginTop: 2 }}>
              {status.market_time_et} · {t.subtitlePoll(status.intraday_poll_minutes)}
            </div>
          )}
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          {status && (
            <div style={{ fontSize: 11, color: '#9ca3af' }}>
              {t.statusBar(status.llm_enabled, status.telegram_enabled || status.discord_enabled)}
            </div>
          )}
          <button
            onClick={toggleLang}
            style={{
              background: '#1f2937',
              color: '#e5e7eb',
              border: '1px solid #374151',
              borderRadius: 8,
              padding: '5px 9px',
              fontSize: 12,
              fontWeight: 600,
              cursor: 'pointer',
            }}
          >
            {lang === 'en' ? '中文' : 'EN'}
          </button>
        </div>
      </header>

      <nav style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: 6, marginBottom: 14, background: '#111827', padding: 4, borderRadius: 12, border: '1px solid #1f2937' }}>
        {([
          ['radar', t.tabs.radar],
          ['watchlist', t.tabs.watchlist(watchlist.length)],
          ['history', t.tabs.history],
          ['settings', t.tabs.settings],
        ] as Array<[TabKey, string]>).map(([k, label]) => (
          <button
            key={k}
            onClick={() => setTab(k)}
            style={{
              background: tab === k ? '#2563eb' : 'transparent',
              color: tab === k ? '#fff' : '#9ca3af',
              border: 'none',
              borderRadius: 9,
              padding: '9px 4px',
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

      {tab === 'radar' && (
        <>
          <div style={{ display: 'flex', gap: 8, marginBottom: 12 }}>
            <input
              value={symbol}
              onChange={(e) => setSymbol(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && runAnalyze(symbol)}
              placeholder={t.tickerPlaceholder}
              style={{ flex: 1, padding: '11px 12px', borderRadius: 10, background: '#1f2937', border: '1px solid #374151', color: '#fff', fontSize: 15 }}
            />
            <button
              disabled={loading}
              onClick={() => runAnalyze(symbol)}
              style={{ background: '#2563eb', color: '#fff', border: 'none', borderRadius: 10, padding: '11px 16px', fontWeight: 600, opacity: loading ? 0.5 : 1 }}
            >
              {loading ? t.analyzing : t.analyze}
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
                  {t.actions[card.action]}
                </span>
              </div>

              <p style={{ margin: '8px 0', fontSize: 14, lineHeight: 1.5 }}>{card.one_liner}</p>
              <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 8 }}>
                {t.confidence} {card.confidence}/100 · {t.techScore} {card.technical.technical_score}/100 · {card.llm_model || 'Deterministic'}
              </div>

              {card.overridden_by_guardrail && (
                <div style={{ background: 'rgba(245,158,11,0.12)', border: '1px solid rgba(245,158,11,0.35)', color: '#fbbf24', borderRadius: 8, padding: '8px 10px', fontSize: 12, marginBottom: 8 }}>
                  {t.riskOverride}: {card.override_reasons.join('; ')}
                </div>
              )}

              {card.events.flags.length > 0 && (
                <div style={{ background: 'rgba(239,68,68,0.12)', border: '1px solid rgba(239,68,68,0.35)', color: '#fca5a5', borderRadius: 8, padding: '8px 10px', fontSize: 12, marginBottom: 10 }}>
                  {t.guardrails}: {card.events.flags.join(' | ')}
                </div>
              )}

              {bars.length > 0 && (
                <div style={{ marginBottom: 12 }}>
                  <KlineChart
                    bars={bars}
                    lang={lang}
                    entryLow={card.trade_plan.entry_low}
                    entryHigh={card.trade_plan.entry_high}
                    stopLoss={card.trade_plan.stop_loss}
                    takeProfit={card.trade_plan.take_profit}
                  />
                </div>
              )}

              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 8, marginBottom: 12 }}>
                <div style={{ background: '#0f172a', borderRadius: 10, padding: 10 }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>{t.entryZone}</div>
                  <strong>${card.trade_plan.entry_low} ~ ${card.trade_plan.entry_high}</strong>
                </div>
                <div style={{ background: '#0f172a', borderRadius: 10, padding: 10 }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>{t.riskReward}</div>
                  <strong>{card.trade_plan.risk_reward}:1 {card.trade_plan.rr_pass ? '✅' : '⚠️'}</strong>
                </div>
                <div style={{ background: '#0f172a', borderRadius: 10, padding: 10 }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>{t.stopLoss} (-{card.trade_plan.risk_pct}%)</div>
                  <strong style={{ color: '#ef4444' }}>${card.trade_plan.stop_loss}</strong>
                </div>
                <div style={{ background: '#0f172a', borderRadius: 10, padding: 10 }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>{t.target} (+{card.trade_plan.reward_pct}%)</div>
                  <strong style={{ color: '#10b981' }}>${card.trade_plan.take_profit}</strong>
                </div>
              </div>

              <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 8 }}>
                EMA20 ${card.technical.ema20} ({t.bias} {card.technical.bias_ema20_pct >= 0 ? '+' : ''}{card.technical.bias_ema20_pct}%) · EMA50 ${card.technical.ema50} · RSI14 {card.technical.rsi14} · ATR14 ${card.technical.atr14}
              </div>
              <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 10 }}>{t.regime}: {card.regime.summary}</div>

              <div style={{ fontSize: 13, fontWeight: 600 }}>{t.bullCase}</div>
              <ul style={{ margin: '4px 0 10px', paddingLeft: 18, fontSize: 13, color: '#d1d5db' }}>
                {card.bull_points.map((p, i) => <li key={i}>{p}</li>)}
              </ul>

              <div style={{ fontSize: 13, fontWeight: 600 }}>{t.bearCase}</div>
              <ul style={{ margin: '4px 0 10px', paddingLeft: 18, fontSize: 13, color: '#d1d5db' }}>
                {card.bear_points.map((p, i) => <li key={i}>{p}</li>)}
              </ul>

              {card.events.recent_sec_filings.length > 0 && (
                <>
                  <div style={{ fontSize: 13, fontWeight: 600 }}>{t.recentSec}</div>
                  <ul style={{ margin: '4px 0 10px', paddingLeft: 18, fontSize: 12, color: '#cbd5e1' }}>
                    {card.events.recent_sec_filings.slice(0, 3).map((f, i) => (
                      <li key={i}>[{f.filing_date}] Form {f.form} — {f.description}</li>
                    ))}
                  </ul>
                </>
              )}

              {card.events.recent_news.length > 0 && (
                <>
                  <div style={{ fontSize: 13, fontWeight: 600 }}>{t.recentNews}</div>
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
              placeholder={t.watchlist.symPlaceholder}
              style={{ width: 120, padding: '9px 10px', borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', fontSize: 14 }}
            />
            <input
              value={newNote}
              onChange={(e) => setNewNote(e.target.value)}
              placeholder={t.watchlist.notePlaceholder}
              style={{ flex: 1, padding: '9px 10px', borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', fontSize: 14 }}
            />
            <button onClick={addWatchItem} style={{ background: '#2563eb', color: '#fff', border: 'none', borderRadius: 8, padding: '9px 14px', fontWeight: 600 }}>
              {t.watchlist.add}
            </button>
          </div>

          <div style={{ display: 'flex', gap: 8, marginBottom: 14, flexWrap: 'wrap' }}>
            <button onClick={triggerFullScan} style={{ background: '#059669', color: '#fff', border: 'none', borderRadius: 8, padding: '8px 14px', fontSize: 13, fontWeight: 600 }}>
              {t.watchlist.scanBtn}
            </button>
            <button onClick={sendTestNotify} style={{ background: '#1f2937', color: '#e5e7eb', border: '1px solid #374151', borderRadius: 8, padding: '8px 14px', fontSize: 13 }}>
              {t.watchlist.testAlertBtn}
            </button>
          </div>

          {watchlist.length === 0 ? (
            <div style={{ color: '#9ca3af', fontSize: 13 }}>{t.watchlist.empty}</div>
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
                      {t.watchlist.check}
                    </button>
                    <button onClick={() => removeWatchItem(w.symbol)} style={{ background: '#374151', color: '#fca5a5', border: 'none', borderRadius: 7, padding: '6px 10px', fontSize: 12 }}>
                      {t.watchlist.remove}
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
              <strong>{t.history.title}</strong>
              <button onClick={runEvaluateOutcomes} style={{ background: '#2563eb', color: '#fff', border: 'none', borderRadius: 8, padding: '7px 12px', fontSize: 13, fontWeight: 600 }}>
                {t.history.evaluateBtn}
              </button>
            </div>
            {outcome && (
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: 8 }}>
                <div style={{ background: '#0f172a', borderRadius: 8, padding: 8, textAlign: 'center' }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>{t.history.evaluated}</div>
                  <strong>{outcome.evaluated_count}</strong>
                </div>
                <div style={{ background: '#0f172a', borderRadius: 8, padding: 8, textAlign: 'center' }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>{t.history.hitTarget}</div>
                  <strong style={{ color: '#10b981' }}>{outcome.hit_target}</strong>
                </div>
                <div style={{ background: '#0f172a', borderRadius: 8, padding: 8, textAlign: 'center' }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>{t.history.hitStop}</div>
                  <strong style={{ color: '#ef4444' }}>{outcome.hit_stop}</strong>
                </div>
                <div style={{ background: '#0f172a', borderRadius: 8, padding: 8, textAlign: 'center' }}>
                  <div style={{ fontSize: 11, color: '#9ca3af' }}>{t.history.winRate}</div>
                  <strong>{outcome.win_rate_pct != null ? `${outcome.win_rate_pct}%` : 'N/A'}</strong>
                </div>
              </div>
            )}
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {history.length === 0 ? (
              <div style={{ color: '#9ca3af', fontSize: 13, textAlign: 'center', padding: 20 }}>{t.history.empty}</div>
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
                      {t.actions[r.action]}
                    </span>
                  </div>
                  <div style={{ fontSize: 12, color: '#d1d5db', marginTop: 4 }}>{r.one_liner}</div>
                  <div style={{ fontSize: 11, color: '#9ca3af', marginTop: 4 }}>
                    {r.created_at.slice(0, 16).replace('T', ' ')} UTC
                    {r.outcome_status && (
                      <span style={{ marginLeft: 10, color: r.outcome_status === 'HIT_TARGET' ? '#10b981' : r.outcome_status === 'HIT_STOP' ? '#ef4444' : '#f59e0b' }}>
                        {t.history.outcome}: {r.outcome_status} ({r.outcome_return_pct != null ? `${r.outcome_return_pct >= 0 ? '+' : ''}${r.outcome_return_pct}%` : '—'})
                      </span>
                    )}
                  </div>
                </div>
              ))
            )}
          </div>
        </div>
      )}

      {tab === 'settings' && (
        <SettingsPanel
          lang={lang}
          base={base}
          serverUrl={serverUrl}
          token={token}
          status={status}
          authHeaders={authHeaders}
          onSaveConnection={saveConnection}
          onRefresh={refreshData}
          onTestNotify={sendTestNotify}
          onToast={showToast}
          onError={(msg) => setError(msg)}
        />
      )}
    </div>
  );
}
