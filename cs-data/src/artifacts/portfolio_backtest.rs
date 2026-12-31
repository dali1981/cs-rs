//! Persistence for one chronological portfolio backtest.

use std::path::Path;

use chrono::{DateTime, Utc};
use cs_domain::artifacts::MatrixDropRow;
use cs_domain::portfolio::{
    CalendarSeriesMode, EquityCurvePoint, PortfolioRealizedMetrics, RebalanceWeightRecord,
    RiskResponsePoint, SizedTradeRecord, SizingDecision, StrategyAttribution, UnresolvedExitRecord,
};
use polars::prelude::*;
use rust_decimal::Decimal;
use serde::Serialize;

use super::portfolio::{
    dec_to_f64, derived_sibling_path, write_equity_curve_parquet, RealizedMetricsJson,
    RebalanceWeightJsonRow,
};
use super::{
    validate_output_extension, write_atomic, write_matrix_drop_rows, write_parquet_atomic, Result,
};

/// Everything a portfolio run reports, borrowed from the caller's result.
pub struct PortfolioBacktestArtifact<'a> {
    pub run_config: &'a serde_json::Value,
    /// Dollars.
    pub initial_equity: Decimal,
    /// Dollars.
    pub final_equity: Decimal,
    pub series_mode: CalendarSeriesMode,
    pub total_opportunities: usize,
    pub realized_metrics: &'a PortfolioRealizedMetrics,
    pub summary: Option<&'a RiskResponsePoint>,
    pub attributions: &'a [StrategyAttribution],
    pub equity_curve: &'a [EquityCurvePoint],
    pub sized_trades: &'a [SizedTradeRecord],
    pub decisions: &'a [SizingDecision],
    pub unresolved_exits: &'a [UnresolvedExitRecord],
    pub rebalance_history: &'a [RebalanceWeightRecord],
    pub dropped_events: &'a [MatrixDropRow],
}

#[derive(Serialize)]
struct PortfolioBacktestJson<'a> {
    run_config: &'a serde_json::Value,
    initial_equity: Decimal,
    final_equity: Decimal,
    series_mode: &'static str,
    total_opportunities: usize,
    realized_metrics: RealizedMetricsJson,
    summary: Option<&'a RiskResponsePoint>,
    attributions: &'a [StrategyAttribution],
    equity_curve: &'a [EquityCurvePoint],
    sized_trades: &'a [SizedTradeRecord],
    decisions: &'a [SizingDecision],
    unresolved_exits: &'a [UnresolvedExitRecord],
    rebalance_history: Vec<RebalanceWeightJsonRow>,
    dropped_events: &'a [MatrixDropRow],
}

/// Write to `.json` (one document) or `.parquet` (a summary row plus `_equity_curve`,
/// `_sized_trades`, `_decisions`, `_unresolved_exits`, `_attributions` and `_dropped_events`
/// sidecars). `rebalance_history` is empty for single-strategy runs and goes to JSON only.
pub fn write_portfolio_backtest_result(
    artifact: &PortfolioBacktestArtifact<'_>,
    output_path: &Path,
) -> Result<()> {
    if validate_output_extension(output_path, "--output")? {
        return write_parquet(artifact, output_path);
    }
    let a = artifact;
    let payload = PortfolioBacktestJson {
        run_config: a.run_config,
        initial_equity: a.initial_equity,
        final_equity: a.final_equity,
        series_mode: a.series_mode.as_str(),
        total_opportunities: a.total_opportunities,
        realized_metrics: a.realized_metrics.into(),
        summary: a.summary,
        attributions: a.attributions,
        equity_curve: a.equity_curve,
        sized_trades: a.sized_trades,
        decisions: a.decisions,
        unresolved_exits: a.unresolved_exits,
        rebalance_history: a.rebalance_history.iter().map(Into::into).collect(),
        dropped_events: a.dropped_events,
    };
    write_atomic(output_path, serde_json::to_vec_pretty(&payload)?)?;
    Ok(())
}

fn text<'a, T: 'a>(name: &str, rows: &'a [T], value: impl Fn(&'a T) -> &'a str) -> Series {
    Series::new(name, rows.iter().map(value).collect::<Vec<_>>())
}

fn times<T>(name: &str, rows: &[T], value: impl Fn(&T) -> DateTime<Utc>) -> Series {
    let values: Vec<_> = rows.iter().map(|r| value(r).to_rfc3339()).collect();
    Series::new(name, values)
}

fn counts<T>(name: &str, rows: &[T], value: impl Fn(&T) -> u32) -> Series {
    Series::new(name, rows.iter().map(value).collect::<Vec<_>>())
}

fn tallies<T>(name: &str, rows: &[T], value: impl Fn(&T) -> usize) -> Series {
    Series::new(
        name,
        rows.iter().map(|r| value(r) as u64).collect::<Vec<_>>(),
    )
}

fn dollars<T>(name: &str, rows: &[T], value: impl Fn(&T) -> Decimal) -> Result<Series> {
    let values = rows
        .iter()
        .map(|r| dec_to_f64(value(r), name))
        .collect::<Result<Vec<_>>>()?;
    Ok(Series::new(name, values))
}

