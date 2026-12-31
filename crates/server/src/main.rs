mod notify;
mod pwa;
mod scheduler;

use std::collections::HashMap;
use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use anyhow::Result;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::Utc;
use chrono_tz::America::New_York;
use radar_core::RadarEngine;
use serde::{Deserialize, Serialize};
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tracing::info;

use crate::notify::Notifier;
use crate::scheduler::{spawn_intraday_price_watcher, spawn_us_scheduler};
use radar_core::settings::{
    SettingFieldView, UpdateSettingsRequest, build_effective_settings, is_allowed_key,
    is_secret_key,
};
use radar_core::storage::{
    self, OutcomeSummary, ProviderUsageSummary, RadarStore,
};

pub struct RuntimeBundle {
    pub engine: Arc<RadarEngine>,
    pub notifier: Arc<Notifier>,
    pub access_token: Option<String>,
    pub llm_enabled: bool,
    pub finnhub_enabled: bool,
    pub schedule_et_times: Vec<String>,
    pub intraday_poll_minutes: u64,
    pub alert_cooldown_minutes: i64,
    pub fields: Vec<SettingFieldView>,
}

impl RuntimeBundle {
    fn from_store(store: &RadarStore) -> Result<Self> {
        let db = store.load_all_settings()?;
        let eff = build_effective_settings(&db);
        let llm_enabled = eff.decision.openai_api_key.is_some();
        let finnhub_enabled = eff.decision.finnhub_api_key.is_some();
        let engine = Arc::new(RadarEngine::new(eff.decision)?);
        let notifier = Arc::new(Notifier::new(eff.notifier));
        Ok(Self {
            engine,
            notifier,
            access_token: eff.access_token,
            llm_enabled,
            finnhub_enabled,
            schedule_et_times: eff.schedule_et_times,
            intraday_poll_minutes: eff.intraday_poll_minutes,
            alert_cooldown_minutes: eff.alert_cooldown_minutes,
            fields: eff.fields,
        })
    }
}

#[derive(Clone)]
struct AppState {
    runtime: Arc<RwLock<RuntimeBundle>>,
    store: Arc<RadarStore>,
}

fn non_empty_env(k: &str) -> Option<String> {
    env::var(k)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn check_auth(state: &AppState, headers: &HeaderMap) -> Result<(), (StatusCode, String)> {
    let expected = state.runtime.read().unwrap().access_token.clone();
    let Some(expected) = expected.as_deref() else {
        return Ok(());
    };
    let provided = headers
        .get("x-radar-token")
        .and_then(|v| v.to_str().ok())
        .or_else(|| {
            headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
        });
    if provided == Some(expected) {
        Ok(())
    } else {
        Err((
            StatusCode::UNAUTHORIZED,
            "invalid or missing X-Radar-Token".to_string(),
        ))
    }
}

async fn fallback_index_page() -> Html<&'static str> {
    Html(pwa::INDEX_HTML)
}

async fn manifest_json() -> impl IntoResponse {
    (
        [(axum::http::header::CONTENT_TYPE, "application/manifest+json")],
        pwa::MANIFEST_JSON,
    )
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok", "service": "us-stock-radar" }))
}

async fn config_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let now_et = Utc::now()
        .with_timezone(&New_York)
        .format("%Y-%m-%d %H:%M:%S %Z")
        .to_string();
    let guard = state.runtime.read().unwrap();
    Ok(Json(serde_json::json!({
        "market_time_et": now_et,
        "auth_enabled": guard.access_token.is_some(),
        "llm_enabled": guard.llm_enabled,
        "finnhub_enabled": guard.finnhub_enabled,
        "telegram_enabled": guard.notifier.has_telegram(),
        "discord_enabled": guard.notifier.has_discord(),
        "schedule_et_times": guard.schedule_et_times,
        "intraday_poll_minutes": guard.intraday_poll_minutes,
    })))
}

async fn get_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<SettingFieldView>>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let fields = state.runtime.read().unwrap().fields.clone();
    Ok(Json(fields))
}

