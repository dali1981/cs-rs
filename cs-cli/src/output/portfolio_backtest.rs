//! Terminal report of a chronological portfolio backtest.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use console::style;
use cs_backtest::PortfolioBacktestResult;
use cs_domain::portfolio::SkipReason;
use tabled::{builder::Builder, settings::Style};

use super::or_na;

const SAMPLE_TRADES: usize = 5;

pub struct PortfolioBacktestOutputHandler;

impl PortfolioBacktestOutputHandler {
    pub fn display(result: &PortfolioBacktestResult) {
        if result.has_unresolved_exits() {
            println!("{}", style(unresolved_report(result)).yellow().bold());
        }
        println!("{}", format_report(result));
    }
}

fn table(rows: Vec<(&str, String)>) -> String {
    let mut builder = Builder::default();
    builder.push_record(["Metric", "Value"]);
    for (metric, value) in rows {
        builder.push_record([metric.to_string(), value]);
    }
    builder.build().with(Style::rounded()).to_string()
}

fn unresolved_report(result: &PortfolioBacktestResult) -> String {
    let mut out = format!(
        "WARNING: {} sized trade(s) have unresolved exits; their P&L is not in the results below.",
        result.unresolved_exits.len()
    );
    for u in &result.unresolved_exits {
        let _ = write!(
            out,
            "\n  {} {} entry {} exit {} q={} capital ${:.2} phase {} reason {} {}",
            u.symbol,
            u.vehicle_id,
            u.entry_time.to_rfc3339(),
            u.scheduled_exit_time.to_rfc3339(),
            u.decision.final_contracts,
            u.capital_committed,
            u.phase,
            u.reason,
            u.details.as_deref().unwrap_or("")
        );
    }
    out
}

