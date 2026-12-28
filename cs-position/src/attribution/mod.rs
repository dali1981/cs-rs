//! Position attribution module for P&L decomposition
//!
//! Collects daily snapshots of position Greeks and computes P&L attribution
//! by delta, gamma, theta, and vega contributions.

mod daily_marks;
mod greeks_computer;
mod leg_attribution;
mod snapshot_collector;
mod valuation;

pub use daily_marks::{collect_daily_marks, DailyMarksInput, DailyMarksOutput};
pub use greeks_computer::{GreeksComputer, SnapshotGreeks};
pub use leg_attribution::LegAttributionCalculator;
pub use snapshot_collector::SnapshotCollector;
pub use valuation::SnapshotValuator;

use chrono::{DateTime, Utc};
use cs_analytics::{PricingModel, DEFAULT_RISK_FREE_RATE};
use cs_domain::{
    AttributionConfig, CompositeTrade, EquityDataRepository, HedgePosition, OptionsDataRepository,
    PositionAttribution,
};
use rust_decimal::Decimal;
use std::sync::Arc;

/// Compute daily P&L attribution mechanically for any trade (hedged or unhedged).
///
/// Runs identically whether `hedge_position.hedges` has rehedges
/// (`rehedge_count() > 0`, including hedge delta P&L) or is empty
/// (`rehedge_count() == 0`, `hedge_shares == 0`, option Greeks only).
///
/// # Arguments
/// * `trade` - The composite trade (provides legs, symbol, expiration)
/// * `hedge_position` - Hedge position timeline (may be empty for unhedged trades)
/// * `entry_time` - Trade entry time
/// * `exit_time` - Trade exit time
/// * `actual_pnl` - Actual P&L for unexplained calculation
/// * `attribution_config` - Configuration for snapshot collection
/// * `entry_iv` - Optional entry implied volatility (required for `EntryIV`)
/// * `options_repo` - Options data repository for IV surfaces
/// * `equity_repo` - Equity data repository for spot prices and HV history
/// * `contract_multiplier` - Contract multiplier (default: 100)
/// * `pricing_model` - The run's IV interpolation model (used by `CurrentMarketIV`)
///
/// # Returns
/// `PositionAttribution` with delta/gamma/theta/vega P&L decomposition
pub async fn compute_position_attribution<T: CompositeTrade + Clone>(
    trade: T,
    hedge_position: &HedgePosition,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
    actual_pnl: Decimal,
    attribution_config: &AttributionConfig,
    entry_iv: Option<f64>,
    options_repo: Arc<dyn OptionsDataRepository>,
    equity_repo: Arc<dyn EquityDataRepository>,
    contract_multiplier: i32,
    pricing_model: PricingModel,
) -> Result<PositionAttribution, String> {
    let symbol = CompositeTrade::symbol(&trade)
        .ok_or_else(|| {
            "Cannot compute attribution for trade with no legs (missing symbol)".to_string()
        })?
        .to_string();
    attribution_config
        .validate()
        .map_err(|err| format!("{symbol}: {err}"))?;

    let valuator = SnapshotValuator::resolve(
        &attribution_config.vol_source,
        entry_iv,
        entry_time,
        options_repo,
        Arc::clone(&equity_repo),
        symbol.clone(),
        pricing_model,
    )
    .await?;

    let mut collector = SnapshotCollector::new(
        trade,
        equity_repo,
        symbol.clone(),
        attribution_config.snapshot_times.clone(),
        valuator,
        contract_multiplier,
        DEFAULT_RISK_FREE_RATE,
    );

    // Set hedge timeline from completed hedging
    collector.set_hedge_timeline(&hedge_position.hedges);

    // Collect daily snapshots
    collector.collect(entry_time, exit_time).await?;

    // Build attribution
    collector
        .build_attribution(actual_pnl)
        .map_err(|err| format!("{symbol}: {err}"))?
        .ok_or_else(|| match collector.missing_snapshots().first() {
            Some((date, reason)) => format!(
                "{symbol}: No snapshots collected for attribution ({} day(s) failed; first {date}: {reason})",
                collector.missing_snapshot_count()
            ),
            None => format!("{symbol}: No snapshots collected for attribution"),
        })
}