async fn update_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<UpdateSettingsRequest>,
) -> Result<Json<Vec<SettingFieldView>>, (StatusCode, String)> {
    check_auth(&state, &headers)?;

    let mut clean_updates = HashMap::new();
    for (k, v) in req.values {
        if !is_allowed_key(&k) {
            return Err((StatusCode::BAD_REQUEST, format!("unsupported setting key: {k}")));
        }
        let trimmed = v.trim().to_string();
        // Empty input for secret keys keeps existing secret untouched unless explicitly in clear_keys.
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
            return Err((StatusCode::BAD_REQUEST, format!("unsupported clear key: {k}")));
        }
        clean_clears.push(k);
    }

    state
        .store
        .upsert_settings(&clean_updates, &clean_clears)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let rebuilt = RuntimeBundle::from_store(&state.store)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("hot reload failed: {e}")))?;
    let fields = rebuilt.fields.clone();
    {
        let mut guard = state.runtime.write().unwrap();
        *guard = rebuilt;
    }
    info!(
        "Settings updated and hot-reloaded ({} updated, {} cleared)",
        clean_updates.len(),
        clean_clears.len()
    );

    Ok(Json(fields))
}

async fn test_notify(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let notifier = state.runtime.read().unwrap().notifier.clone();
    if !notifier.is_configured() {
        return Err((
            StatusCode::BAD_REQUEST,
            "No notification channel configured (set TELEGRAM_BOT_TOKEN+TELEGRAM_CHAT_ID or DISCORD_WEBHOOK_URL)"
                .to_string(),
        ));
    }
    let sent = notifier
        .send_test()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(serde_json::json!({ "sent": sent })))
}

async fn get_usage(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<ProviderUsageSummary>>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let usage = state
        .store
        .summarize_api_usage()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(usage))
}

async fn analyze_symbol(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(symbol): Path<String>,
) -> Result<Json<radar_core::DecisionCard>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let engine = state.runtime.read().unwrap().engine.clone();
    let (avg_cost, shares) = state
        .store
        .get_watchlist_position(&symbol)
        .unwrap_or((None, None));
    let card = engine
        .analyze_with_position(&symbol, avg_cost, shares)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("analyze failed: {e}")))?;
    let _ = state.store.save_decision(&card);
    let _ = state.store.record_api_calls(&card.api_calls);
    Ok(Json(card))
}

#[derive(Deserialize)]
struct ChartQuery {
    range: Option<String>,
}

async fn chart_bars(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(symbol): Path<String>,
    Query(q): Query<ChartQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let engine = state.runtime.read().unwrap().engine.clone();
    let range = q.range.as_deref().unwrap_or("6mo");
    let (quote, bars) = engine
        .fetch_chart_bars(&symbol, range)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("chart fetch failed: {e}")))?;
    Ok(Json(serde_json::json!({ "quote": quote, "bars": bars })))
}

async fn list_watchlist(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<storage::WatchlistItem>>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let items = state
        .store
        .list_watchlist()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(items))
}

#[derive(Deserialize)]
struct WatchlistReq {
    symbol: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    avg_cost: Option<f64>,
    #[serde(default)]
    shares: Option<f64>,
}

async fn add_watchlist(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<WatchlistReq>,
) -> Result<Json<storage::WatchlistItem>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    if body.symbol.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "symbol is required".to_string()));
    }
    let item = state
        .store
        .upsert_watchlist(&body.symbol, &body.note, body.avg_cost, body.shares)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(item))
}

async fn remove_watchlist(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(symbol): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let deleted = state
        .store
        .delete_watchlist(&symbol)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(serde_json::json!({ "deleted": deleted })))
}

#[derive(Deserialize)]
struct HistoryQuery {
    limit: Option<usize>,
}

async fn list_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HistoryQuery>,
) -> Result<Json<Vec<storage::DecisionRecord>>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    let rows = state
        .store
        .list_history(limit)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(rows))
}