/// The report below the unresolved-exit warning.
fn format_report(result: &PortfolioBacktestResult) -> String {
    let rm = &result.realized_metrics;
    let pct = |v: f64| format!("{v:.2}%");
    let fraction_pct = |v: Option<f64>| or_na(v.map(|v| v * 100.0), 2, "%");

    let mut rows = vec![
        ("Initial Equity", format!("${:.2}", result.initial_equity)),
        ("Final Equity", format!("${:.2}", result.final_equity)),
        ("Total Return", pct(rm.total_return_pct)),
        ("CAGR", fraction_pct(rm.cagr)),
        ("Ann. Volatility", fraction_pct(rm.ann_vol)),
        ("Ann. Sharpe", or_na(rm.ann_sharpe, 2, "")),
        ("Sortino", or_na(rm.sortino, 2, "")),
        ("Calmar", or_na(rm.calmar, 2, "")),
        ("Max Drawdown", pct(rm.max_drawdown_pct)),
        ("Worst Day", or_na(rm.worst_day_pct, 2, "%")),
        ("Mean BPR Utilization", pct(rm.mean_bpr_util_pct)),
        ("Peak BPR Utilization", pct(rm.peak_bpr_util_pct)),
        ("Series Mode", result.series_mode.as_str().to_string()),
    ];
    if let Some(summary) = &result.summary {
        rows.push(("Binding Regime", format!("{:?}", summary.binding_regime)));
    }

    // min-lot, BPR, hygiene, other
    let mut skipped = [0usize; 4];
    for reason in result.decisions.iter().filter_map(|d| d.skip_reason) {
        let slot = match reason {
            SkipReason::MinLotExceedsRiskBudget => 0,
            SkipReason::InsufficientBpr => 1,
            SkipReason::HygieneExcluded => 2,
            SkipReason::MissingRiskEstimate
            | SkipReason::MaxContractsZero
            | SkipReason::ZeroAllocationWeight => 3,
        };
        skipped[slot] += 1;
    }
    let accounting = vec![
        (
            "Total Opportunities",
            result.total_opportunities.to_string(),
        ),
        ("Entry Drops", result.dropped_events.len().to_string()),
        ("Sizing Decisions", result.decisions.len().to_string()),
        ("Trades Executed", result.sized_trades.len().to_string()),
        ("Skipped Min-Lot", skipped[0].to_string()),
        ("Skipped BPR", skipped[1].to_string()),
        ("Skipped Hygiene", skipped[2].to_string()),
        ("Skipped Other", skipped[3].to_string()),
        (
            "Unresolved Exits",
            result.unresolved_exits.len().to_string(),
        ),
    ];

    let mut out = format!(
        "Portfolio Results:\n{}\n\nExecution Accounting:\n{}",
        table(rows),
        table(accounting)
    );
    if !result.sized_trades.is_empty() {
        out.push_str("\n\nSample Trades:");
        for (i, t) in result.sized_trades.iter().take(SAMPLE_TRADES).enumerate() {
            let _ = write!(
                out,
                "\n  {}. {} {} q={} | net P&L: ${:.2} | capital: ${:.2}",
                i + 1,
                t.symbol,
                t.vehicle_id,
                t.decision.final_contracts,
                t.scaled_net_pnl,
                t.capital_committed
            );
        }
    }
    if !result.dropped_events.is_empty() {
        let mut by_reason: BTreeMap<&str, usize> = BTreeMap::new();
        for (_, error) in &result.dropped_events {
            *by_reason.entry(error.reason.as_str()).or_default() += 1;
        }
        out.push_str("\n\nDropped Events:");
        for (reason, count) in by_reason {
            let _ = write!(out, "\n  {reason}: {count}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cs_domain::portfolio::{
        CalendarSeriesMode, PortfolioRealizedMetrics, SizingDecision, UnresolvedExitRecord,
    };
    use rust_decimal::Decimal;

    #[test]
    fn an_unresolved_exit_is_named_with_its_size_and_reason() {
        let entry = chrono::Utc::now();
        let decision = SizingDecision {
            trade_id: "t1".into(),
            entry_time: entry,
            equity_at_entry: Decimal::from(1000),
            unit_min_capital: None,
            unit_risk_estimate: None,
            risk_estimate_source: None,
            continuous_contracts: None,
            risk_limited_contracts: 3,
            bpr_limited_contracts: 3,
            final_contracts: 3,
            skip_reason: None,
        };
        let result = PortfolioBacktestResult {
            initial_equity: Decimal::from(1000),
            final_equity: Decimal::from(1000),
            equity_curve: Vec::new(),
            sized_trades: Vec::new(),
            decisions: vec![decision.clone()],
            unresolved_exits: vec![UnresolvedExitRecord {
                strategy_id: "s".into(),
                trade_id: "t1".into(),
                symbol: "NVDA".into(),
                vehicle_id: "straddle-long".into(),
                entry_time: entry,
                scheduled_exit_time: entry,
                decision,
                capital_committed: Decimal::from(500),
                reason: "PRICING_ERROR".into(),
                details: None,
                phase: "exit".into(),
            }],
            attributions: Vec::new(),
            realized_metrics: PortfolioRealizedMetrics {
                total_return_pct: 0.0,
                cagr: None,
                ann_vol: None,
                ann_sharpe: None,
                sortino: None,
                calmar: None,
                max_drawdown_pct: 0.0,
                worst_day_pct: None,
                mean_bpr_util_pct: 0.0,
                peak_bpr_util_pct: 0.0,
            },
            series_mode: CalendarSeriesMode::CohortRealized,
            summary: None,
            rebalance_history: Vec::new(),
            executed_results: Vec::new(),
            dropped_events: Vec::new(),
            total_opportunities: 1,
        };
        let warning = unresolved_report(&result);
        assert!(warning.contains("1 sized trade(s) have unresolved exits"));
        for part in ["NVDA", "q=3", "$500.00", "PRICING_ERROR"] {
            assert!(warning.contains(part), "{part}: {warning}");
        }
        assert!(format_report(&result).contains("Unresolved Exits"));
    }
}
