import type {
  ConfigStatus,
  DecisionCard,
  DecisionRecord,
  OhlcvBar,
  OutcomeSummary,
  ProviderUsageSummary,
  SettingFieldView,
  WatchlistItem,
  WatchlistRankItem,
} from './types';

export type RunMode = 'local' | 'vps';

interface TauriInternals {
  invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: TauriInternals;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && typeof window.__TAURI_INTERNALS__?.invoke === 'function';
}

export function getInitialRunMode(): RunMode {
  const saved = localStorage.getItem('radar_run_mode');
  if (saved === 'vps') return 'vps';
  if (saved === 'local' && isTauriRuntime()) return 'local';
  return isTauriRuntime() ? 'local' : 'vps';
}

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const inv = window.__TAURI_INTERNALS__?.invoke;
  if (!inv) {
    throw new Error('Local standalone mode requires the native Tauri app (APK / Desktop).');
  }
  return inv<T>(cmd, args);
}

export interface ApiClientConfig {
  mode: RunMode;
  serverUrl: string;
  token: string;
}

export function createRadarClient(cfg: ApiClientConfig) {
  const useLocal = cfg.mode === 'local' && isTauriRuntime();
  const base = cfg.serverUrl.trim().replace(/\/$/, '');

  const headers = (): Record<string, string> => {
    const h: Record<string, string> = { 'Content-Type': 'application/json' };
    if (cfg.token.trim()) h['X-Radar-Token'] = cfg.token.trim();
    return h;
  };

  async function httpJson<T>(path: string, opts?: RequestInit): Promise<T> {
    const res = await fetch(`${base}${path}`, {
      ...opts,
      headers: { ...headers(), ...(opts?.headers as Record<string, string> | undefined) },
    });
    if (!res.ok) throw new Error(`HTTP ${res.status}: ${await res.text()}`);
    return res.json();
  }

  return {
    isLocal: useLocal,

    getStatus(): Promise<ConfigStatus> {
      return useLocal
        ? tauriInvoke<ConfigStatus>('local_config_status')
        : httpJson<ConfigStatus>('/api/config/status');
    },

    getSettings(): Promise<SettingFieldView[]> {
      return useLocal
        ? tauriInvoke<SettingFieldView[]>('local_get_settings')
        : httpJson<SettingFieldView[]>('/api/settings');
    },

    updateSettings(values: Record<string, string>, clear_keys: string[]): Promise<SettingFieldView[]> {
      return useLocal
        ? tauriInvoke<SettingFieldView[]>('local_update_settings', {
            req: { values, clear_keys },
          })
        : httpJson<SettingFieldView[]>('/api/settings', {
            method: 'PUT',
            body: JSON.stringify({ values, clear_keys }),
          });
    },

    getUsage(): Promise<ProviderUsageSummary[]> {
      return useLocal
        ? tauriInvoke<ProviderUsageSummary[]>('local_get_usage')
        : httpJson<ProviderUsageSummary[]>('/api/usage');
    },

    listWatchlist(): Promise<WatchlistItem[]> {
      return useLocal
        ? tauriInvoke<WatchlistItem[]>('local_list_watchlist')
        : httpJson<WatchlistItem[]>('/api/watchlist');
    },

    addWatchlist(symbol: string, note: string, avg_cost: number | null): Promise<WatchlistItem> {
      return useLocal
        ? tauriInvoke<WatchlistItem>('local_add_watchlist', {
            symbol,
            note,
            avgCost: avg_cost,
            shares: null,
          })
        : httpJson<WatchlistItem>('/api/watchlist', {
            method: 'POST',
            body: JSON.stringify({ symbol, note, avg_cost }),
          });
    },

    removeWatchlist(symbol: string): Promise<unknown> {
      return useLocal
        ? tauriInvoke<boolean>('local_remove_watchlist', { symbol })
        : httpJson(`/api/watchlist/${encodeURIComponent(symbol)}`, { method: 'DELETE' });
    },

    listHistory(limit = 30): Promise<DecisionRecord[]> {
      return useLocal
        ? tauriInvoke<DecisionRecord[]>('local_list_history', { limit })
        : httpJson<DecisionRecord[]>(`/api/history?limit=${limit}`);
    },

    analyze(symbol: string): Promise<DecisionCard> {
      return useLocal
        ? tauriInvoke<DecisionCard>('local_analyze_symbol', { symbol })
        : httpJson<DecisionCard>(`/api/analyze/${encodeURIComponent(symbol)}`, { method: 'POST' });
    },

    chartBars(symbol: string, range = '6mo'): Promise<{ bars: OhlcvBar[] }> {
      return useLocal
        ? tauriInvoke<{ bars: OhlcvBar[] }>('local_chart_bars', { symbol, range })
        : httpJson<{ bars: OhlcvBar[] }>(`/api/chart/${encodeURIComponent(symbol)}?range=${range}`);
    },

    evaluateOutcomes(): Promise<OutcomeSummary> {
      return useLocal
        ? tauriInvoke<OutcomeSummary>('local_evaluate_outcomes')
        : httpJson<OutcomeSummary>('/api/outcomes/evaluate', { method: 'POST' });
    },

    rankWatchlist(): Promise<WatchlistRankItem[]> {
      return useLocal
        ? tauriInvoke<WatchlistRankItem[]>('local_rank_watchlist')
        : httpJson<WatchlistRankItem[]>('/api/radar/rank', { method: 'POST' });
    },

    triggerScan(): Promise<{ triggered: boolean }> {
      if (useLocal) {
        return Promise.reject(new Error('Background 24/7 scan & alerts require Remote VPS mode.'));
      }
      return httpJson<{ triggered: boolean }>('/api/scan', { method: 'POST' });
    },

    testNotify(): Promise<{ sent: boolean }> {
      if (useLocal) {
        return Promise.reject(new Error('Push alerts require Remote VPS mode.'));
      }
      return httpJson<{ sent: boolean }>('/api/notify/test', { method: 'POST' });
    },
  };
}