/// Evaluate historical BUY signals against current market prices (outcome tracking).
async fn evaluate_outcomes(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<OutcomeSummary>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let engine = state.runtime.read().unwrap().engine.clone();
    let pending = state
        .store
        .list_pending_buy_decisions()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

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

    Ok(Json(OutcomeSummary {
        evaluated_count: hit_target + hit_stop + open_count,
        hit_target,
        hit_stop,
        open_count,
        win_rate_pct,
    }))
}

async fn rank_watchlist(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<radar_core::WatchlistRankItem>>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let symbols: Vec<String> = state
        .store
        .list_watchlist()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .into_iter()
        .map(|w| w.symbol)
        .collect();
    let engine = state.runtime.read().unwrap().engine.clone();
    let ranked = engine.rank_watchlist(&symbols).await;
    Ok(Json(ranked))
}

#[derive(Serialize)]
struct ScanResp {
    triggered: bool,
}

async fn trigger_scan(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ScanResp>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let (engine, notifier, cooldown) = {
        let guard = state.runtime.read().unwrap();
        (
            guard.engine.clone(),
            guard.notifier.clone(),
            guard.alert_cooldown_minutes,
        )
    };
    let store = state.store.clone();
    tokio::spawn(async move {
        scheduler::run_watchlist_scan(&engine, &store, &notifier, cooldown).await;
    });
    Ok(Json(ScanResp { triggered: true }))
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let host = non_empty_env("RADAR_SERVER_HOST").unwrap_or_else(|| "0.0.0.0".to_string());
    let port: u16 = non_empty_env("RADAR_SERVER_PORT")
        .and_then(|v| v.parse().ok())
        .unwrap_or(8080);
    let db_path = non_empty_env("RADAR_DB_PATH").unwrap_or_else(|| "./data/radar.db".to_string());

    let store = Arc::new(RadarStore::open(&db_path)?);
    let seed_symbols: Vec<String> = non_empty_env("RADAR_WATCHLIST")
        .unwrap_or_else(|| "NVDA,AAPL,MSFT,TSLA,META,QQQ,SPY".to_string())
        .split(',')
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    store.seed_watchlist(&seed_symbols)?;

    let runtime = Arc::new(RwLock::new(RuntimeBundle::from_store(&store)?));

    spawn_us_scheduler(runtime.clone(), store.clone());
    spawn_intraday_price_watcher(runtime.clone(), store.clone());

    let state = AppState { runtime, store };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let api_router = Router::new()
        .route("/manifest.webmanifest", get(manifest_json))
        .route("/api/health", get(health))
        .route("/api/config/status", get(config_status))
        .route("/api/settings", get(get_settings).put(update_settings))
        .route("/api/usage", get(get_usage))
        .route("/api/notify/test", post(test_notify))
        .route("/api/analyze/{symbol}", post(analyze_symbol))
        .route("/api/chart/{symbol}", get(chart_bars))
        .route("/api/watchlist", get(list_watchlist).post(add_watchlist))
        .route("/api/watchlist/{symbol}", delete(remove_watchlist))
        .route("/api/history", get(list_history))
        .route("/api/outcomes/evaluate", post(evaluate_outcomes))
        .route("/api/radar/rank", post(rank_watchlist))
        .route("/api/scan", post(trigger_scan))
        .with_state(state);

    let web_dist_dir = PathBuf::from(
        non_empty_env("RADAR_WEB_DIST_DIR").unwrap_or_else(|| "./apps/mobile/dist".to_string()),
    );
    let dist_index = web_dist_dir.join("index.html");

    let app = if dist_index.is_file() {
        info!(
            "Serving full React + TradingView K-line PWA from {}",
            web_dist_dir.display()
        );
        let serve = ServeDir::new(&web_dist_dir).not_found_service(ServeFile::new(dist_index));
        api_router.fallback_service(serve).layer(cors)
    } else {
        info!("Static web dist not found; serving embedded lightweight mobile PWA");
        api_router.route("/", get(fallback_index_page)).layer(cors)
    };

    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    info!("us-stock-radar server listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
