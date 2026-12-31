use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Datelike, Timelike, Utc, Weekday};
use chrono_tz::America::New_York;
use radar_core::{DecisionAction, RadarEngine};
use tracing::{info, warn};

use crate::notify::Notifier;
use crate::storage::RadarStore;

pub fn spawn_us_scheduler(
    engine: Arc<RadarEngine>,
    store: Arc<RadarStore>,
    notifier: Arc<Notifier>,
    et_times: Vec<String>,
    cooldown_minutes: i64,
) {
    if et_times.is_empty() {
        return;
    }

    tokio::spawn(async move {
        let mut triggered_slots: HashSet<String> = HashSet::new();
        info!(
            "US Eastern scheduler active for slots: {}",
            et_times.join(", ")
        );

        loop {
            let now_et = Utc::now().with_timezone(&New_York);
            let is_weekday = !matches!(now_et.weekday(), Weekday::Sat | Weekday::Sun);

            if is_weekday {
                let hhmm = now_et.format("%H:%M").to_string();
                let date_slot = format!("{} {}", now_et.format("%Y-%m-%d"), hhmm);

                if et_times.contains(&hhmm) && !triggered_slots.contains(&date_slot) {
                    triggered_slots.insert(date_slot.clone());
                    if triggered_slots.len() > 64 {
                        triggered_slots.clear();
                        triggered_slots.insert(date_slot.clone());
                    }

                    info!("Running scheduled US watchlist scan at {date_slot} ET");
                    run_watchlist_scan(&engine, &store, &notifier, cooldown_minutes).await;
                }
            }

            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
}

/// Zero-token intraday price-level watchdog during US regular + extended hours (08:00 - 17:30 ET).
/// Checks whether spot price enters the latest entry zone, hits stop-loss, or reaches take-profit.
pub fn spawn_intraday_price_watcher(
    engine: Arc<RadarEngine>,
    store: Arc<RadarStore>,
    notifier: Arc<Notifier>,
    poll_minutes: u64,
    cooldown_minutes: i64,
) {
    if poll_minutes == 0 {
        info!("Intraday price watcher disabled (RADAR_INTRADAY_POLL_MINUTES=0)");
        return;
    }

    tokio::spawn(async move {
        info!(
            "Intraday zero-token price watcher active every {}m (08:00-17:30 ET weekdays)",
            poll_minutes
        );
        let interval = Duration::from_secs(poll_minutes * 60);

        loop {
            tokio::time::sleep(interval).await;

            let now_et = Utc::now().with_timezone(&New_York);
            if matches!(now_et.weekday(), Weekday::Sat | Weekday::Sun) {
                continue;
            }
            let mins = now_et.hour() * 60 + now_et.minute();
            // 08:00 ET (480) to 17:30 ET (1050)
            if !(480..=1050).contains(&mins) {
                continue;
            }

            let items = match store.list_watchlist() {
                Ok(list) => list,
                Err(_) => continue,
            };

            for item in items {
                let Ok(Some((last_action, entry_low, entry_high, stop_loss, take_profit))) =
                    store.latest_decision_levels(&item.symbol)
                else {
                    continue;
                };

                let Ok((quote, _)) = engine.fetch_chart_bars(&item.symbol, "5d").await else {
                    continue;
                };

                let price = quote.price;
                let trigger = if price <= stop_loss {
                    Some((
                        "PRICE_STOP",
                        format!(
                            "🚨 [止损触发] {} 现价 ${:.2} ({:+.2}%) 已跌破预设止损位 ${:.2}\n请立即核查仓位风控（上次结论: {}）",
                            item.symbol, price, quote.change_pct, stop_loss, last_action
                        ),
                    ))
                } else if price >= take_profit {
                    Some((
                        "PRICE_TARGET",
                        format!(
                            "🎯 [目标达成] {} 现价 ${:.2} ({:+.2}%) 已突破目标位 ${:.2}\n可考虑分批止盈或上移保护止损",
                            item.symbol, price, quote.change_pct, take_profit
                        ),
                    ))
                } else if price >= entry_low
                    && price <= entry_high
                    && matches!(last_action.as_str(), "BUY" | "WAIT_PULLBACK")
                {
                    Some((
                        "PRICE_ENTRY",
                        format!(
                            "🟢 [进入入场带] {} 现价 ${:.2} ({:+.2}%) 已回踩至计划入场带 ${:.2}~${:.2}\n止损位 ${:.2} | 目标位 ${:.2}（建议打开 Radar 复核最新卡片）",
                            item.symbol,
                            price,
                            quote.change_pct,
                            entry_low,
                            entry_high,
                            stop_loss,
                            take_profit
                        ),
                    ))
                } else {
                    None
                };

                if let Some((tag, msg)) = trigger
                    && store
                        .should_send_alert(&item.symbol, tag, cooldown_minutes)
                        .unwrap_or(false)
                {
                    match notifier.send_text(&msg).await {
                        Ok(true) => {
                            let _ = store.mark_alert_sent(&item.symbol, tag);
                        }
                        Ok(false) => {}
                        Err(e) => warn!("Intraday alert push failed for {}: {e}", item.symbol),
                    }
                }
            }
        }
    });
}

pub async fn run_watchlist_scan(
    engine: &RadarEngine,
    store: &RadarStore,
    notifier: &Notifier,
    cooldown_minutes: i64,
) {
    let items = match store.list_watchlist() {
        Ok(list) => list,
        Err(e) => {
            warn!("Failed to read watchlist for scheduled scan: {e}");
            return;
        }
    };

    for item in items {
        match engine.analyze(&item.symbol).await {
            Ok(card) => {
                if let Err(e) = store.save_decision(&card) {
                    warn!(
                        "Failed to persist scheduled decision for {}: {e}",
                        item.symbol
                    );
                }
                let action_str = format!("{:?}", card.action);
                let actionable = matches!(
                    card.action,
                    DecisionAction::Buy | DecisionAction::SellReduce
                ) || card.events.earnings_lock
                    || card.events.filing_alert;

                if actionable
                    && store
                        .should_send_alert(&item.symbol, &action_str, cooldown_minutes)
                        .unwrap_or(false)
                {
                    match notifier.send_card(&card).await {
                        Ok(true) => {
                            let _ = store.mark_alert_sent(&item.symbol, &action_str);
                        }
                        Ok(false) => {}
                        Err(e) => warn!("Alert push failed for {}: {e}", item.symbol),
                    }
                }
            }
            Err(e) => warn!("Scheduled analysis failed for {}: {e}", item.symbol),
        }
    }
}