fn decision_columns<T>(rows: &[T], d: impl Fn(&T) -> &SizingDecision) -> Result<Vec<Series>> {
    let unit_min_capital = rows
        .iter()
        .map(|r| {
            d(r).unit_min_capital
                .map(|v| dec_to_f64(v, "unit_min_capital"))
                .transpose()
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(vec![
        counts("q", rows, |r| d(r).final_contracts),
        counts("risk_limited_contracts", rows, |r| {
            d(r).risk_limited_contracts
        }),
        counts("bpr_limited_contracts", rows, |r| {
            d(r).bpr_limited_contracts
        }),
        dollars("equity_at_entry", rows, |r| d(r).equity_at_entry)?,
        Series::new("unit_min_capital", unit_min_capital),
        Series::new(
            "unit_risk_estimate",
            rows.iter()
                .map(|r| d(r).unit_risk_estimate)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "risk_estimate_source",
            rows.iter()
                .map(|r| d(r).risk_estimate_source.map(|s| format!("{s:?}")))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "continuous_contracts",
            rows.iter()
                .map(|r| d(r).continuous_contracts)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "skip_reason",
            rows.iter()
                .map(|r| d(r).skip_reason.map(|s| format!("{s:?}")))
                .collect::<Vec<_>>(),
        ),
    ])
}

fn write_sidecar(columns: Vec<Series>, output_path: &Path, suffix: &str) -> Result<()> {
    let mut df = DataFrame::new(columns)?;
    write_parquet_atomic(&mut df, &derived_sibling_path(output_path, suffix)?)
}

fn write_parquet(a: &PortfolioBacktestArtifact<'_>, output_path: &Path) -> Result<()> {
    let rm = a.realized_metrics;
    let mut summary = DataFrame::new(vec![
        Series::new(
            "initial_equity",
            vec![dec_to_f64(a.initial_equity, "initial_equity")?],
        ),
        Series::new(
            "final_equity",
            vec![dec_to_f64(a.final_equity, "final_equity")?],
        ),
        Series::new("series_mode", vec![a.series_mode.as_str()]),
        Series::new("total_opportunities", vec![a.total_opportunities as u64]),
        Series::new("dropped_events_count", vec![a.dropped_events.len() as u64]),
        Series::new("trades_evaluated", vec![a.decisions.len() as u64]),
        Series::new("trades_executed", vec![a.sized_trades.len() as u64]),
        Series::new(
            "trades_unresolved_exit",
            vec![a.unresolved_exits.len() as u64],
        ),
        Series::new("total_return_pct", vec![rm.total_return_pct]),
        Series::new("cagr", vec![rm.cagr]),
        Series::new("ann_vol", vec![rm.ann_vol]),
        Series::new("ann_sharpe", vec![rm.ann_sharpe]),
        Series::new("sortino", vec![rm.sortino]),
        Series::new("calmar", vec![rm.calmar]),
        Series::new("max_drawdown_pct", vec![rm.max_drawdown_pct]),
        Series::new("worst_day_pct", vec![rm.worst_day_pct]),
        Series::new("mean_bpr_util_pct", vec![rm.mean_bpr_util_pct]),
        Series::new("peak_bpr_util_pct", vec![rm.peak_bpr_util_pct]),
    ])?;
    write_parquet_atomic(&mut summary, output_path)?;

    write_equity_curve_parquet(
        a.equity_curve,
        &derived_sibling_path(output_path, "equity_curve")?,
    )?;

    let t = a.sized_trades;
    let mut columns = vec![
        text("trade_id", t, |r| &r.trade_id),
        text("symbol", t, |r| &r.symbol),
        text("vehicle_id", t, |r| &r.vehicle_id),
        times("entry_time", t, |r| r.entry_time),
        times("exit_time", t, |r| r.exit_time),
        dollars("scaled_gross_pnl", t, |r| r.scaled_gross_pnl)?,
        dollars("scaled_trading_costs", t, |r| r.scaled_trading_costs)?,
        dollars("scaled_net_pnl", t, |r| r.scaled_net_pnl)?,
        dollars("capital_committed", t, |r| r.capital_committed)?,
    ];
    columns.extend(decision_columns(t, |r| &r.decision)?);
    write_sidecar(columns, output_path, "sized_trades")?;

    let d = a.decisions;
    let mut columns = vec![
        text("trade_id", d, |r| &r.trade_id),
        times("entry_time", d, |r| r.entry_time),
    ];
    columns.extend(decision_columns(d, |r| r)?);
    write_sidecar(columns, output_path, "decisions")?;

    let u = a.unresolved_exits;
    let mut columns = vec![
        text("strategy_id", u, |r| &r.strategy_id),
        text("trade_id", u, |r| &r.trade_id),
        text("symbol", u, |r| &r.symbol),
        text("vehicle_id", u, |r| &r.vehicle_id),
        times("entry_time", u, |r| r.entry_time),
        times("scheduled_exit_time", u, |r| r.scheduled_exit_time),
        dollars("capital_committed", u, |r| r.capital_committed)?,
        text("phase", u, |r| &r.phase),
        text("reason", u, |r| &r.reason),
        Series::new(
            "details",
            u.iter().map(|r| r.details.as_deref()).collect::<Vec<_>>(),
        ),
    ];
    columns.extend(decision_columns(u, |r| &r.decision)?);
    write_sidecar(columns, output_path, "unresolved_exits")?;

    let s = a.attributions;
    write_sidecar(
        vec![
            text("strategy_id", s, |r| &r.strategy_id),
            dollars("realized_pnl", s, |r| r.realized_pnl)?,
            Series::new(
                "contribution_to_return_pct",
                s.iter()
                    .map(|r| r.contribution_to_return_pct)
                    .collect::<Vec<_>>(),
            ),
            tallies("trades_executed", s, |r| r.trades_executed),
            tallies("trades_skipped_min_lot", s, |r| r.trades_skipped_min_lot),
            tallies("trades_skipped_bpr", s, |r| r.trades_skipped_bpr),
            tallies("trades_unresolved_exit", s, |r| r.trades_unresolved_exit),
        ],
        output_path,
        "attributions",
    )?;

    write_matrix_drop_rows(
        a.dropped_events,
        &derived_sibling_path(output_path, "dropped_events")?,
    )
}
