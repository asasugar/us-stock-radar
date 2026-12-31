import { useEffect, useState } from 'react';
import type { ConfigStatus, SettingFieldView } from '../types';

interface FieldSpec {
  key: string;
  label: string;
  placeholder: string;
  hint?: string;
  docUrl?: string;
  isSecret?: boolean;
}

interface SectionSpec {
  title: string;
  fields: FieldSpec[];
}

const SECTIONS: SectionSpec[] = [
  {
    title: 'AI 大模型终审（OpenAI 兼容）',
    fields: [
      { key: 'OPENAI_API_KEY', label: 'API Key', placeholder: '留空保持原密钥不变', isSecret: true, docUrl: 'https://platform.openai.com/api-keys' },
      { key: 'OPENAI_BASE_URL', label: 'Base URL', placeholder: 'https://api.openai.com/v1' },
      { key: 'OPENAI_MODEL', label: '模型名', placeholder: 'gpt-4o-mini / gpt-6.1-sol / deepseek-chat' },
    ],
  },
  {
    title: '美股行情、新闻与财报数据源',
    fields: [
      { key: 'FINNHUB_API_KEY', label: 'Finnhub API Key', placeholder: '免费：美股财报日历 + 公司新闻', isSecret: true, docUrl: 'https://finnhub.io/register' },
      { key: 'BRAVE_API_KEY', label: 'Brave Search Key（可选）', placeholder: '免费层 2000次/月 英文新闻', isSecret: true, docUrl: 'https://brave.com/search/api/' },
      { key: 'ALPACA_API_KEY', label: 'Alpaca Key（可选）', placeholder: '美股行情接口 Key', isSecret: true, docUrl: 'https://app.alpaca.markets/signup' },
      { key: 'ALPACA_API_SECRET', label: 'Alpaca Secret（可选）', placeholder: '美股行情接口 Secret', isSecret: true },
      { key: 'SEC_USER_AGENT', label: 'SEC EDGAR User-Agent', placeholder: 'us-stock-radar/0.1 (you@email.com)', hint: 'SEC 官方免费接口规范要求带联系邮箱' },
    ],
  },
  {
    title: '交易纪律与硬风控护栏',
    fields: [
      { key: 'RADAR_MAX_BIAS_EMA20_PCT', label: '最大乖离率上限 (%)', placeholder: '6.0', hint: '现价高出 EMA20 超过此比例禁止追高' },
      { key: 'RADAR_MIN_RISK_REWARD', label: '最低盈亏比门槛 (R:R)', placeholder: '2.0', hint: '低于此盈亏比自动降级为等待回踩' },
      { key: 'RADAR_EARNINGS_LOCK_DAYS', label: '财报锁仓天数', placeholder: '3', hint: '距财报 ≤ N 天禁止新开仓' },
      { key: 'RADAR_HIGH_VIX_THRESHOLD', label: '高波动 VIX 阈值', placeholder: '25.0', hint: 'VIX 高于此值自动收紧买入条件' },
    ],
  },
  {
    title: '定时盯盘与推送通道',
    fields: [
      { key: 'RADAR_SCHEDULE_ET_TIMES', label: '美东定时扫描点 (HH:MM)', placeholder: '08:45,16:30', hint: '多个时间用逗号分隔（盘前 08:45 / 盘后 16:30）' },
      { key: 'RADAR_INTRADAY_POLL_MINUTES', label: '盘中到价监控间隔 (分钟)', placeholder: '15', hint: '08:00-17:30 ET 零 Token 核对入场/止损/目标位；0 为关闭' },
      { key: 'RADAR_ALERT_COOLDOWN_MINUTES', label: '同标的推送冷却 (分钟)', placeholder: '180' },
      { key: 'TELEGRAM_BOT_TOKEN', label: 'Telegram Bot Token', placeholder: '通过 @BotFather 申请', isSecret: true, docUrl: 'https://t.me/BotFather' },
      { key: 'TELEGRAM_CHAT_ID', label: 'Telegram Chat ID', placeholder: '通过 @userinfobot 获取', docUrl: 'https://t.me/userinfobot' },
      { key: 'DISCORD_WEBHOOK_URL', label: 'Discord Webhook URL', placeholder: 'https://discord.com/api/webhooks/...', isSecret: true },
    ],
  },
  {
    title: '公网安全口令',
    fields: [
      { key: 'RADAR_ACCESS_TOKEN', label: '服务端访问口令', placeholder: '设置后手机端会自动同步口令', isSecret: true, hint: 'VPS 暴露公网时强烈建议设置，防盗刷 Key' },
    ],
  },
];

interface Props {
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
      if (!res.ok) throw new Error(`读取设置失败 HTTP ${res.status}`);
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
      if (!res.ok) throw new Error(`保存失败 HTTP ${res.status}: ${await res.text()}`);
      const updated: SettingFieldView[] = await res.json();
      const map: Record<string, SettingFieldView> = {};
      const nextDraft: Record<string, string> = {};
      for (const f of updated) {
        map[f.key] = f;
        nextDraft[f.key] = f.is_secret ? '' : (f.value ?? '');
      }
      setFields(map);
      setDraft(nextDraft);

