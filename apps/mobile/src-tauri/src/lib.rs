use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use chrono::Utc;
use chrono_tz::America::New_York;
use radar_core::settings::{
    SettingFieldView, UpdateSettingsRequest, build_effective_settings, is_allowed_key,
    is_secret_key,
};
use radar_core::storage::{
    DecisionRecord, OutcomeSummary, ProviderUsageSummary, RadarStore, WatchlistItem,
};
use radar_core::{DecisionCard, RadarEngine, WatchlistRankItem};
use tauri::{Manager, State};

struct LocalRuntime {
    engine: Arc<RadarEngine>,
    llm_enabled: bool,
    finnhub_enabled: bool,
    fields: Vec<SettingFieldView>,
}

impl LocalRuntime {
    fn from_store(store: &RadarStore) -> Result<Self, String> {
        let db = store.load_all_settings().map_err(|e| e.to_string())?;
        let eff = build_effective_settings(&db);
        let llm_enabled = eff.decision.openai_api_key.is_some();
        let finnhub_enabled = eff.decision.finnhub_api_key.is_some();
        let engine = Arc::new(RadarEngine::new(eff.decision).map_err(|e| e.to_string())?);
        Ok(Self {
            engine,
            llm_enabled,
            finnhub_enabled,
            fields: eff.fields,
        })
    }
}

struct LocalState {
    store: Arc<RadarStore>,
    runtime: Arc<RwLock<LocalRuntime>>,
}

#[tauri::command]
fn local_config_status(state: State<'_, LocalState>) -> Result<serde_json::Value, String> {
    let now_et = Utc::now()
        .with_timezone(&New_York)
        .format("%Y-%m-%d %H:%M:%S %Z")
        .to_string();
    let guard = state.runtime.read().map_err(|e| e.to_string())?;
    Ok(serde_json::json!({
        "market_time_et": now_et,
        "auth_enabled": false,
        "llm_enabled": guard.llm_enabled,
        "finnhub_enabled": guard.finnhub_enabled,
        "telegram_enabled": false,
        "discord_enabled": false,
        "schedule_et_times": [],
        "intraday_poll_minutes": 0,
    }))
}

#[tauri::command]
fn local_get_settings(state: State<'_, LocalState>) -> Result<Vec<SettingFieldView>, String> {
    let guard = state.runtime.read().map_err(|e| e.to_string())?;
    Ok(guard.fields.clone())
}

#[tauri::command]
fn local_update_settings(
    state: State<'_, LocalState>,
    req: UpdateSettingsRequest,
) -> Result<Vec<SettingFieldView>, String> {
    let mut clean_updates = HashMap::new();
    for (k, v) in req.values {
        if !is_allowed_key(&k) {
            return Err(format!("unsupported setting key: {k}"));
        }
        let trimmed = v.trim().to_string();
        if trimmed.is_empty() && is_secret_key(&k) {
            continue;
        }
        if !trimmed.is_empty() {
            clean_updates.insert(k, trimmed);
        }
    }
    let mut clean_clears = Vec::new();
    for k in req.clear_keys {
        if !is_allowed_key(&k) {
            return Err(format!("unsupported clear key: {k}"));
        }
        clean_clears.push(k);
    }

    state
        .store
        .upsert_settings(&clean_updates, &clean_clears)
        .map_err(|e| e.to_string())?;

    let rebuilt = LocalRuntime::from_store(&state.store)?;
    let fields = rebuilt.fields.clone();
    let mut guard = state.runtime.write().map_err(|e| e.to_string())?;
    *guard = rebuilt;
    Ok(fields)
}

#[tauri::command]
fn local_get_usage(state: State<'_, LocalState>) -> Result<Vec<ProviderUsageSummary>, String> {
    state.store.summarize_api_usage().map_err(|e| e.to_string())
}

#[tauri::command]
fn local_list_watchlist(state: State<'_, LocalState>) -> Result<Vec<WatchlistItem>, String> {
    state.store.list_watchlist().map_err(|e| e.to_string())
}

