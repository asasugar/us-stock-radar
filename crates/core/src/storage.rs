use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use crate::models::{DecisionCard, ProviderCallMetric};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderUsageSummary {
    pub provider: String,
    pub today_calls: i64,
    pub month_calls: i64,
    pub today_errors: i64,
    pub today_rate_limited: i64,
    pub rl_limit: Option<i64>,
    pub rl_remaining: Option<i64>,
    pub rl_reset_epoch: Option<i64>,
    pub today_tokens: i64,
    pub month_tokens: i64,
    pub last_called_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchlistItem {
    pub symbol: String,
    pub note: String,
    pub avg_cost: Option<f64>,
    pub shares: Option<f64>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionRecord {
    pub id: i64,
    pub symbol: String,
    pub action: String,
    pub confidence: u8,
    pub spot_price: f64,
    pub entry_low: f64,
    pub entry_high: f64,
    pub stop_loss: f64,
    pub take_profit: f64,
    pub risk_reward: f64,
    pub one_liner: String,
    pub run_digest: String,
    pub created_at: String,
    pub outcome_status: Option<String>,
    pub outcome_return_pct: Option<f64>,
    pub card: DecisionCard,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutcomeSummary {
    pub evaluated_count: usize,
    pub hit_target: usize,
    pub hit_stop: usize,
    pub open_count: usize,
    pub win_rate_pct: Option<f64>,
}

pub struct RadarStore {
    conn: Mutex<Connection>,
}

impl RadarStore {
    pub fn open(db_path: &str) -> Result<Self> {
        if let Some(parent) = Path::new(db_path).parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create DB directory {}", parent.display()))?;
        }
        let conn = Connection::open(db_path)
            .with_context(|| format!("failed to open SQLite DB at {db_path}"))?;
        let store = Self {
            conn: Mutex::new(conn),
        };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS watchlist (
                symbol TEXT PRIMARY KEY,
                note TEXT NOT NULL DEFAULT '',
                avg_cost REAL,
                shares REAL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS decisions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                symbol TEXT NOT NULL,
                action TEXT NOT NULL,
                confidence INTEGER NOT NULL,
                spot_price REAL NOT NULL,
                entry_low REAL NOT NULL,
                entry_high REAL NOT NULL,
                stop_loss REAL NOT NULL,
                take_profit REAL NOT NULL,
                risk_reward REAL NOT NULL,
                one_liner TEXT NOT NULL,
                run_digest TEXT NOT NULL,
                card_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                outcome_status TEXT,
                outcome_return_pct REAL,
                outcome_checked_at TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_decisions_symbol_created
                ON decisions(symbol, created_at DESC);

            CREATE TABLE IF NOT EXISTS alert_cooldown (
                symbol TEXT PRIMARY KEY,
                last_action TEXT NOT NULL,
                last_sent_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS api_usage_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                provider TEXT NOT NULL,
                day_utc TEXT NOT NULL,
                month_utc TEXT NOT NULL,
                ok INTEGER NOT NULL,
                rate_limited INTEGER NOT NULL,
                rl_limit INTEGER,
                rl_remaining INTEGER,
                rl_reset_epoch INTEGER,
                prompt_tokens INTEGER NOT NULL DEFAULT 0,
                completion_tokens INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_api_usage_provider_month
                ON api_usage_events(provider, month_utc);
            ",
        )?;
        // Idempotent migration for existing databases
        let _ = conn.execute("ALTER TABLE watchlist ADD COLUMN avg_cost REAL", []);
        let _ = conn.execute("ALTER TABLE watchlist ADD COLUMN shares REAL", []);
        Ok(())
    }

    pub fn load_all_settings(&self) -> Result<std::collections::HashMap<String, String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT key, value FROM app_settings")?;
        let mut map = std::collections::HashMap::new();
        let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        for r in rows {
            let (k, v) = r?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn upsert_settings(
        &self,
        updates: &std::collections::HashMap<String, String>,
        clear_keys: &[String],
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        for key in clear_keys {
            conn.execute("DELETE FROM app_settings WHERE key = ?1", params![key])?;
        }
        for (k, v) in updates {
            conn.execute(
                "INSERT INTO app_settings (key, value, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![k, v, now],
            )?;
        }
        Ok(())
    }

    pub fn record_api_calls(&self, calls: &[ProviderCallMetric]) -> Result<()> {
        if calls.is_empty() {
            return Ok(());
        }
        let now = Utc::now();
        let day_utc = now.format("%Y-%m-%d").to_string();
        let month_utc = now.format("%Y-%m").to_string();
        let now_str = now.to_rfc3339();
        let conn = self.conn.lock().unwrap();
        for c in calls {
            conn.execute(
                "INSERT INTO api_usage_events (
                    provider, day_utc, month_utc, ok, rate_limited,
                    rl_limit, rl_remaining, rl_reset_epoch,
                    prompt_tokens, completion_tokens, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    c.provider,
                    day_utc,
                    month_utc,
                    if c.ok { 1 } else { 0 },
                    if c.rate_limited { 1 } else { 0 },
                    c.rl_limit,
                    c.rl_remaining,
                    c.rl_reset_epoch,
                    c.prompt_tokens.unwrap_or(0),
                    c.completion_tokens.unwrap_or(0),
                    now_str,
                ],
            )?;
        }
        Ok(())
    }

    pub fn summarize_api_usage(&self) -> Result<Vec<ProviderUsageSummary>> {
        let now = Utc::now();
        let day_utc = now.format("%Y-%m-%d").to_string();
        let month_utc = now.format("%Y-%m").to_string();
        let conn = self.conn.lock().unwrap();

        let providers = ["llm", "finnhub", "sec_edgar", "yahoo_finance"];
        let mut out = Vec::with_capacity(providers.len());

        for provider in providers {
            let (today_calls, today_errors, today_rate_limited, today_tokens): (i64, i64, i64, i64) = conn
                .query_row(
                    "SELECT COUNT(*),
                            COALESCE(SUM(CASE WHEN ok = 0 THEN 1 ELSE 0 END), 0),
                            COALESCE(SUM(rate_limited), 0),
                            COALESCE(SUM(prompt_tokens + completion_tokens), 0)
                     FROM api_usage_events
                     WHERE provider = ?1 AND day_utc = ?2",
                    params![provider, day_utc],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?;

            let (month_calls, month_tokens): (i64, i64) = conn.query_row(
                "SELECT COUNT(*), COALESCE(SUM(prompt_tokens + completion_tokens), 0)
                 FROM api_usage_events
                 WHERE provider = ?1 AND month_utc = ?2",
                params![provider, month_utc],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;

            let latest: Option<(Option<i64>, Option<i64>, Option<i64>, String)> = conn
                .query_row(
                    "SELECT rl_limit, rl_remaining, rl_reset_epoch, created_at
                     FROM api_usage_events
                     WHERE provider = ?1
                     ORDER BY id DESC LIMIT 1",
                    params![provider],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;

            let (rl_limit, rl_remaining, rl_reset_epoch, last_called_at) = match latest {
                Some((l, rem, rst, ts)) => (l, rem, rst, Some(ts)),
                None => (None, None, None, None),
            };

            out.push(ProviderUsageSummary {
                provider: provider.to_string(),
                today_calls,
                month_calls,
                today_errors,
                today_rate_limited,
                rl_limit,
                rl_remaining,
                rl_reset_epoch,
                today_tokens,
                month_tokens,
                last_called_at,
            });
        }

        Ok(out)
    }

    pub fn seed_watchlist(&self, symbols: &[String]) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        for sym in symbols {
            let clean = sym.trim().to_uppercase();
            if clean.is_empty() {
                continue;
            }
            conn.execute(
                "INSERT OR IGNORE INTO watchlist (symbol, note, created_at) VALUES (?1, '', ?2)",
                params![clean, now],
            )?;
        }
        Ok(())
    }

    pub fn list_watchlist(&self) -> Result<Vec<WatchlistItem>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT symbol, note, avg_cost, shares, created_at FROM watchlist ORDER BY created_at ASC, symbol ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(WatchlistItem {
                    symbol: row.get(0)?,
                    note: row.get(1)?,
                    avg_cost: row.get(2)?,
                    shares: row.get(3)?,
                    created_at: row.get(4)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_watchlist_position(&self, symbol: &str) -> Result<(Option<f64>, Option<f64>)> {
        let clean = symbol.trim().to_uppercase();
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT avg_cost, shares FROM watchlist WHERE symbol = ?1",
                params![clean],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(row.unwrap_or((None, None)))
    }

    pub fn upsert_watchlist(
        &self,
        symbol: &str,
        note: &str,
        avg_cost: Option<f64>,
        shares: Option<f64>,
    ) -> Result<WatchlistItem> {
        let clean = symbol.trim().to_uppercase();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO watchlist (symbol, note, avg_cost, shares, created_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(symbol) DO UPDATE SET
               note = excluded.note,
               avg_cost = excluded.avg_cost,
               shares = excluded.shares",
            params![clean, note.trim(), avg_cost, shares, now],
        )?;
        Ok(WatchlistItem {
            symbol: clean,
            note: note.trim().to_string(),
            avg_cost,
            shares,
            created_at: now,
        })
    }

    pub fn delete_watchlist(&self, symbol: &str) -> Result<bool> {
        let clean = symbol.trim().to_uppercase();
        let conn = self.conn.lock().unwrap();
        let affected = conn.execute("DELETE FROM watchlist WHERE symbol = ?1", params![clean])?;
        Ok(affected > 0)
    }

    pub fn save_decision(&self, card: &DecisionCard) -> Result<i64> {
        let card_json = serde_json::to_string(card)?;
        let action_str = serde_json::to_string(&card.action)?
            .trim_matches('"')
            .to_string();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO decisions (
                symbol, action, confidence, spot_price, entry_low, entry_high,
                stop_loss, take_profit, risk_reward, one_liner, run_digest,
                card_json, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                card.symbol,
                action_str,
                card.confidence as i64,
                card.quote.price,
                card.trade_plan.entry_low,
                card.trade_plan.entry_high,
                card.trade_plan.stop_loss,
                card.trade_plan.take_profit,
                card.trade_plan.risk_reward,
                card.one_liner,
                card.run_digest,
                card_json,
                card.generated_at_utc.to_rfc3339(),
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_history(&self, limit: usize) -> Result<Vec<DecisionRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, symbol, action, confidence, spot_price, entry_low, entry_high,
                    stop_loss, take_profit, risk_reward, one_liner, run_digest,
                    created_at, outcome_status, outcome_return_pct, card_json
             FROM decisions ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit as i64], |row| {
                let card_json: String = row.get(15)?;
                let card: DecisionCard = serde_json::from_str(&card_json).map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        15,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?;
                Ok(DecisionRecord {
                    id: row.get(0)?,
                    symbol: row.get(1)?,
                    action: row.get(2)?,
                    confidence: row.get::<_, i64>(3)? as u8,
                    spot_price: row.get(4)?,
                    entry_low: row.get(5)?,
                    entry_high: row.get(6)?,
                    stop_loss: row.get(7)?,
                    take_profit: row.get(8)?,
                    risk_reward: row.get(9)?,
                    one_liner: row.get(10)?,
                    run_digest: row.get(11)?,
                    created_at: row.get(12)?,
                    outcome_status: row.get(13)?,
                    outcome_return_pct: row.get(14)?,
                    card,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_pending_buy_decisions(&self) -> Result<Vec<(i64, String, f64, f64, f64)>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, symbol, spot_price, stop_loss, take_profit
             FROM decisions
             WHERE action = 'BUY' AND (outcome_status IS NULL OR outcome_status = 'OPEN')
             ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn latest_decision_levels(
        &self,
        symbol: &str,
    ) -> Result<Option<(String, f64, f64, f64, f64)>> {
        let clean = symbol.trim().to_uppercase();
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT action, entry_low, entry_high, stop_loss, take_profit
                 FROM decisions
                 WHERE symbol = ?1
                 ORDER BY id DESC LIMIT 1",
                params![clean],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        Ok(row)
    }

    pub fn update_outcome(&self, id: i64, status: &str, return_pct: f64) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE decisions SET outcome_status = ?1, outcome_return_pct = ?2, outcome_checked_at = ?3 WHERE id = ?4",
            params![status, (return_pct * 100.0).round() / 100.0, Utc::now().to_rfc3339(), id],
        )?;
        Ok(())
    }

    pub fn should_send_alert(
        &self,
        symbol: &str,
        action: &str,
        cooldown_minutes: i64,
    ) -> Result<bool> {
        let clean = symbol.trim().to_uppercase();
        let conn = self.conn.lock().unwrap();
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT last_action, last_sent_at FROM alert_cooldown WHERE symbol = ?1",
                params![clean],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;

        let Some((last_action, last_sent_str)) = row else {
            return Ok(true);
        };
        if last_action != action {
            return Ok(true);
        }
        let Ok(last_sent) = DateTime::parse_from_rfc3339(&last_sent_str) else {
            return Ok(true);
        };
        let elapsed = Utc::now() - last_sent.with_timezone(&Utc);
        Ok(elapsed >= Duration::minutes(cooldown_minutes))
    }

    pub fn mark_alert_sent(&self, symbol: &str, action: &str) -> Result<()> {
        let clean = symbol.trim().to_uppercase();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO alert_cooldown (symbol, last_action, last_sent_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(symbol) DO UPDATE SET last_action = excluded.last_action, last_sent_at = excluded.last_sent_at",
            params![clean, action, now],
        )?;
        Ok(())
    }
}