      // If user just updated RADAR_ACCESS_TOKEN on server, sync client token immediately
      if (values.RADAR_ACCESS_TOKEN) {
        setLocalToken(values.RADAR_ACCESS_TOKEN);
        onSaveConnection(localUrl, values.RADAR_ACCESS_TOKEN);
      }
      onRefresh();
      onToast('配置已保存到持久化库并立即热生效 ✅');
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
      if (!res.ok) throw new Error(`清除失败 HTTP ${res.status}`);
      await loadServerSettings();
      onRefresh();
      onToast(`已清除 ${key} 的自定义覆盖值`);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    }
  }

  const sourceLabel = (src?: string) => {
    if (src === 'db') return '已在线保存';
    if (src === 'env') return '来自 .env';
    return '默认';
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      {/* Client-side connection box (stored in localStorage for APK / multi-device) */}
      <div style={{ background: '#111827', border: '1px solid #1f2937', borderRadius: 14, padding: 14 }}>
        <div style={{ fontSize: 14, fontWeight: 700, marginBottom: 8 }}>本机连接设置（APK / 跨端用）</div>
        <div style={{ fontSize: 12, color: '#9ca3af', marginBottom: 6 }}>
          同域 PWA 或本地 `make dev` 留空；独立手机 App 填你的 VPS 域名（如 `https://stock.yourdomain.com`）
        </div>
        <input
          value={localUrl}
          onChange={(e) => setLocalUrl(e.target.value)}
          placeholder="https://stock.yourdomain.com（同域访问留空）"
          style={{ width: '100%', padding: 10, borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', marginBottom: 8, boxSizing: 'border-box', fontSize: 14 }}
        />
        <input
          type="password"
          value={localToken}
          onChange={(e) => setLocalToken(e.target.value)}
          placeholder="请求口令 X-Radar-Token（若服务端启用了口令）"
          style={{ width: '100%', padding: 10, borderRadius: 8, background: '#1f2937', border: '1px solid #374151', color: '#fff', marginBottom: 10, boxSizing: 'border-box', fontSize: 14 }}
        />
        <button
          onClick={() => onSaveConnection(localUrl, localToken)}
          style={{ background: '#1f2937', color: '#e5e7eb', border: '1px solid #374151', borderRadius: 8, padding: '8px 14px', fontSize: 13, fontWeight: 600 }}
        >
          应用本机连接
        </button>
        {status && (
          <div style={{ fontSize: 12, color: '#9ca3af', marginTop: 10, lineHeight: 1.6 }}>
            实时状态：LLM {status.llm_enabled ? '✅' : '❌'} · Finnhub {status.finnhub_enabled ? '✅' : '❌'} ·
            Telegram {status.telegram_enabled ? '✅' : '❌'} · Discord {status.discord_enabled ? '✅' : '❌'}
          </div>
        )}
      </div>

      {/* Server-side hot-reloaded .env settings */}
      {loading && Object.keys(fields).length === 0 ? (
        <div style={{ color: '#9ca3af', fontSize: 13, textAlign: 'center', padding: 16 }}>正在加载服务端配置...</div>
      ) : (
        SECTIONS.map((section) => (
          <div key={section.title} style={{ background: '#111827', border: '1px solid #1f2937', borderRadius: 14, padding: 14 }}>
            <div style={{ fontSize: 14, fontWeight: 700, marginBottom: 10 }}>{section.title}</div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              {section.fields.map((spec) => {
                const view = fields[spec.key];
                return (
                  <div key={spec.key}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 4 }}>
                      <label style={{ fontSize: 12, color: '#e5e7eb', fontWeight: 600 }}>
                        {spec.label}
                        {spec.docUrl && (
                          <a
                            href={spec.docUrl}
                            target="_blank"
                            rel="noreferrer"
                            style={{ marginLeft: 6, color: '#60a5fa', fontWeight: 400, textDecoration: 'none' }}
                          >
                            申请 ↗
                          </a>
                        )}
                      </label>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                        {view && (
                          <span style={{ fontSize: 11, color: view.is_set ? '#10b981' : '#9ca3af' }}>
                            {view.is_secret
                              ? view.is_set
                                ? `已配置 ${view.masked ?? ''} (${sourceLabel(view.source)})`
                                : '未配置'
                              : sourceLabel(view.source)}
                          </span>
                        )}
                        {spec.isSecret && view?.source === 'db' && (
                          <button
                            onClick={() => clearSecret(spec.key)}
                            style={{ background: 'transparent', color: '#f87171', border: 'none', fontSize: 11, cursor: 'pointer', padding: 0 }}
                          >
                            清除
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
                          ? `已配置（${view.masked}），输入新值可覆盖，留空保持不变`
                          : spec.placeholder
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
                    {spec.hint && <div style={{ fontSize: 11, color: '#9ca3af', marginTop: 3 }}>{spec.hint}</div>}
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
          {saving ? '保存并热重载中...' : '保存配置并立即生效'}
        </button>
        <button
          onClick={onTestNotify}
          style={{ background: '#059669', color: '#fff', border: 'none', borderRadius: 10, padding: '12px 14px', fontSize: 13, fontWeight: 600 }}
        >
          测试推送
        </button>
      </div>
    </div>
  );
}