#[tauri::command]
fn local_add_watchlist(
    state: State<'_, LocalState>,
    symbol: String,
    note: String,
    avg_cost: Option<f64>,
    shares: Option<f64>,
) -> Result<WatchlistItem, String> {
    if symbol.trim().is_empty() {
        return Err("symbol is required".to_string());
    }
    state
        .store
        .upsert_watchlist(&symbol, &note, avg_cost, shares)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn local_remove_watchlist(state: State<'_, LocalState>, symbol: String) -> Result<bool, String> {
    state
        .store
        .delete_watchlist(&symbol)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn local_list_history(
    state: State<'_, LocalState>,
    limit: Option<usize>,
) -> Result<Vec<DecisionRecord>, String> {
    state
        .store
        .list_history(limit.unwrap_or(30).clamp(1, 100))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn local_analyze_symbol(
    state: State<'_, LocalState>,
    symbol: String,
) -> Result<DecisionCard, String> {
    let engine = state.runtime.read().map_err(|e| e.to_string())?.engine.clone();
    let (avg_cost, shares) = state
        .store
        .get_watchlist_position(&symbol)
        .unwrap_or((None, None));
    let card = engine
        .analyze_with_position(&symbol, avg_cost, shares)
        .await
        .map_err(|e| format!("analyze failed: {e}"))?;
    let _ = state.store.save_decision(&card);
    let _ = state.store.record_api_calls(&card.api_calls);
    Ok(card)
}

#[tauri::command]
async fn local_chart_bars(
    state: State<'_, LocalState>,
    symbol: String,
    range: Option<String>,
) -> Result<serde_json::Value, String> {
    let engine = state.runtime.read().map_err(|e| e.to_string())?.engine.clone();
    let (quote, bars) = engine
        .fetch_chart_bars(&symbol, range.as_deref().unwrap_or("6mo"))
        .await
        .map_err(|e| format!("chart fetch failed: {e}"))?;
    Ok(serde_json::json!({ "quote": quote, "bars": bars }))
}

#[tauri::command]
async fn local_rank_watchlist(
    state: State<'_, LocalState>,
) -> Result<Vec<WatchlistRankItem>, String> {
    let symbols: Vec<String> = state
        .store
        .list_watchlist()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|w| w.symbol)
        .collect();
    let engine = state.runtime.read().map_err(|e| e.to_string())?.engine.clone();
    Ok(engine.rank_watchlist(&symbols).await)
}

#[tauri::command]
async fn local_evaluate_outcomes(state: State<'_, LocalState>) -> Result<OutcomeSummary, String> {
    let engine = state.runtime.read().map_err(|e| e.to_string())?.engine.clone();
    let pending = state
        .store
        .list_pending_buy_decisions()
        .map_err(|e| e.to_string())?;

    let mut hit_target = 0usize;
    let mut hit_stop = 0usize;
    let mut open_count = 0usize;

    for (id, symbol, entry_price, stop_loss, take_profit) in pending {
        let Ok((quote, _)) = engine.fetch_chart_bars(&symbol, "1mo").await else {
            open_count += 1;
            continue;
        };
        let return_pct = if entry_price > 0.0 {
            ((quote.price - entry_price) / entry_price) * 100.0
        } else {
            0.0
        };
        let status = if quote.price >= take_profit {
            hit_target += 1;
            "HIT_TARGET"
        } else if quote.price <= stop_loss {
            hit_stop += 1;
            "HIT_STOP"
        } else {
            open_count += 1;
            "OPEN"
        };
        let _ = state.store.update_outcome(id, status, return_pct);
    }

    let closed = hit_target + hit_stop;
    let win_rate_pct = if closed > 0 {
        Some(((hit_target as f64 / closed as f64) * 10000.0).round() / 100.0)
    } else {
        None
    };

    Ok(OutcomeSummary {
        evaluated_count: hit_target + hit_stop + open_count,
        hit_target,
        hit_stop,
        open_count,
        win_rate_pct,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("radar.db");
            let store = Arc::new(RadarStore::open(db_path.to_string_lossy().as_ref())?);
            let default_watchlist: Vec<String> = ["NVDA", "AAPL", "MSFT", "TSLA", "META", "QQQ", "SPY"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            let _ = store.seed_watchlist(&default_watchlist);
            let runtime = Arc::new(RwLock::new(
                LocalRuntime::from_store(&store).map_err(std::io::Error::other)?,
            ));
            app.manage(LocalState { store, runtime });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            local_config_status,
            local_get_settings,
            local_update_settings,
            local_get_usage,
            local_list_watchlist,
            local_add_watchlist,
            local_remove_watchlist,
            local_list_history,
            local_analyze_symbol,
            local_chart_bars,
            local_rank_watchlist,
            local_evaluate_outcomes,
        ])
        .run(tauri::generate_context!())
        .expect("error while running US Stock Radar Tauri application");
}
