import { useEffect, useState } from 'react';
import { createRadarClient, isTauriRuntime, type RunMode } from '../api';
import { COPY, type Lang } from '../i18n';
import type { ThemePreference } from '../theme';
import type { ConfigStatus, ProviderUsageSummary, SettingFieldView } from '../types';

interface FieldSpec {
  key: string;
  docUrl?: string;
  isSecret?: boolean;
}

interface SectionSpec {
  id: 'llm' | 'data' | 'risk' | 'schedule' | 'security';
  fields: FieldSpec[];
}

const SECTIONS: SectionSpec[] = [
  {
    id: 'llm',
    fields: [
      { key: 'OPENAI_API_KEY', isSecret: true, docUrl: 'https://platform.openai.com/api-keys' },
      { key: 'OPENAI_BASE_URL' },
      { key: 'OPENAI_MODEL' },
    ],
  },
  {
    id: 'data',
    fields: [
      { key: 'FINNHUB_API_KEY', isSecret: true, docUrl: 'https://finnhub.io/register' },
      { key: 'BRAVE_API_KEY', isSecret: true, docUrl: 'https://brave.com/search/api/' },
      { key: 'ALPACA_API_KEY', isSecret: true, docUrl: 'https://app.alpaca.markets/signup' },
      { key: 'ALPACA_API_SECRET', isSecret: true },
      { key: 'SEC_USER_AGENT' },
    ],
  },
  {
    id: 'risk',
    fields: [
      { key: 'RADAR_MAX_BIAS_EMA20_PCT' },
      { key: 'RADAR_MIN_RISK_REWARD' },
      { key: 'RADAR_EARNINGS_LOCK_DAYS' },
      { key: 'RADAR_HIGH_VIX_THRESHOLD' },
    ],
  },
  {
    id: 'schedule',
    fields: [
      { key: 'RADAR_SCHEDULE_ET_TIMES' },
      { key: 'RADAR_INTRADAY_POLL_MINUTES' },
      { key: 'RADAR_ALERT_COOLDOWN_MINUTES' },
      { key: 'TELEGRAM_BOT_TOKEN', isSecret: true, docUrl: 'https://t.me/BotFather' },
      { key: 'TELEGRAM_CHAT_ID', docUrl: 'https://t.me/userinfobot' },
      { key: 'DISCORD_WEBHOOK_URL', isSecret: true },
    ],
  },
  {
    id: 'security',
    fields: [{ key: 'RADAR_ACCESS_TOKEN', isSecret: true }],
  },
];

interface Props {
  lang: Lang;
  runMode: RunMode;
  onChangeRunMode: (next: RunMode) => void;
  themePref: ThemePreference;
  onChangeTheme: (next: ThemePreference) => void;
  serverUrl: string;
  token: string;
  status: ConfigStatus | null;
  onSaveConnection: (nextUrl: string, nextToken: string) => void;
  onRefresh: () => void;
  onTestNotify: () => void;
  onToast: (msg: string) => void;
  onError: (msg: string) => void;
}

