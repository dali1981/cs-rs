//! Backtest a long straddle around NVDA's August 2024 earnings on the demo fixtures.
//!
//! From the workspace root (or with `DEMO_FIXTURES_DIR` set):
//! `cargo run --no-default-features -p cs-app --example run_backtest`

use anyhow::{Context, Result};
use chrono::NaiveDate;
use cs_app::{run_backtest, DataSourceConfig, EarningsSourceConfig};
use cs_backtest::{BacktestConfig, SpreadType};
use cs_domain::{TimingConfig, TradeSelectionCriteria};

#[tokio::main]
async fn main() -> Result<()> {
    // The setup of configs/demo.toml
    let config = BacktestConfig {
        start_date: NaiveDate::from_ymd_opt(2024, 8, 14).context("start date")?,
        end_date: NaiveDate::from_ymd_opt(2024, 8, 28).context("end date")?,
        symbols: Some(vec!["NVDA".to_string()]),
        spread: SpreadType::Straddle,
        straddle_entry_days: 6,
        straddle_exit_days: 2,
        timing: TimingConfig {
            entry_hour: 14,
            entry_minute: 30,
            exit_hour: 14,
            exit_minute: 30,
        },
        selection: TradeSelectionCriteria {
            min_short_dte: 5,
            max_short_dte: 45,
            ..TradeSelectionCriteria::default()
        },
        parallel: false,
        ..BacktestConfig::default()
    };

    let result = run_backtest(config, &DataSourceConfig::Demo, &EarningsSourceConfig::Demo).await?;
    anyhow::ensure!(
        result.successful_trades() > 0,
        "no trade on the demo fixtures"
    );

    println!("opportunities:  {}", result.total_opportunities);
    println!("trades entered: {}", result.successful_trades());
    println!("total P&L:      {}", result.total_pnl_with_hedge());
    println!("average P&L:    {}", result.avg_pnl());
    println!("win rate:       {}", result.win_rate());
    Ok(())
}
