pub const MANIFEST_JSON: &str = r##"{
  "name": "US Stock Radar",
  "short_name": "US Radar",
  "start_url": "/",
  "display": "standalone",
  "background_color": "#081C4A",
  "theme_color": "#081C4A",
  "description": "3-second US equity buy/sell decision radar",
  "icons": [
    { "src": "/icon-192.png", "sizes": "192x192", "type": "image/png" },
    { "src": "/icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any maskable" }
  ]
}"##;

pub const INDEX_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0, viewport-fit=cover" />
  <meta name="theme-color" content="#0b1120" />
  <meta name="apple-mobile-web-app-capable" content="yes" />
  <meta name="apple-mobile-web-app-status-bar-style" content="black-translucent" />
  <link rel="manifest" href="/manifest.webmanifest" />
  <title>US Stock Radar · 3-Second Buy/Sell Decisions</title>
  <style>
    :root { --bg:#0b1120; --card:#111827; --border:#1f2937; --text:#f3f4f6; --muted:#9ca3af; --green:#10b981; --yellow:#f59e0b; --red:#ef4444; --blue:#3b82f6; }
    * { box-sizing:border-box; }
    body { margin:0; font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif; background:var(--bg); color:var(--text); padding:16px 14px 48px; max-width:680px; margin-inline:auto; }
    header { display:flex; justify-content:space-between; align-items:center; margin-bottom:14px; }
    h1 { font-size:18px; margin:0; }
    .row { display:flex; gap:8px; margin-bottom:12px; }
    input { flex:1; background:#1f2937; border:1px solid #374151; color:var(--text); border-radius:10px; padding:11px 12px; font-size:15px; outline:none; }
    button { background:var(--blue); color:#fff; border:none; border-radius:10px; padding:11px 16px; font-size:15px; font-weight:600; cursor:pointer; }
    button.secondary { background:#1f2937; color:var(--text); font-size:13px; padding:8px 12px; }
    button:disabled { opacity:.5; }
    .chips { display:flex; flex-wrap:wrap; gap:6px; margin-bottom:14px; }
    .chip { background:#1e293b; border:1px solid #334155; color:#e2e8f0; border-radius:999px; padding:6px 12px; font-size:13px; cursor:pointer; }
    .card { background:var(--card); border:1px solid var(--border); border-radius:14px; padding:16px; margin-bottom:12px; }
    .badge { display:inline-block; padding:4px 10px; border-radius:999px; font-size:13px; font-weight:700; }
    .BUY { background:rgba(16,185,129,.18); color:var(--green); }
    .WAIT_PULLBACK { background:rgba(245,158,11,.18); color:var(--yellow); }
    .SELL_REDUCE, .AVOID { background:rgba(239,68,68,.18); color:var(--red); }
    .grid { display:grid; grid-template-columns:repeat(2,1fr); gap:8px; margin:12px 0; }
    .metric { background:#0f172a; border-radius:10px; padding:10px; }
    .metric small { display:block; color:var(--muted); font-size:11px; margin-bottom:4px; }
    .metric strong { font-size:15px; }
    ul { margin:6px 0 0; padding-left:18px; font-size:13px; line-height:1.5; color:#d1d5db; }
    .muted { color:var(--muted); font-size:12px; }
    .warn { color:#fbbf24; font-size:12px; margin-top:6px; }
  </style>
</head>
<body>
  <header>
    <h1>US Stock Radar</h1>
    <button class="secondary" onclick="promptToken()">Token</button>
  </header>

  <div class="row">
    <input id="sym" placeholder="US ticker (e.g. NVDA, AAPL)" autocomplete="off" />
    <button id="goBtn" onclick="analyzeInput()">Analyze</button>
  </div>

  <div id="watchlist" class="chips"></div>
  <div id="result"></div>
  <div id="history"></div>

  <script>
    const getToken = () => localStorage.getItem('radar_token') || '';
    const headers = () => {
      const h = { 'Content-Type': 'application/json' };
      if (getToken()) h['X-Radar-Token'] = getToken();
      return h;
    };
    function promptToken() {
      const t = prompt('Enter RADAR_ACCESS_TOKEN (leave blank if disabled)', getToken());
      if (t !== null) { localStorage.setItem('radar_token', t.trim()); loadInit(); }
    }
    async function api(path, opts = {}) {
      const res = await fetch(path, { ...opts, headers: { ...headers(), ...(opts.headers || {}) } });
      if (!res.ok) throw new Error(`HTTP ${res.status}: ${await res.text()}`);
      return res.json();
    }
    function renderCard(c) {
      const act = c.action;
      const labels = { BUY:'🟢 BUY', WAIT_PULLBACK:'🟡 WAIT PULLBACK', SELL_REDUCE:'🔴 SELL / REDUCE', AVOID:'⛔ AVOID' };
      const overrideHtml = c.overridden_by_guardrail
        ? `<div class="warn">Risk Override: ${c.override_reasons.join('; ')}</div>` : '';
      const flagsHtml = c.events.flags.length
        ? `<div class="warn">Guardrails: ${c.events.flags.join(' | ')}</div>` : '';
      return `
        <div class="card">
          <div style="display:flex;justify-content:space-between;align-items:center;">
            <div><strong style="font-size:20px;">${c.symbol}</strong> <span style="font-size:16px;">$${c.quote.price.toFixed(2)}</span> <span class="muted">(${c.quote.change_pct >= 0 ? '+' : ''}${c.quote.change_pct.toFixed(2)}%)</span></div>
            <span class="badge ${act}">${labels[act] || act}</span>
          </div>
          <p style="margin:10px 0 6px;font-size:14px;line-height:1.5;">${c.one_liner}</p>
          <div class="muted">Confidence ${c.confidence}/100 · Tech ${c.technical.technical_score}/100 · ${c.llm_model || 'Deterministic'}</div>
          ${overrideHtml}${flagsHtml}
          <div class="grid">
            <div class="metric"><small>Entry Zone</small><strong>$${c.trade_plan.entry_low} ~ $${c.trade_plan.entry_high}</strong></div>
            <div class="metric"><small>Risk / Reward</small><strong>${c.trade_plan.risk_reward}:1 ${c.trade_plan.rr_pass ? '✅' : '⚠️'}</strong></div>
            <div class="metric"><small>Stop Loss (-${c.trade_plan.risk_pct}%)</small><strong style="color:var(--red);">$${c.trade_plan.stop_loss}</strong></div>
            <div class="metric"><small>Target (+${c.trade_plan.reward_pct}%)</small><strong style="color:var(--green);">$${c.trade_plan.take_profit}</strong></div>
          </div>
          <div class="muted" style="margin-bottom:6px;">Regime: ${c.regime.summary}</div>
          <div style="font-size:13px;font-weight:600;margin-top:8px;">Bull Case</div>
          <ul>${(c.bull_points || []).map(x => `<li>${x}</li>`).join('')}</ul>
          <div style="font-size:13px;font-weight:600;margin-top:8px;">Bear / Risks</div>
          <ul>${(c.bear_points || []).map(x => `<li>${x}</li>`).join('')}</ul>
          ${c.events.recent_news.length ? `<div style="font-size:13px;font-weight:600;margin-top:8px;">Recent News</div><ul>${c.events.recent_news.slice(0,3).map(n => `<li>[${n.source}] ${n.headline}</li>`).join('')}</ul>` : ''}
          <div class="muted" style="margin-top:10px;">Digest: ${c.run_digest} · ${c.market_time_et}</div>
        </div>`;
    }
    async function analyze(sym) {
      const clean = (sym || '').trim().toUpperCase();
      if (!clean) return;
      const btn = document.getElementById('goBtn');
      const box = document.getElementById('result');
      btn.disabled = true;
      box.innerHTML = `<div class="card muted">Analyzing ${clean} (quote + SEC + indicators + LLM verdict)...</div>`;
      try {
        const card = await api(`/api/analyze/${encodeURIComponent(clean)}`, { method: 'POST' });
        box.innerHTML = renderCard(card);
        loadHistory();
      } catch (e) {
        box.innerHTML = `<div class="card warn">Analysis failed: ${e.message}</div>`;
      } finally {
        btn.disabled = false;
      }
    }
    function analyzeInput() { analyze(document.getElementById('sym').value); }
    document.getElementById('sym').addEventListener('keydown', e => { if (e.key === 'Enter') analyzeInput(); });

    async function loadWatchlist() {
      try {
        const items = await api('/api/watchlist');
        document.getElementById('watchlist').innerHTML = items.map(i => `<span class="chip" onclick="analyze('${i.symbol}')">${i.symbol}</span>`).join('');
      } catch (_) {}
    }
    async function loadHistory() {
      try {
        const rows = await api('/api/history?limit=8');
        if (!rows.length) return;
        document.getElementById('history').innerHTML = `<div class="muted" style="margin:12px 0 6px;">Recent Decisions</div>` + rows.map(r => `
          <div class="card" style="padding:12px;cursor:pointer;" onclick="analyze('${r.symbol}')">
            <div style="display:flex;justify-content:space-between;">
              <strong>${r.symbol} $${r.spot_price.toFixed(2)}</strong>
              <span class="badge ${r.action}">${r.action}</span>
            </div>
            <div class="muted" style="margin-top:4px;">${r.one_liner}</div>
          </div>`).join('');
      } catch (_) {}
    }
    function loadInit() { loadWatchlist(); loadHistory(); }
    loadInit();
  </script>
</body>
</html>
"##;