export function SettingsPanel({
  lang,
  runMode,
  onChangeRunMode,
  themePref,
  onChangeTheme,
  serverUrl,
  token,
  status,
  onSaveConnection,
  onRefresh,
  onTestNotify,
  onToast,
  onError,
}: Props) {
  const t = COPY[lang].settings;
  const tt = COPY[lang].theme;
  const tauriAvailable = isTauriRuntime();
  const [localUrl, setLocalUrl] = useState(serverUrl);
  const [localToken, setLocalToken] = useState(token);
  const [fields, setFields] = useState<Record<string, SettingFieldView>>({});
  const [draft, setDraft] = useState<Record<string, string>>({});
  const [usage, setUsage] = useState<ProviderUsageSummary[]>([]);
  const [saving, setSaving] = useState(false);
  const [loading, setLoading] = useState(false);

  const client = createRadarClient({ mode: runMode, serverUrl, token });

  async function loadServerSettings() {
    setLoading(true);
    try {
      const [list, usageList] = await Promise.all([
        client.getSettings(),
        client.getUsage().catch(() => [] as ProviderUsageSummary[]),
      ]);
      const map: Record<string, SettingFieldView> = {};
      const nextDraft: Record<string, string> = {};
      for (const f of list) {
        map[f.key] = f;
        nextDraft[f.key] = f.is_secret ? '' : (f.value ?? '');
      }
      setFields(map);
      setDraft(nextDraft);
      setUsage(usageList);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    loadServerSettings();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [runMode, serverUrl, token]);

  async function saveServerSettings() {
    setSaving(true);
    try {
      const values: Record<string, string> = {};
      for (const [k, v] of Object.entries(draft)) {
        const trimmed = v.trim();
        if (fields[k]?.is_secret) {
          if (trimmed) values[k] = trimmed;
        } else if (trimmed !== (fields[k]?.value ?? '')) {
          values[k] = trimmed;
        }
      }
      const updated = await client.updateSettings(values, []);
      const map: Record<string, SettingFieldView> = {};
      const nextDraft: Record<string, string> = {};
      for (const f of updated) {
        map[f.key] = f;
        nextDraft[f.key] = f.is_secret ? '' : (f.value ?? '');
      }
      setFields(map);
      setDraft(nextDraft);

      if (values.RADAR_ACCESS_TOKEN) {
        setLocalToken(values.RADAR_ACCESS_TOKEN);
        onSaveConnection(localUrl, values.RADAR_ACCESS_TOKEN);
      }
      onRefresh();
      onToast(t.savedToast);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  }

  async function clearSecret(key: string) {
    try {
      await client.updateSettings({}, [key]);
      await loadServerSettings();
      onRefresh();
      onToast(t.clearedToast(key));
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    }
  }

  const sourceLabel = (src?: string) => {
    if (src === 'db') return t.sourceDb;
    if (src === 'env') return t.sourceEnv;
    return t.sourceDefault;
  };

  return (
    <div>
      {/* Storage & Run Mode Segmented Control */}
      <div className="section-header">{t.modeSection}</div>
      <div className="apple-card" style={{ marginBottom: 22 }}>
        <div className="segmented" role="radiogroup" aria-label={t.modeSection} style={{ marginBottom: 10 }}>
          <button
            type="button"
            role="radio"
            aria-checked={runMode === 'local'}
            disabled={!tauriAvailable}
            className={`segment-item${runMode === 'local' ? ' selected' : ''}`}
            style={{ opacity: tauriAvailable ? 1 : 0.45 }}
            onClick={() => tauriAvailable && onChangeRunMode('local')}
          >
            {t.modeLocal}
          </button>
          <button
            type="button"
            role="radio"
            aria-checked={runMode === 'vps'}
            className={`segment-item${runMode === 'vps' ? ' selected' : ''}`}
            onClick={() => onChangeRunMode('vps')}
          >
            {t.modeVps}
          </button>
        </div>
        <div className="sub-caption">
          {!tauriAvailable
            ? t.modeLocalRequiresApp
            : runMode === 'local'
              ? t.modeLocalHint
              : t.modeVpsHint}
        </div>
      </div>

      {/* Appearance Segmented Control */}
      <div className="section-header">{tt.section}</div>
      <div className="apple-card" style={{ marginBottom: 22 }}>
        <div className="segmented" role="radiogroup" aria-label={tt.section}>
          {([
            ['system', tt.system],
            ['light', tt.light],
            ['dark', tt.dark],
          ] as Array<[ThemePreference, string]>).map(([mode, label]) => (
            <button
              key={mode}
              type="button"
              role="radio"
              aria-checked={themePref === mode}
              className={`segment-item${themePref === mode ? ' selected' : ''}`}
              onClick={() => onChangeTheme(mode)}
            >
              {label}
            </button>
          ))}
        </div>
      </div>

      {/* API Quota & Usage */}
      {usage.length > 0 && (
        <>
          <div className="section-header">{t.usageSection}</div>
          <div className="grouped-list">
            {usage.map((u) => {
              const nameMap: Record<string, string> = {
                llm: 'LLM',
                finnhub: 'Finnhub',
                sec_edgar: 'SEC EDGAR',
                yahoo_finance: 'Yahoo Finance',
              };
              const fmtTok = (n: number) => (n >= 1000 ? `${(n / 1000).toFixed(1)}k` : `${n}`);
              return (
                <div key={u.provider} className="list-row">
                  <div>
                    <strong style={{ fontSize: '0.9375rem' }}>{nameMap[u.provider] ?? u.provider}</strong>
                    <div className="sub-caption tabular">
                      {t.usageToday} {u.today_calls} · {t.usageMonth} {u.month_calls}
                      {u.provider === 'llm' && (u.today_tokens > 0 || u.month_tokens > 0)
                        ? ` · ${fmtTok(u.today_tokens)}/${fmtTok(u.month_tokens)} ${t.usageTokens}`
                        : ''}
                    </div>
                  </div>
                  <div style={{ textAlign: 'right' }}>
                    {u.rl_remaining != null && u.rl_limit != null ? (
                      <span
                        className="tabular"
                        style={{
                          fontSize: '0.8125rem',
                          fontWeight: 600,
                          color: u.rl_remaining <= Math.max(3, u.rl_limit * 0.15) ? 'var(--red-text)' : 'var(--green-text)',
                        }}
                      >
                        {t.usageRemaining} {u.rl_remaining}/{u.rl_limit}
                      </span>
                    ) : u.today_rate_limited > 0 ? (
                      <span style={{ fontSize: '0.8125rem', fontWeight: 600, color: 'var(--red-text)' }}>
                        {t.usageRateLimited} ({u.today_rate_limited})
                      </span>
                    ) : (
                      <span className="sub-caption">
                        {u.provider === 'sec_edgar' || u.provider === 'yahoo_finance' ? t.usageFree : '—'}
                      </span>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </>
      )}

      {/* Device Connection (Remote VPS mode only) */}
      {runMode === 'vps' && (
        <>
          <div className="section-header">{t.connTitle}</div>
          <div className="apple-card" style={{ marginBottom: 22 }}>
            <div className="sub-caption" style={{ marginBottom: 10 }}>
              {t.connHint}
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <input
                className="apple-input"
                value={localUrl}
                onChange={(e) => setLocalUrl(e.target.value)}
                placeholder={t.urlPlaceholder}
              />
              <input
                className="apple-input"
                type="password"
                value={localToken}
                onChange={(e) => setLocalToken(e.target.value)}
                placeholder={t.tokenPlaceholder}
              />
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className="btn btn-tinted btn-sm"
                  onClick={() => onSaveConnection(localUrl, localToken)}
                >
                  {t.applyConn}
                </button>
                {status && (
                  <div className="sub-caption">
                    LLM {status.llm_enabled ? '✓' : '—'} · Finnhub {status.finnhub_enabled ? '✓' : '—'} · TG {status.telegram_enabled ? '✓' : '—'} · Discord {status.discord_enabled ? '✓' : '—'}
                  </div>
                )}
              </div>
            </div>
          </div>
        </>
      )}

      {/* Server Settings Grouped Sections */}
      {loading && Object.keys(fields).length === 0 ? (
        <div className="sub-caption" style={{ textAlign: 'center', padding: 20 }}>
          {t.loading}
        </div>
      ) : (
        SECTIONS.map((section) => (
          <div key={section.id}>
            <div className="section-header">{t.sections[section.id]}</div>
            <div className="grouped-list">
              {section.fields.map((spec) => {
                const view = fields[spec.key];
                const meta = t.fields[spec.key];
                return (
                  <div key={spec.key} className="list-row" style={{ flexDirection: 'column', alignItems: 'stretch', gap: 8 }}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                      <label style={{ fontSize: '0.9375rem', fontWeight: 500 }}>
                        {meta?.label ?? spec.key}
                        {spec.docUrl && (
                          <a
                            href={spec.docUrl}
                            target="_blank"
                            rel="noreferrer"
                            style={{ marginLeft: 8, color: 'var(--accent-text)', fontSize: '0.8125rem', textDecoration: 'none' }}
                          >
                            {t.getKey}
                          </a>
                        )}
                      </label>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                        {view && (
                          <span
                            style={{
                              fontSize: '0.75rem',
                              fontWeight: 500,
                              color: view.is_set ? 'var(--green-text)' : 'var(--label-2)',
                            }}
                          >
                            {view.is_secret
                              ? view.is_set
                                ? `${t.setLabel} ${view.masked ?? ''} (${sourceLabel(view.source)})`
                                : t.notSet
                              : sourceLabel(view.source)}
                          </span>
                        )}
                        {spec.isSecret && view?.source === 'db' && (
                          <button
                            type="button"
                            className="btn-plain"
                            style={{ color: 'var(--red-text)', fontSize: '0.75rem', minHeight: 28, padding: '0 4px', border: 'none', background: 'transparent', cursor: 'pointer' }}
                            onClick={() => clearSecret(spec.key)}
                          >
                            {t.clear}
                          </button>
                        )}
                      </div>
                    </div>
                    <input
                      className="apple-input"
                      type={spec.isSecret ? 'password' : 'text'}
                      value={draft[spec.key] ?? ''}
                      onChange={(e) => setDraft((prev) => ({ ...prev, [spec.key]: e.target.value }))}
                      placeholder={
                        spec.isSecret && view?.is_set
                          ? t.configuredPlaceholder(view.masked ?? '***')
                          : (meta?.placeholder ?? '')
                      }
                    />
                    {meta?.hint && <div className="sub-caption">{meta.hint}</div>}
                  </div>
                );
              })}
            </div>
          </div>
        ))
      )}

      {/* Solid Content-Layer Action Card (avoids stacking glass above the bottom Tab Bar) */}
      <div className="apple-card" style={{ display: 'flex', gap: 10, marginTop: 8 }}>
        <button
          type="button"
          className="btn btn-prominent"
          style={{ flex: 1 }}
          disabled={saving}
          onClick={saveServerSettings}
        >
          {saving ? t.savingBtn : t.saveBtn}
        </button>
        <button
          type="button"
          className="btn btn-tinted"
          onClick={onTestNotify}
        >
          {t.testBtn}
        </button>
      </div>
    </div>
  );
}
