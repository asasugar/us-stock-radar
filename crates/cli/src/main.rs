use anyhow::Result;
use clap::{Parser, Subcommand};
use radar_core::{DecisionCard, DecisionConfig, RadarEngine};

#[derive(Parser)]
#[command(
    name = "radar",
    version,
    about = "US Stock AI Radar — 3-second buy/sell decision card powered by Rust"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Analyze one or more US stock tickers (e.g. `radar check NVDA AAPL --cost 125`)
    Check {
        /// US stock ticker symbols
        #[arg(required = true)]
        symbols: Vec<String>,
        /// Optional existing position average cost (USD)
        #[arg(long)]
        cost: Option<f64>,
        /// Optional share count (used with --cost to compute USD PnL)
        #[arg(long)]
        shares: Option<f64>,
        /// Output raw JSON instead of terminal decision card
        #[arg(long)]
        json: bool,
    },
}

fn print_card(card: &DecisionCard) {
    println!("============================================================");
    println!(
        "  {}  |  ${:.2} ({:+.2}%)  |  {}",
        card.symbol, card.quote.price, card.quote.change_pct, card.market_time_et
    );
    if card.quote.pre_market_price.is_some() || card.quote.post_market_price.is_some() {
        println!(
            "  Pre-Market: {}   Post-Market: {}",
            card.quote
                .pre_market_price
                .map_or("N/A".into(), |v| format!("${v:.2}")),
            card.quote
                .post_market_price
                .map_or("N/A".into(), |v| format!("${v:.2}")),
        );
    }
    println!("------------------------------------------------------------");
    println!(
        "  Action: {}  |  Confidence: {}/100  |  Tech Score: {}/100",
        card.action.label(),
        card.confidence,
        card.technical.technical_score
    );
    println!("  Summary: {}", card.one_liner);
    if let Some(pos) = &card.position {
        println!(
            "  Position: Avg ${:.2} | PnL {:+.2}%{} | Trailing Stop: ${:.2}",
            pos.avg_cost,
            pos.unrealized_pnl_pct,
            pos.unrealized_pnl_usd
                .map_or(String::new(), |u| format!(" (${u:+.2})")),
            pos.trailing_stop
        );
    }
    if card.overridden_by_guardrail {
        println!("  [Risk Override Triggered]:");
        for r in &card.override_reasons {
            println!("    - {r}");
        }
    }
    println!("------------------------------------------------------------");
    println!(
        "  Entry Zone: ${:.2} ~ ${:.2}   Stop: ${:.2} (-{:.1}%)   Target: ${:.2} (+{:.1}%)",
        card.trade_plan.entry_low,
        card.trade_plan.entry_high,
        card.trade_plan.stop_loss,
        card.trade_plan.risk_pct,
        card.trade_plan.take_profit,
        card.trade_plan.reward_pct,
    );
    println!(
        "  R:R: {:.2}:1 ({})   Weekly: {:?}   MACD: {:+.2} ({})   Vol/Price: {}",
        card.trade_plan.risk_reward,
        if card.trade_plan.rr_pass {
            "PASS"
        } else {
            "LOW"
        },
        card.technical.weekly_trend,
        card.technical.macd_hist,
        if card.technical.macd_bullish {
            "Bull"
        } else {
            "Bear"
        },
        card.technical.volume_price_signal,
    );
    println!(
        "  EMA20: ${:.2} (Bias {:+.2}%)   EMA50: ${:.2}   RSI14: {:.1}   RS vs SPY(20d): {}",
        card.technical.ema20,
        card.technical.bias_ema20_pct,
        card.technical.ema50,
        card.technical.rsi14,
        card.technical
            .rs_vs_spy_20d_pct
            .map_or("N/A".into(), |v| format!("{v:+.2}%")),
    );
    println!("------------------------------------------------------------");
    println!("  Regime: {}", card.regime.summary);
    if !card.events.flags.is_empty() {
        println!("  Guardrails: {}", card.events.flags.join(" | "));
    } else if let Some(d) = &card.events.next_earnings_date {
        println!(
            "  Next Earnings: {} (in {}d)",
            d,
            card.events.days_to_earnings.unwrap_or(-1)
        );
    }
    if let Some(opt) = &card.options {
        println!(
            "  Options ({}): {} | P/C Vol: {} | ATM IV: {} | Implied Move: {}",
            opt.expiration.as_deref().unwrap_or("near"),
            opt.label,
            opt.put_call_volume_ratio
                .map_or("N/A".into(), |v| format!("{v:.2}")),
            opt.atm_iv_pct.map_or("N/A".into(), |v| format!("{v:.1}%")),
            opt.implied_move_pct
                .map_or("N/A".into(), |v| format!("±{v:.1}%")),
        );
    }
    if let Some(f) = &card.fundamentals {
        println!(
            "  Fundamentals: MCap {} | PE {} | Rev YoY {} | Beta {}{}",
            f.market_cap_b
                .map_or("N/A".into(), |v| format!("${v:.1}B")),
            f.forward_pe
                .or(f.trailing_pe)
                .map_or("N/A".into(), |v| format!("{v:.1}x")),
            f.revenue_growth_yoy_pct
                .map_or("N/A".into(), |v| format!("{v:+.1}%")),
            f.beta.map_or("N/A".into(), |v| format!("{v:.2}")),
            if f.flags.is_empty() {
                String::new()
            } else {
                format!(" [{}]", f.flags.join(", "))
            }
        );
    }
    if let Some(bt) = &card.backtest {
        println!("  2Y Rule Backtest: {}", bt.summary);
    }
    if !card.bull_points.is_empty() {
        println!("  Bull Case:");
        for b in &card.bull_points {
            println!("    + {b}");
        }
    }
    if !card.bear_points.is_empty() {
        println!("  Bear / Risks:");
        for b in &card.bear_points {
            println!("    - {b}");
        }
    }
    if !card.events.recent_sec_filings.is_empty() {
        println!("  Recent SEC Filings (7d):");
        for f in card.events.recent_sec_filings.iter().take(3) {
            println!("    * [{}] Form {} — {}", f.filing_date, f.form, f.description);
        }
    }
    if !card.events.recent_news.is_empty() {
        println!("  Recent News:");
        for n in card.events.recent_news.iter().take(3) {
            println!("    * [{}] {}", n.source, n.headline);
        }
    }
    if !card.data_warnings.is_empty() {
        println!("  Data Warnings:");
        for w in &card.data_warnings {
            println!("    ! {w}");
        }
    }
    println!(
        "  Engine: {}  |  Run Digest: {}",
        card.llm_model
            .as_deref()
            .unwrap_or("Deterministic Rules Only"),
        card.run_digest
    );
    println!("============================================================\n");
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn".into()),
        )
        .init();

    let cli = Cli::parse();
    let config = DecisionConfig::from_env();
    let engine = RadarEngine::new(config)?;

    match cli.command {
        Commands::Check {
            symbols,
            cost,
            shares,
            json,
        } => {
            for sym in symbols {
                let card = engine.analyze_with_position(&sym, cost, shares).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&card)?);
                } else {
                    print_card(&card);
                }
            }
        }
    }

    Ok(())
}
