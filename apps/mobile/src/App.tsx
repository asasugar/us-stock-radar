import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  AutoThemeIcon,
  MoonIcon,
  OutcomesIcon,
  RadarIcon,
  SettingsIcon,
  SunIcon,
  WatchlistIcon,
} from './components/Icons';
import { KlineChart } from './components/KlineChart';
import { SettingsPanel } from './components/SettingsPanel';
import { createRadarClient, getInitialRunMode, type RunMode } from './api';
import { COPY, getInitialLang, type Lang } from './i18n';
import { useAppleTheme } from './theme';
import type {
  ConfigStatus,
  DecisionAction,
  DecisionCard,
  DecisionRecord,
  OhlcvBar,
  OutcomeSummary,
  WatchlistItem,
  WatchlistRankItem,
} from './types';

type TabKey = 'radar' | 'watchlist' | 'history' | 'settings';

function pillClass(action: DecisionAction): string {
  switch (action) {
    case 'BUY':
      return 'status-pill pill-buy';
    case 'WAIT_PULLBACK':
      return 'status-pill pill-wait';
    case 'SELL_REDUCE':
      return 'status-pill pill-sell';
    case 'AVOID':
      return 'status-pill pill-avoid';
  }
}

export function App() {
  const [lang, setLang] = useState<Lang>(getInitialLang);
  const t = COPY[lang];
  const { preference: themePref, setPreference: setThemePref, resolved: resolvedTheme, cycleTheme } =
    useAppleTheme();

  const [tab, setTab] = useState<TabKey>('radar');
  const [runMode, setRunMode] = useState<RunMode>(getInitialRunMode);
  const [serverUrl, setServerUrl] = useState(() => localStorage.getItem('radar_server_url') || '');
  const [token, setToken] = useState(() => localStorage.getItem('radar_token') || '');

  const [symbol, setSymbol] = useState('NVDA');
  const [watchlist, setWatchlist] = useState<WatchlistItem[]>([]);
  const [newSym, setNewSym] = useState('');
  const [newCost, setNewCost] = useState('');
  const [newNote, setNewNote] = useState('');

  const [loading, setLoading] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [card, setCard] = useState<DecisionCard | null>(null);
  const [bars, setBars] = useState<OhlcvBar[]>([]);

  const [history, setHistory] = useState<DecisionRecord[]>([]);
  const [outcome, setOutcome] = useState<OutcomeSummary | null>(null);
  const [status, setStatus] = useState<ConfigStatus | null>(null);
  const [ranked, setRanked] = useState<WatchlistRankItem[]>([]);
  const [ranking, setRanking] = useState(false);

  const client = useMemo(
    () => createRadarClient({ mode: runMode, serverUrl, token }),
    [runMode, serverUrl, token],
  );

  const handleChangeRunMode = (next: RunMode) => {
    setRunMode(next);
    localStorage.setItem('radar_run_mode', next);
    setError(null);
  };

  const toggleLang = () => {
    const next: Lang = lang === 'en' ? 'zh' : 'en';
    setLang(next);
    localStorage.setItem('radar_lang', next);
  };

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3500);
  };

  const refreshData = useCallback(async () => {
    try {
      const [w, h, s] = await Promise.all([
        client.listWatchlist().catch(() => null),
        client.listHistory(30).catch(() => null),
        client.getStatus().catch(() => null),
      ]);
      if (w) setWatchlist(w);
      if (h) setHistory(h);
      if (s) setStatus(s);
    } catch {
      // Offline or unconfigured remote VPS
    }
  }, [client]);

  useEffect(() => {
    refreshData();
  }, [refreshData]);

  useEffect(() => {
    window.scrollTo({ top: 0, behavior: 'instant' as ScrollBehavior });
  }, [tab]);

  async function runAnalyze(target: string) {
    const clean = target.trim().toUpperCase();
    if (!clean) return;
    setTab('radar');
    setSymbol(clean);
    setLoading(true);
    setError(null);
    try {
      const [cardData, chartData] = await Promise.all([
        client.analyze(clean),
        client.chartBars(clean, '6mo').catch(() => ({ bars: [] as OhlcvBar[] })),
      ]);
      setCard(cardData);
      setBars(chartData.bars || []);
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
    const parsedCost = newCost.trim() ? Number(newCost.trim()) : null;
    const avg_cost = parsedCost != null && Number.isFinite(parsedCost) && parsedCost > 0 ? parsedCost : null;
    try {
      await client.addWatchlist(clean, newNote.trim(), avg_cost);
      setNewSym('');
      setNewCost('');
      setNewNote('');
      showToast(t.watchlist.addedToast(clean));
      refreshData();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function removeWatchItem(sym: string) {
    try {
      await client.removeWatchlist(sym);
      showToast(t.watchlist.removedToast(sym));
      refreshData();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function triggerFullScan() {
    try {
      await client.triggerScan();
      showToast(t.watchlist.scanToast);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function runOpportunityRadar() {
    setRanking(true);
    setError(null);
    try {
      const items = await client.rankWatchlist();
      setRanked(items);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setRanking(false);
    }
  }

  async function sendTestNotify() {
    try {
      const data = await client.testNotify();
      showToast(data.sent ? t.watchlist.testOk : t.watchlist.testFail);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  async function runEvaluateOutcomes() {
    try {
      const summary = await client.evaluateOutcomes();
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

  const quickSymbols =
    watchlist.length > 0 ? watchlist.map((w) => w.symbol) : ['NVDA', 'AAPL', 'MSFT', 'TSLA', 'QQQ'];

  const navItems: Array<{ key: TabKey; label: string; icon: React.ReactNode }> = [
    { key: 'radar', label: t.tabs.radar, icon: <RadarIcon /> },
    { key: 'watchlist', label: t.tabs.watchlist(watchlist.length), icon: <WatchlistIcon /> },
    { key: 'history', label: t.tabs.history, icon: <OutcomesIcon /> },
    { key: 'settings', label: t.tabs.settings, icon: <SettingsIcon /> },
  ];

  const pageTitle =
    tab === 'radar'
      ? t.tabs.radar
      : tab === 'watchlist'
        ? t.tabs.watchlist(watchlist.length)
        : tab === 'history'
          ? t.tabs.history
          : t.tabs.settings;

  const themeIcon =
    themePref === 'system' ? (
      <AutoThemeIcon />
    ) : themePref === 'light' ? (
      <SunIcon />
    ) : (
      <MoonIcon />
    );

  const themeShortLabel =
    themePref === 'system'
      ? t.theme.system
      : themePref === 'light'
        ? t.theme.light
        : t.theme.dark;

  return (
    <div className="app-shell">
      {/* Desktop / Tablet Sidebar (>= 900px, Liquid Glass functional layer) */}
      <aside className="sidebar glass" aria-label="Primary Navigation">
        <div className="sidebar-brand">
          <h1>US Stock Radar</h1>
          {status && <div className="toolbar-sub" style={{ marginTop: 4 }}>{status.market_time_et}</div>}
        </div>
        {navItems.map((item) => (
          <button
            key={item.key}
            type="button"
            className={`sidebar-row${tab === item.key ? ' active' : ''}`}
            aria-current={tab === item.key ? 'page' : undefined}
            onClick={() => setTab(item.key)}
          >
            {item.icon}
            <span>{item.label}</span>
          </button>
        ))}
      </aside>

      <div className="main-pane">
        {/* Sticky Liquid Glass Toolbar */}
        <header className="top-toolbar glass">
          <div className="toolbar-meta">
            <div className="toolbar-title">US Stock Radar</div>
            {status && (
              <div className="toolbar-sub tabular">
                {status.market_time_et.replace(/:\d{2} /, ' ')} · {t.subtitlePoll(status.intraday_poll_minutes)}
              </div>
            )}
          </div>
          <div className="toolbar-actions">
            <button
              type="button"
              className="icon-pill-btn"
              onClick={cycleTheme}
              aria-label={t.theme.toggleAria}
              title={themeShortLabel}
            >
              {themeIcon}
              <span>{themeShortLabel}</span>
            </button>
            <button
              type="button"
              className="icon-pill-btn"
              onClick={toggleLang}
              aria-label="Toggle language"
            >
              {lang === 'en' ? '中文' : 'EN'}
            </button>
          </div>
        </header>

        <main className="content-col">
          <h2 className="large-title">{pageTitle}</h2>

          {toast && (
            <div className="callout-banner callout-success" role="status">
              {toast}
            </div>
          )}

          {error && (
            <div className="callout-banner callout-danger" role="alert">
              {error}
            </div>
          )}

          {tab === 'radar' && (
            <>
              <div className="apple-card" style={{ padding: 12, marginBottom: 12 }}>
                <div style={{ display: 'flex', gap: 8 }}>
                  <input
                    className="apple-input"
                    value={symbol}
                    onChange={(e) => setSymbol(e.target.value)}
                    onKeyDown={(e) => e.key === 'Enter' && runAnalyze(symbol)}
                    placeholder={t.tickerPlaceholder}
                  />
                  <button
                    type="button"
                    className="btn btn-prominent"
                    disabled={loading}
                    onClick={() => runAnalyze(symbol)}
                  >
                    {loading ? t.analyzing : t.analyze}
                  </button>
                </div>
              </div>

              <div className="chip-row">
                {quickSymbols.map((s) => (
                  <button
                    key={s}
                    type="button"
                    className={`ticker-chip${card?.symbol === s ? ' active' : ''}`}
                    onClick={() => runAnalyze(s)}
                  >
                    {s}
                  </button>
                ))}
              </div>

              {card && (
                <article className="apple-card">
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 10, marginBottom: 10 }}>
                    <div>
                      <div style={{ display: 'flex', alignItems: 'baseline', gap: 8, flexWrap: 'wrap' }}>
                        <strong style={{ fontSize: '1.5rem', letterSpacing: '-0.015em' }}>{card.symbol}</strong>
                        <span className="tabular" style={{ fontSize: '1.25rem', fontWeight: 600 }}>
                          ${card.quote.price.toFixed(2)}
                        </span>
                        <span
                          className="tabular"
                          style={{
                            fontSize: '0.875rem',
                            fontWeight: 600,
                            color: card.quote.change_pct >= 0 ? 'var(--green-text)' : 'var(--red-text)',
                          }}
                        >
                          {card.quote.change_pct >= 0 ? '+' : ''}
                          {card.quote.change_pct.toFixed(2)}%
                        </span>
                      </div>
                      <div className="sub-caption" style={{ marginTop: 4 }}>
                        {t.confidence} {card.confidence}/100 · {t.techScore} {card.technical.technical_score}/100 · {card.llm_model || 'Deterministic'}
                      </div>
                    </div>
                    <span className={pillClass(card.action)}>{t.actions[card.action]}</span>
                  </div>

                  <p style={{ margin: '10px 0 12px', fontSize: '1rem', lineHeight: '1.45rem', fontWeight: 500 }}>
                    {card.one_liner}
                  </p>

                  {card.position && (
                    <div
                      className={`callout-banner ${card.position.unrealized_pnl_pct >= 0 ? 'callout-success' : 'callout-danger'}`}
                    >
                      <strong>{t.positionTitle}:</strong> Avg ${card.position.avg_cost} · PnL{' '}
                      <span className="tabular">
                        {card.position.unrealized_pnl_pct >= 0 ? '+' : ''}
                        {card.position.unrealized_pnl_pct}%
                      </span>{' '}
                      · {t.trailingStop} <strong className="tabular">${card.position.trailing_stop}</strong>
                    </div>
                  )}

                  {card.overridden_by_guardrail && (
                    <div className="callout-banner callout-warn">
                      <strong>{t.riskOverride}:</strong> {card.override_reasons.join('; ')}
                    </div>
                  )}

                  {card.events.flags.length > 0 && (
                    <div className="callout-banner callout-danger">
                      <strong>{t.guardrails}:</strong> {card.events.flags.join(' | ')}
                    </div>
                  )}

                  {bars.length > 0 && (
                    <div style={{ margin: '12px 0' }}>
                      <KlineChart
                        bars={bars}
                        lang={lang}
                        theme={resolvedTheme}
                        entryLow={card.trade_plan.entry_low}
                        entryHigh={card.trade_plan.entry_high}
                        stopLoss={card.trade_plan.stop_loss}
                        takeProfit={card.trade_plan.take_profit}
                      />
                    </div>
                  )}

                  <div className="metric-grid">
                    <div className="metric-tile">
                      <div className="metric-label">{t.entryZone}</div>
                      <div className="metric-value tabular">
                        ${card.trade_plan.entry_low} ~ ${card.trade_plan.entry_high}
                      </div>
                    </div>
                    <div className="metric-tile">
                      <div className="metric-label">{t.riskReward}</div>
                      <div className="metric-value tabular">
                        {card.trade_plan.risk_reward}:1 {card.trade_plan.rr_pass ? '✓' : '!'}
                      </div>
                    </div>
                    <div className="metric-tile">
                      <div className="metric-label">
                        {t.stopLoss} (-{card.trade_plan.risk_pct}%)
                      </div>
                      <div className="metric-value tabular" style={{ color: 'var(--red-text)' }}>
                        ${card.trade_plan.stop_loss}
                      </div>
                    </div>
                    <div className="metric-tile">
                      <div className="metric-label">
                        {t.target} (+{card.trade_plan.reward_pct}%)
                      </div>
                      <div className="metric-value tabular" style={{ color: 'var(--green-text)' }}>
                        ${card.trade_plan.take_profit}
                      </div>
                    </div>
                  </div>

                  <div className="sub-caption tabular" style={{ marginBottom: 6 }}>
                    EMA20 ${card.technical.ema20} ({t.bias} {card.technical.bias_ema20_pct >= 0 ? '+' : ''}
                    {card.technical.bias_ema20_pct}%) · EMA50 ${card.technical.ema50} · RSI14 {card.technical.rsi14} · ATR14 ${card.technical.atr14}
                  </div>
                  <div className="sub-caption tabular" style={{ marginBottom: 6 }}>
                    {t.weekly}: {card.technical.weekly_trend ?? 'N/A'} · MACD {card.technical.macd_hist != null ? `${card.technical.macd_hist >= 0 ? '+' : ''}${card.technical.macd_hist}` : 'N/A'} · {t.rsSpy}:{' '}
                    {card.technical.rs_vs_spy_20d_pct != null
                      ? `${card.technical.rs_vs_spy_20d_pct >= 0 ? '+' : ''}${card.technical.rs_vs_spy_20d_pct}%`
                      : 'N/A'}{' '}
                    · {t.volPrice}: {card.technical.volume_price_signal ?? 'NEUTRAL'}
                  </div>
                  <div className="sub-caption" style={{ marginBottom: 12 }}>
                    {t.regime}: {card.regime.summary}
                  </div>

                  {card.strategy_votes && card.strategy_votes.length > 0 && (
                    <div style={{ marginBottom: 12 }}>
                      <div className="sub-caption" style={{ fontWeight: 600, marginBottom: 6 }}>
                        {t.committeeTitle} (
                        {card.strategy_votes.filter((v) => v.stance === 'BULLISH').length}/
                        {card.strategy_votes.length} BULLISH)
                      </div>
                      <div className="metric-grid" style={{ marginBottom: 0 }}>
                        {card.strategy_votes.map((v) => {
                          const color =
                            v.stance === 'BULLISH'
                              ? 'var(--green-text)'
                              : v.stance === 'BEARISH'
                                ? 'var(--red-text)'
                                : 'var(--orange-text)';
                          return (
                            <div key={v.strategy} className="metric-tile">
                              <div
                                style={{
                                  display: 'flex',
                                  justifyContent: 'space-between',
                                  alignItems: 'center',
                                  gap: 6,
                                  marginBottom: 2,
                                }}
                              >
                                <span className="metric-label" style={{ marginBottom: 0 }}>
                                  {v.strategy}
                                </span>
                                <span
                                  style={{
                                    fontSize: '0.6875rem',
                                    fontWeight: 700,
                                    color,
                                  }}
                                >
                                  {v.stance}
                                </span>
                              </div>
                              <div className="sub-caption" style={{ color: 'var(--label)', lineHeight: '1.15rem' }}>
                                {v.reason}
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  )}

                  {(card.sector || card.analyst_consensus || card.options || card.fundamentals || card.backtest) && (
                    <div className="metric-grid" style={{ gridTemplateColumns: '1fr', gap: 8, marginTop: 0 }}>
                      {card.sector && (
                        <div className="metric-tile">
                          <div className="metric-label">
                            {t.sectorTitle} · {card.sector.sector_name} ({card.sector.etf_symbol})
                          </div>
                          <div className="sub-caption tabular" style={{ color: 'var(--label)' }}>
                            ETF Trend: {card.sector.etf_trend} · RS vs Sector (20d):{' '}
                            {card.sector.rs_vs_sector_20d_pct != null
                              ? `${card.sector.rs_vs_sector_20d_pct >= 0 ? '+' : ''}${card.sector.rs_vs_sector_20d_pct}%`
                              : 'N/A'}
                          </div>
                        </div>
                      )}
                      {card.analyst_consensus && (
                        <div className="metric-tile">
                          <div className="metric-label">
                            {t.analystsTitle} ({card.analyst_consensus.period || 'latest'})
                          </div>
                          <div className="sub-caption tabular" style={{ color: 'var(--label)' }}>
                            {card.analyst_consensus.buy_ratio_pct.toFixed(0)}% Buy · SB {card.analyst_consensus.strong_buy} / B{' '}
                            {card.analyst_consensus.buy} / H {card.analyst_consensus.hold} / S {card.analyst_consensus.sell} / SS{' '}
                            {card.analyst_consensus.strong_sell}
                          </div>
                        </div>
                      )}
                      {card.options && (
                        <div className="metric-tile">
                          <div className="metric-label">
                            {t.optionsTitle} ({card.options.expiration ?? 'near'}) · {card.options.label}
                          </div>
                          <div className="sub-caption tabular" style={{ color: 'var(--label)' }}>
                            P/C Vol {card.options.put_call_volume_ratio ?? 'N/A'} · ATM IV{' '}
                            {card.options.atm_iv_pct != null ? `${card.options.atm_iv_pct}%` : 'N/A'} · Implied Move{' '}
                            {card.options.implied_move_pct != null ? `±${card.options.implied_move_pct}%` : 'N/A'}
                          </div>
                        </div>
                      )}
                      {card.fundamentals && (
                        <div className="metric-tile">
                          <div className="metric-label">{t.fundamentalsTitle}</div>
                          <div className="sub-caption tabular" style={{ color: 'var(--label)' }}>
                            MCap {card.fundamentals.market_cap_b != null ? `$${card.fundamentals.market_cap_b}B` : 'N/A'} · PE{' '}
                            {(card.fundamentals.forward_pe ?? card.fundamentals.trailing_pe) != null
                              ? `${card.fundamentals.forward_pe ?? card.fundamentals.trailing_pe}x`
                              : 'N/A'}{' '}
                            · Rev YoY{' '}
                            {card.fundamentals.revenue_growth_yoy_pct != null
                              ? `${card.fundamentals.revenue_growth_yoy_pct >= 0 ? '+' : ''}${card.fundamentals.revenue_growth_yoy_pct}%`
                              : 'N/A'}{' '}
                            · Beta {card.fundamentals.beta ?? 'N/A'}
                            {card.fundamentals.flags.length > 0 && ` · ⚠ ${card.fundamentals.flags.join(', ')}`}
                          </div>
                        </div>
                      )}
                      {card.backtest && (
                        <div className="metric-tile">
                          <div className="metric-label">{t.backtestTitle}</div>
                          <div className="sub-caption tabular" style={{ color: 'var(--label)' }}>
                            {card.backtest.summary}
                          </div>
                        </div>
                      )}
                    </div>
                  )}

                  <div style={{ fontSize: '0.9375rem', fontWeight: 600 }}>{t.bullCase}</div>
                  <ul className="bullet-list">
                    {card.bull_points.map((p, i) => (
                      <li key={i}>{p}</li>
                    ))}
                  </ul>

                  <div style={{ fontSize: '0.9375rem', fontWeight: 600 }}>{t.bearCase}</div>
                  <ul className="bullet-list">
                    {card.bear_points.map((p, i) => (
                      <li key={i}>{p}</li>
                    ))}
                  </ul>

                  {card.events.recent_sec_filings.length > 0 && (
                    <>
                      <div style={{ fontSize: '0.9375rem', fontWeight: 600 }}>{t.recentSec}</div>
                      <ul className="bullet-list" style={{ fontSize: '0.875rem' }}>
                        {card.events.recent_sec_filings.slice(0, 3).map((f, i) => (
                          <li key={i}>
                            [{f.filing_date}] Form {f.form} — {f.description}
                          </li>
                        ))}
                      </ul>
                    </>
                  )}

                  {card.events.recent_news.length > 0 && (
                    <>
                      <div style={{ fontSize: '0.9375rem', fontWeight: 600 }}>{t.recentNews}</div>
                      <ul className="bullet-list" style={{ fontSize: '0.875rem' }}>
                        {card.events.recent_news.slice(0, 4).map((n, i) => (
                          <li key={i}>
                            [{n.source}] {n.headline}
                          </li>
                        ))}
                      </ul>
                    </>
                  )}

                  <div className="sub-caption tabular" style={{ marginTop: 12 }}>
                    Digest {card.run_digest} · {card.market_time_et}
                  </div>
                </article>
              )}
            </>
          )}

          {tab === 'watchlist' && (
            <>
              <div className="apple-card">
                <div style={{ display: 'flex', gap: 8, marginBottom: 8 }}>
                  <input
                    className="apple-input"
                    style={{ flex: 1 }}
                    value={newSym}
                    onChange={(e) => setNewSym(e.target.value)}
                    onKeyDown={(e) => e.key === 'Enter' && addWatchItem()}
                    placeholder={t.watchlist.symPlaceholder}
                  />
                  <button type="button" className="btn btn-prominent" onClick={addWatchItem}>
                    {t.watchlist.add}
                  </button>
                </div>
                <div style={{ display: 'flex', gap: 8, marginBottom: 12 }}>
                  <input
                    className="apple-input"
                    style={{ flex: 1 }}
                    inputMode="decimal"
                    value={newCost}
                    onChange={(e) => setNewCost(e.target.value)}
                    onKeyDown={(e) => e.key === 'Enter' && addWatchItem()}
                    placeholder={t.costPlaceholder}
                  />
                  <input
                    className="apple-input"
                    style={{ flex: 1 }}
                    value={newNote}
                    onChange={(e) => setNewNote(e.target.value)}
                    onKeyDown={(e) => e.key === 'Enter' && addWatchItem()}
                    placeholder={t.watchlist.notePlaceholder}
                  />
                </div>
                <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                  <button
                    type="button"
                    className="btn btn-prominent btn-sm"
                    disabled={ranking}
                    onClick={runOpportunityRadar}
                  >
                    {ranking ? t.watchlist.rankingBtn : t.watchlist.rankBtn}
                  </button>
                  {!client.isLocal && (
                    <>
                      <button type="button" className="btn btn-tinted btn-sm" onClick={triggerFullScan}>
                        {t.watchlist.scanBtn}
                      </button>
                      <button type="button" className="btn btn-tinted btn-sm" onClick={sendTestNotify}>
                        {t.watchlist.testAlertBtn}
                      </button>
                    </>
                  )}
                </div>
              </div>

              {ranked.length > 0 && (
                <div style={{ marginBottom: 14 }}>
                  <div
                    style={{
                      display: 'flex',
                      justifyContent: 'space-between',
                      alignItems: 'baseline',
                      marginBottom: 6,
                      padding: '0 4px',
                    }}
                  >
                    <strong style={{ fontSize: '0.9375rem' }}>{t.watchlist.rankTitle}</strong>
                    <span className="sub-caption">{t.watchlist.rankTapHint}</span>
                  </div>
                  <div className="grouped-list">
                    {ranked.map((item) => (
                      <button
                        key={item.symbol}
                        type="button"
                        className="list-row list-row-btn"
                        style={{ flexDirection: 'column', alignItems: 'stretch', gap: 4 }}
                        onClick={() => runAnalyze(item.symbol)}
                      >
                        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                          <div className="tabular">
                            <strong style={{ fontSize: '1rem' }}>{item.symbol}</strong>{' '}
                            <span>${item.price.toFixed(2)}</span>{' '}
                            <span
                              style={{
                                fontSize: '0.8125rem',
                                fontWeight: 600,
                                color: item.change_pct >= 0 ? 'var(--green-text)' : 'var(--red-text)',
                              }}
                            >
                              {item.change_pct >= 0 ? '+' : ''}
                              {item.change_pct.toFixed(2)}%
                            </span>
                          </div>
                          <span className={pillClass(item.action)}>{t.actions[item.action]}</span>
                        </div>
                        <div className="sub-caption tabular">
                          {t.techScore} {item.technical_score} · R:R {item.risk_reward}:1 ·{' '}
                          {item.distance_to_entry_pct === 0
                            ? t.watchlist.rankInZone
                            : `${t.entryZone} ${item.distance_to_entry_pct > 0 ? '+' : ''}${item.distance_to_entry_pct}%`}{' '}
                          · RS20{' '}
                          {item.rs_vs_spy_20d_pct != null
                            ? `${item.rs_vs_spy_20d_pct >= 0 ? '+' : ''}${item.rs_vs_spy_20d_pct}%`
                            : 'N/A'}
                        </div>
                      </button>
                    ))}
                  </div>
                </div>
              )}

              <div className="grouped-list">
                {watchlist.length === 0 ? (
                  <div className="list-row">
                    <span className="sub-caption">{t.watchlist.empty}</span>
                  </div>
                ) : (
                  watchlist.map((w) => (
                    <div key={w.symbol} className="list-row">
                      <div>
                        <strong style={{ fontSize: '1rem' }}>{w.symbol}</strong>
                        {w.avg_cost != null && (
                          <span className="sub-caption tabular" style={{ marginLeft: 8 }}>
                            Avg ${w.avg_cost}
                          </span>
                        )}
                        {w.note && <div className="sub-caption">{w.note}</div>}
                      </div>
                      <div style={{ display: 'flex', gap: 8 }}>
                        <button
                          type="button"
                          className="btn btn-tinted btn-sm"
                          onClick={() => runAnalyze(w.symbol)}
                        >
                          {t.watchlist.check}
                        </button>
                        <button
                          type="button"
                          className="btn btn-plain btn-sm"
                          style={{ color: 'var(--red-text)' }}
                          onClick={() => removeWatchItem(w.symbol)}
                        >
                          {t.watchlist.remove}
                        </button>
                      </div>
                    </div>
                  ))
                )}
              </div>
            </>
          )}

          {tab === 'history' && (
            <>
              <div className="apple-card">
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, marginBottom: outcome ? 12 : 0 }}>
                  <strong style={{ fontSize: '1.0625rem' }}>{t.history.title}</strong>
                  <button type="button" className="btn btn-prominent btn-sm" onClick={runEvaluateOutcomes}>
                    {t.history.evaluateBtn}
                  </button>
                </div>
                {outcome && (
                  <div className="metric-grid" style={{ gridTemplateColumns: 'repeat(4, 1fr)', marginBottom: 0 }}>
                    <div className="metric-tile" style={{ textAlign: 'center' }}>
                      <div className="metric-label">{t.history.evaluated}</div>
                      <div className="metric-value tabular">{outcome.evaluated_count}</div>
                    </div>
                    <div className="metric-tile" style={{ textAlign: 'center' }}>
                      <div className="metric-label">{t.history.hitTarget}</div>
                      <div className="metric-value tabular" style={{ color: 'var(--green-text)' }}>
                        {outcome.hit_target}
                      </div>
                    </div>
                    <div className="metric-tile" style={{ textAlign: 'center' }}>
                      <div className="metric-label">{t.history.hitStop}</div>
                      <div className="metric-value tabular" style={{ color: 'var(--red-text)' }}>
                        {outcome.hit_stop}
                      </div>
                    </div>
                    <div className="metric-tile" style={{ textAlign: 'center' }}>
                      <div className="metric-label">{t.history.winRate}</div>
                      <div className="metric-value tabular">
                        {outcome.win_rate_pct != null ? `${outcome.win_rate_pct}%` : 'N/A'}
                      </div>
                    </div>
                  </div>
                )}
              </div>

              <div className="grouped-list">
                {history.length === 0 ? (
                  <div className="list-row">
                    <span className="sub-caption">{t.history.empty}</span>
                  </div>
                ) : (
                  history.map((r) => (
                    <button
                      key={r.id}
                      type="button"
                      className="list-row list-row-btn"
                      style={{ flexDirection: 'column', alignItems: 'stretch', gap: 4 }}
                      onClick={() => {
                        setCard(r.card);
                        setSymbol(r.symbol);
                        setTab('radar');
                        client
                          .chartBars(r.symbol, '6mo')
                          .then((d) => setBars(d.bars || []))
                          .catch(() => {});
                      }}
                    >
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                        <div className="tabular">
                          <strong>{r.symbol}</strong>{' '}
                          <span style={{ fontSize: '0.9375rem' }}>${r.spot_price.toFixed(2)}</span>
                          <span className="sub-caption" style={{ marginLeft: 8 }}>
                            R:R {r.risk_reward}:1
                          </span>
                        </div>
                        <span className={pillClass(r.action)}>{t.actions[r.action]}</span>
                      </div>
                      <div style={{ fontSize: '0.875rem', lineHeight: '1.25rem' }}>{r.one_liner}</div>
                      <div className="sub-caption tabular">
                        {r.created_at.slice(0, 16).replace('T', ' ')} UTC
                        {r.outcome_status && (
                          <span
                            style={{
                              marginLeft: 10,
                              fontWeight: 600,
                              color:
                                r.outcome_status === 'HIT_TARGET'
                                  ? 'var(--green-text)'
                                  : r.outcome_status === 'HIT_STOP'
                                    ? 'var(--red-text)'
                                    : 'var(--orange-text)',
                            }}
                          >
                            {t.history.outcome}: {r.outcome_status} (
                            {r.outcome_return_pct != null
                              ? `${r.outcome_return_pct >= 0 ? '+' : ''}${r.outcome_return_pct}%`
                              : '—'}
                            )
                          </span>
                        )}
                      </div>
                    </button>
                  ))
                )}
              </div>
            </>
          )}

          {tab === 'settings' && (
            <SettingsPanel
              lang={lang}
              runMode={runMode}
              onChangeRunMode={handleChangeRunMode}
              themePref={themePref}
              onChangeTheme={setThemePref}
              serverUrl={serverUrl}
              token={token}
              status={status}
              onSaveConnection={saveConnection}
              onRefresh={refreshData}
              onTestNotify={sendTestNotify}
              onToast={showToast}
              onError={(msg) => setError(msg)}
            />
          )}
        </main>
      </div>

      {/* Mobile Floating Liquid Glass Tab Bar (< 900px) */}
      <div className="tab-bar-wrap">
        <nav className="tab-bar glass" aria-label="Tab Bar">
          {navItems.map((item) => (
            <button
              key={item.key}
              type="button"
              className={`tab-btn${tab === item.key ? ' active' : ''}`}
              aria-current={tab === item.key ? 'page' : undefined}
              onClick={() => setTab(item.key)}
            >
              {item.icon}
              <span>{item.label}</span>
            </button>
          ))}
        </nav>
      </div>
    </div>
  );
}
