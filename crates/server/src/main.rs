mod notify;
mod pwa;
mod scheduler;
mod storage;

use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::Utc;
use chrono_tz::America::New_York;
use radar_core::{DecisionConfig, RadarEngine};
use serde::{Deserialize, Serialize};
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tracing::info;

use crate::notify::{Notifier, NotifierConfig};
use crate::scheduler::{spawn_intraday_price_watcher, spawn_us_scheduler};
use crate::storage::{OutcomeSummary, RadarStore};

#[derive(Clone)]
struct AppState {
    engine: Arc<RadarEngine>,
    store: Arc<RadarStore>,
    notifier: Arc<Notifier>,
    access_token: Option<String>,
    llm_enabled: bool,
    finnhub_enabled: bool,
    schedule_slots: Vec<String>,
    intraday_poll_minutes: u64,
}

fn non_empty_env(k: &str) -> Option<String> {
    env::var(k)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn check_auth(state: &AppState, headers: &HeaderMap) -> Result<(), (StatusCode, String)> {
    let Some(expected) = state.access_token.as_deref() else {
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
    Ok(Json(serde_json::json!({
        "market_time_et": now_et,
        "auth_enabled": state.access_token.is_some(),
        "llm_enabled": state.llm_enabled,
        "finnhub_enabled": state.finnhub_enabled,
        "telegram_enabled": state.notifier.has_telegram(),
        "discord_enabled": state.notifier.has_discord(),
        "schedule_et_times": state.schedule_slots,
        "intraday_poll_minutes": state.intraday_poll_minutes,
    })))
}

async fn test_notify(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    if !state.notifier.is_configured() {
        return Err((
            StatusCode::BAD_REQUEST,
            "No notification channel configured (set TELEGRAM_BOT_TOKEN+TELEGRAM_CHAT_ID or DISCORD_WEBHOOK_URL)"
                .to_string(),
        ));
    }
    let sent = state
        .notifier
        .send_test()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(serde_json::json!({ "sent": sent })))
}

async fn analyze_symbol(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(symbol): Path<String>,
) -> Result<Json<radar_core::DecisionCard>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let card = state
        .engine
        .analyze(&symbol)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("analyze failed: {e}")))?;
    let _ = state.store.save_decision(&card);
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
    let range = q.range.as_deref().unwrap_or("6mo");
    let (quote, bars) = state
        .engine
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
        .upsert_watchlist(&body.symbol, &body.note)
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
    let pending = state
        .store
        .list_pending_buy_decisions()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let mut hit_target = 0usize;
    let mut hit_stop = 0usize;
    let mut open_count = 0usize;

    for (id, symbol, entry_price, stop_loss, take_profit) in pending {
        let Ok((quote, _)) = state.engine.fetch_chart_bars(&symbol, "1mo").await else {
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

#[derive(Serialize)]
struct ScanResp {
    triggered: bool,
}

async fn trigger_scan(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ScanResp>, (StatusCode, String)> {
    check_auth(&state, &headers)?;
    let engine = state.engine.clone();
    let store = state.store.clone();
    let notifier = state.notifier.clone();
    let cooldown = non_empty_env("RADAR_ALERT_COOLDOWN_MINUTES")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(180);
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
    let access_token = non_empty_env("RADAR_ACCESS_TOKEN");
    let cooldown_minutes: i64 = non_empty_env("RADAR_ALERT_COOLDOWN_MINUTES")
        .and_then(|v| v.parse().ok())
        .unwrap_or(180);
    let intraday_poll_minutes: u64 = non_empty_env("RADAR_INTRADAY_POLL_MINUTES")
        .and_then(|v| v.parse().ok())
        .unwrap_or(15);

    let decision_cfg = DecisionConfig::from_env();
    let llm_enabled = decision_cfg.openai_api_key.is_some();
    let finnhub_enabled = decision_cfg.finnhub_api_key.is_some();

    let engine = Arc::new(RadarEngine::new(decision_cfg)?);
    let store = Arc::new(RadarStore::open(&db_path)?);

    let seed_symbols: Vec<String> = non_empty_env("RADAR_WATCHLIST")
        .unwrap_or_else(|| "NVDA,AAPL,MSFT,TSLA,META,QQQ,SPY".to_string())
        .split(',')
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    store.seed_watchlist(&seed_symbols)?;

    let notifier = Arc::new(Notifier::new(NotifierConfig {
        telegram_bot_token: non_empty_env("TELEGRAM_BOT_TOKEN"),
        telegram_chat_id: non_empty_env("TELEGRAM_CHAT_ID"),
        discord_webhook_url: non_empty_env("DISCORD_WEBHOOK_URL"),
    }));

    let schedule_slots: Vec<String> = non_empty_env("RADAR_SCHEDULE_ET_TIMES")
        .unwrap_or_else(|| "08:45,16:30".to_string())
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    spawn_us_scheduler(
        engine.clone(),
        store.clone(),
        notifier.clone(),
        schedule_slots.clone(),
        cooldown_minutes,
    );
    spawn_intraday_price_watcher(
        engine.clone(),
        store.clone(),
        notifier.clone(),
        intraday_poll_minutes,
        cooldown_minutes,
    );

    let state = AppState {
        engine,
        store,
        notifier,
        access_token,
        llm_enabled,
        finnhub_enabled,
        schedule_slots,
        intraday_poll_minutes,
    };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let api_router = Router::new()
        .route("/manifest.webmanifest", get(manifest_json))
        .route("/api/health", get(health))
        .route("/api/config/status", get(config_status))
        .route("/api/notify/test", post(test_notify))
        .route("/api/analyze/{symbol}", post(analyze_symbol))
        .route("/api/chart/{symbol}", get(chart_bars))
        .route("/api/watchlist", get(list_watchlist).post(add_watchlist))
        .route("/api/watchlist/{symbol}", delete(remove_watchlist))
        .route("/api/history", get(list_history))
        .route("/api/outcomes/evaluate", post(evaluate_outcomes))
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
