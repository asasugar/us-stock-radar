import { useEffect, useState } from 'react';
import { COPY, type Lang } from '../i18n';
import type { ConfigStatus, SettingFieldView } from '../types';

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
  base: string;
  serverUrl: string;
  token: string;
  status: ConfigStatus | null;
  authHeaders: () => Record<string, string>;
  onSaveConnection: (nextUrl: string, nextToken: string) => void;
  onRefresh: () => void;
  onTestNotify: () => void;
  onToast: (msg: string) => void;
  onError: (msg: string) => void;
}

export function SettingsPanel({
  lang,
  base,
  serverUrl,
  token,
  status,
  authHeaders,
  onSaveConnection,
  onRefresh,
  onTestNotify,
  onToast,
  onError,
}: Props) {
  const t = COPY[lang].settings;
  const [localUrl, setLocalUrl] = useState(serverUrl);
  const [localToken, setLocalToken] = useState(token);
  const [fields, setFields] = useState<Record<string, SettingFieldView>>({});
  const [draft, setDraft] = useState<Record<string, string>>({});
  const [saving, setSaving] = useState(false);
  const [loading, setLoading] = useState(false);

  async function loadServerSettings() {
    setLoading(true);
    try {
      const res = await fetch(`${base}/api/settings`, { headers: authHeaders() });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const list: SettingFieldView[] = await res.json();
      const map: Record<string, SettingFieldView> = {};
      const nextDraft: Record<string, string> = {};
      for (const f of list) {
        map[f.key] = f;
        nextDraft[f.key] = f.is_secret ? '' : (f.value ?? '');
      }
      setFields(map);
      setDraft(nextDraft);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    loadServerSettings();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [base, token]);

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
      const res = await fetch(`${base}/api/settings`, {
        method: 'PUT',
        headers: authHeaders(),
        body: JSON.stringify({ values, clear_keys: [] }),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}: ${await res.text()}`);
      const updated: SettingFieldView[] = await res.json();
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
      const res = await fetch(`${base}/api/settings`, {
        method: 'PUT',
        headers: authHeaders(),
        body: JSON.stringify({ values: {}, clear_keys: [key] }),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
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
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <div style={{ background: '#111827', border: '1px solid #1f2937', borderRadius: 14, padding: 14 }}>
        <div style={{ fontSize: 14, fontWeight: 700, marginBottom: 8 }}>{t.connTitle}</div>
        <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 6 }}>{t.connHint}</div>
        <input
          value={localUrl}
          onChange={(e) => setLocalUrl(e.target.value)}
          placeholder={t.urlPlaceholder}
          style={{ width: '100%', padding: 10, borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', marginBottom: 8, boxSizing: 'border-box', fontSize: 14 }}
        />
        <input
          type="password"
          value={localToken}
          onChange={(e) => setLocalToken(e.target.value)}
          placeholder={t.tokenPlaceholder}
          style={{ width: '100%', padding: 10, borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', marginBottom: 10, boxSizing: 'border-box', fontSize: 14 }}
        />
        <button
          onClick={() => onSaveConnection(localUrl, localToken)}
          style={{ background: '#1f2937', color: '#e5e7eb', border: '1px solid #374151', borderRadius: 8, padding: '8px 14px', fontSize: 13, fontWeight: 600 }}
        >
          {t.applyConn}
        </button>
        {status && (
          <div style={{ fontSize: 12, color: '#9ca3af', marginTop: 10, lineHeight: 1.6 }}>
            LLM {status.llm_enabled ? '✅' : '❌'} · Finnhub {status.finnhub_enabled ? '✅' : '❌'} ·
            Telegram {status.telegram_enabled ? '✅' : '❌'} · Discord {status.discord_enabled ? '✅' : '❌'}
          </div>
        )}
      </div>

      {loading && Object.keys(fields).length === 0 ? (
        <div style={{ color: '#9ca3af', fontSize: 13, textAlign: 'center', padding: 16 }}>{t.loading}</div>
      ) : (
        SECTIONS.map((section) => (
          <div key={section.id} style={{ background: '#111827', border: '1px solid #1f2937', borderRadius: 14, padding: 14 }}>
            <div style={{ fontSize: 14, fontWeight: 700, marginBottom: 10 }}>{t.sections[section.id]}</div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              {section.fields.map((spec) => {
                const view = fields[spec.key];
                const meta = t.fields[spec.key];
                return (
                  <div key={spec.key}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 4 }}>
                      <label style={{ fontSize: 12, color: '#e5e7eb', fontWeight: 600 }}>
                        {meta?.label ?? spec.key}
                        {spec.docUrl && (
                          <a
                            href={spec.docUrl}
                            target="_blank"
                            rel="noreferrer"
                            style={{ marginLeft: 6, color: '#60a5fa', fontWeight: 400, textDecoration: 'none' }}
                          >
                            {t.getKey}
                          </a>
                        )}
                      </label>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                        {view && (
                          <span style={{ fontSize: 11, color: view.is_set ? '#10b981' : '#9ca3af' }}>
                            {view.is_secret
                              ? view.is_set
                                ? `${t.setLabel} ${view.masked ?? ''} (${sourceLabel(view.source)})`
                                : t.notSet
                              : sourceLabel(view.source)}
                          </span>
                        )}
                        {spec.isSecret && view?.source === 'db' && (
                          <button
                            onClick={() => clearSecret(spec.key)}
                            style={{ background: 'transparent', color: '#f87171', border: 'none', fontSize: 11, cursor: 'pointer', padding: 0 }}
                          >
                            {t.clear}
                          </button>
                        )}
                      </div>
                    </div>
                    <input
                      type={spec.isSecret ? 'password' : 'text'}
                      value={draft[spec.key] ?? ''}
                      onChange={(e) => setDraft((prev) => ({ ...prev, [spec.key]: e.target.value }))}
                      placeholder={
                        spec.isSecret && view?.is_set
                          ? t.configuredPlaceholder(view.masked ?? '***')
                          : (meta?.placeholder ?? '')
                      }
                      style={{
                        width: '100%',
                        padding: '9px 10px',
                        borderRadius: 8,
                        background: '#1f2937',
                        border: '1px solid #374151',
                        color: '#fff',
                        fontSize: 13,
                        boxSizing: 'border-box',
                      }}
                    />
                    {meta?.hint && <div style={{ fontSize: 11, color: '#9ca3af', marginTop: 3 }}>{meta.hint}</div>}
                  </div>
                );
              })}
            </div>
          </div>
        ))
      )}

      <div style={{ display: 'flex', gap: 8, position: 'sticky', bottom: 12, background: '#0b1120', padding: '10px 0', borderTop: '1px solid #1f2937' }}>
        <button
          disabled={saving}
          onClick={saveServerSettings}
          style={{ flex: 1, background: '#2563eb', color: '#fff', border: 'none', borderRadius: 10, padding: '12px 14px', fontSize: 14, fontWeight: 700, opacity: saving ? 0.6 : 1 }}
        >
          {saving ? t.savingBtn : t.saveBtn}
        </button>
        <button
          onClick={onTestNotify}
          style={{ background: '#059669', color: '#fff', border: 'none', borderRadius: 10, padding: '12px 14px', fontSize: 13, fontWeight: 600 }}
        >
          {t.testBtn}
        </button>
      </div>
    </div>
  );
}
