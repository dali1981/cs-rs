//! Run summaries the front ends print: buying-power metrics and the per-vehicle matrix table.

use cs_domain::decimal_to_f64;
use std::collections::{BTreeMap, HashMap};

use cs_domain::{
    per_trade_sharpe, sample_std, EnrichmentDegradation, HasAccounting, ReturnBasis,
    StructuredTradeResult,
};
use cs_position::margin::bpr::build_portfolio_bpr_timeline;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::{BacktestResult, MatrixBacktestResult, TradeResultMethods};

/// Buying-power usage and return on it, on the run's initial or maintenance requirement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BprMetricsSummary {
    pub trades_with_bpr: usize,
    pub total_trades: usize,
    pub use_maintenance: bool,
    pub portfolio_max_bpr: Decimal,
    pub portfolio_avg_bpr: Decimal,
    pub portfolio_roc: f64,
    pub mean_trade_roc: f64,
    pub std_trade_roc: Option<f64>,
    pub trade_roc_sharpe: Option<f64>,
    pub max_option_bpr: Decimal,
    pub max_hedge_bpr: Decimal,
}

impl BprMetricsSummary {
    pub fn basis_label(&self) -> &'static str {
        if self.use_maintenance {
            "maint"
        } else {
            "initial"
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VehicleMatrixSummary {
    pub vehicle_id: String,
    pub n: usize,
    pub wins: usize,
    pub win_rate: Option<f64>,
    pub total_pnl: Decimal,
    pub mean_pnl: Option<Decimal>,
    pub mean_return_pct: Option<f64>,
    pub all_print: usize,
    pub arb_violations: usize,
    pub dte0_exits: usize,
    pub drops: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatrixSummary {
    pub signal_name: String,
    pub return_basis: ReturnBasis,
    pub total_opportunities: usize,
    pub executed_trades: usize,
    pub dropped_trades: usize,
    pub degraded_trade_count: usize,
    pub degraded_enrichments: BTreeMap<EnrichmentDegradation, usize>,
    pub vehicles: Vec<VehicleMatrixSummary>,
}

impl BacktestResult<StructuredTradeResult> {
    /// `None` when no trade carries a buying-power timeline with a non-zero requirement.
    pub fn bpr_summary(&self) -> Option<BprMetricsSummary> {
        let portfolio = build_portfolio_bpr_timeline(&self.results)?;
        let use_maintenance = self.margin_config.use_maintenance;
        let summary = &portfolio.summary;
        let (portfolio_max_bpr, portfolio_avg_bpr) = if use_maintenance {
            (summary.max_total_maint, summary.avg_total_maint)
        } else {
            (summary.max_total_initial, summary.avg_total_initial)
        };
        let (max_option_bpr, max_hedge_bpr) = if use_maintenance {
            (summary.max_option_maint, summary.max_hedge_maint)
        } else {
            let max = |f: fn(&cs_domain::BprSnapshot) -> Decimal| {
                portfolio
                    .snapshots
                    .iter()
                    .map(f)
                    .fold(Decimal::ZERO, Decimal::max)
            };
            (max(|s| s.option_initial), max(|s| s.hedge_initial))
        };

        let mut trade_rocs = Vec::new();
        let mut trades_with_bpr = 0usize;
        for trade in &self.results {
            let Some(timeline) = trade.bpr_timeline.as_ref() else {
                continue;
            };
            trades_with_bpr += 1;
            let denom = if use_maintenance {
                timeline.summary.max_total_maint
            } else {
                timeline.summary.max_total_initial
            };
            if denom.is_zero() {
                continue;
            }
            if let Some(roc) = decimal_to_f64(trade.net_total_pnl() / denom) {
                trade_rocs.push(roc);
            }
        }
        if trade_rocs.is_empty() {
            return None;
        }

        let total_pnl = if self.has_hedging() {
            self.total_pnl_with_hedge()
        } else {
            self.total_pnl()
        };
        let portfolio_roc = if portfolio_max_bpr.is_zero() {
            0.0
        } else {
            decimal_to_f64(total_pnl / portfolio_max_bpr)?
        };

        Some(BprMetricsSummary {
            trades_with_bpr,
            total_trades: self.results.len(),
            use_maintenance,
            portfolio_max_bpr,
            portfolio_avg_bpr,
            portfolio_roc,
            mean_trade_roc: trade_rocs.iter().sum::<f64>() / trade_rocs.len() as f64,
            std_trade_roc: sample_std(&trade_rocs),
            trade_roc_sharpe: per_trade_sharpe(&trade_rocs),
            max_option_bpr,
            max_hedge_bpr,
        })
    }
}

impl MatrixBacktestResult {
    /// Per-vehicle metrics on the run's configured return basis.
    pub fn summary(&self) -> MatrixSummary {
        self.summary_for_basis(self.return_basis)
    }

    pub fn summary_for_basis(&self, basis: ReturnBasis) -> MatrixSummary {
        let mut drop_counts: HashMap<&str, usize> = HashMap::new();
        for (vehicle_id, _) in &self.dropped_events {
            *drop_counts.entry(vehicle_id.as_str()).or_insert(0) += 1;
        }

        let vehicles = self
            .vehicles
            .iter()
            .map(|vehicle_id| {
                let trades: Vec<_> = self
                    .results
                    .iter()
                    .filter(|r| &r.vehicle_id == vehicle_id)
                    .collect();
                let n = trades.len();
                let wins = trades
                    .iter()
                    .filter(|r| r.net_total_pnl() > Decimal::ZERO)
                    .count();
                let total_pnl: Decimal = trades.iter().map(|r| r.net_total_pnl()).sum();
                let returns: Vec<f64> = trades
                    .iter()
                    .filter_map(|r| {
                        let denom = r.return_basis_value_with(
                            basis,
                            self.hedge_capital_basis,
                            self.hedge_margin_rate,
                        )?;
                        if denom <= Decimal::ZERO {
                            return None;
                        }
                        (r.net_total_pnl() / denom * Decimal::from(100)).to_f64()
                    })
                    .collect();
                let all_print = trades
                    .iter()
                    .filter(|r| {
                        r.n_legs > 0
                            && usize::from(r.entry_leg_sources.print) == r.n_legs
                            && usize::from(r.exit_leg_sources.print) == r.n_legs
                    })
                    .count();

                VehicleMatrixSummary {
                    vehicle_id: vehicle_id.clone(),
                    n,
                    wins,
                    win_rate: (n > 0).then(|| wins as f64 / n as f64),
                    total_pnl,
                    mean_pnl: (n > 0).then(|| total_pnl / Decimal::from(n)),
                    mean_return_pct: (!returns.is_empty())
                        .then(|| returns.iter().sum::<f64>() / returns.len() as f64),
                    all_print,
                    arb_violations: trades.iter().filter(|r| r.has_static_arb_violation).count(),
                    dte0_exits: trades.iter().filter(|r| r.is_0dte_exit).count(),
                    drops: drop_counts.get(vehicle_id.as_str()).copied().unwrap_or(0),
                }
            })
            .collect();

        MatrixSummary {
            signal_name: self.signal_name.clone(),
            return_basis: basis,
            total_opportunities: self.total_opportunities,
            executed_trades: self.results.len(),
            dropped_trades: self.dropped_events.len(),
            degraded_trade_count: self.degraded_trade_count(),
            degraded_enrichments: self.degraded_enrichment_counts(),
            vehicles,
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};
    use cs_domain::accounting::{BprSnapshot, BprTimeline};
    use cs_domain::PerContract;
    use cs_domain::{
        HedgeCapitalBasis, MarginConfig, ReturnBasis, StructureKind, StructuredTradeResult,
        TradeDirection, DEFAULT_HEDGE_MARGIN_RATE,
    };
    use rust_decimal::Decimal;

    use crate::trade_view::tests::make_result;
    use crate::{BacktestResult, MatrixBacktestResult, TradeGenerationError};

    fn d(v: i64) -> Decimal {
        Decimal::from(v)
    }

    fn trade(vehicle: &str, pnl: i64) -> StructuredTradeResult {
        let mut t = make_result(
            StructureKind::Straddle,
            TradeDirection::Long,
            Vec::new(),
            None,
            None,
            None,
        );
        t.vehicle_id = vehicle.into();
        t.pnl = PerContract::new(d(pnl));
        t
    }

    fn timeline(option: (i64, i64), hedge: (i64, i64)) -> Option<BprTimeline> {
        Some(BprTimeline::new(vec![BprSnapshot {
            ts: Utc.with_ymd_and_hms(2025, 2, 11, 15, 0, 0).unwrap(),
            option_initial: d(option.0),
            option_maint: d(option.1),
            hedge_initial: d(hedge.0),
            hedge_maint: d(hedge.1),
        }]))
    }

    fn backtest(
        results: Vec<StructuredTradeResult>,
        use_maintenance: bool,
    ) -> BacktestResult<StructuredTradeResult> {
        BacktestResult {
            total_opportunities: results.len(),
            results,
            dropped_events: Vec::new(),
            return_basis: ReturnBasis::CapitalRequired,
            margin_config: MarginConfig {
                use_maintenance,
                ..MarginConfig::default()
            },
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        }
    }

    #[test]
    fn bpr_summary_is_none_without_a_timeline() {
        assert_eq!(backtest(vec![trade("a", 50)], true).bpr_summary(), None);
    }

    #[test]
    fn bpr_summary_follows_the_maintenance_switch() {
        let mut first = trade("a", 50);
        first.bpr_timeline = timeline((1000, 800), (500, 400));
        let mut second = trade("a", -10);
        second.bpr_timeline = timeline((200, 100), (0, 0));
        // Hedged P&L replaces option P&L in both the per-trade and the portfolio return.
        second.hedge_pnl = Some(PerContract::new(d(-10)));
        second.total_pnl_with_hedge = Some(PerContract::new(d(-20)));
        let results = vec![first, second, trade("a", 7)];

        let maint = backtest(results.clone(), true).bpr_summary().unwrap();
        assert_eq!((maint.trades_with_bpr, maint.total_trades), (2, 3));
        assert_eq!(maint.basis_label(), "maint");
        assert_eq!(maint.portfolio_max_bpr, d(1300));
        assert_eq!(
            (maint.max_option_bpr, maint.max_hedge_bpr),
            (d(900), d(400))
        );
        let (a, b) = (50.0_f64 / 1200.0, -20.0_f64 / 100.0);
        assert!((maint.mean_trade_roc - (a + b) / 2.0).abs() < 1e-12);
        assert!((maint.std_trade_roc.unwrap() - (a - b) / 2.0_f64.sqrt()).abs() < 1e-12);
        assert!(maint.trade_roc_sharpe.is_some());
        assert!((maint.portfolio_roc - 37.0 / 1300.0).abs() < 1e-12);

        let initial = backtest(results, false).bpr_summary().unwrap();
        assert_eq!(initial.basis_label(), "initial");
        assert_eq!(initial.portfolio_max_bpr, d(1700));
        assert_eq!(
            (initial.max_option_bpr, initial.max_hedge_bpr),
            (d(1200), d(500))
        );
    }

    #[test]
    fn matrix_summary_uses_the_configured_return_basis_and_hedged_pnl() {
        let mut winner = trade("a", 50);
        winner.entry_net_cost = PerContract::new(d(200));
        winner.capital_required_val = Some(PerContract::new(d(400)));
        winner.is_0dte_exit = true;
        winner.has_static_arb_violation = true;
        let mut loser = trade("a", -10);
        loser.entry_net_cost = PerContract::new(d(600));
        loser.capital_required_val = Some(PerContract::new(d(100)));
        loser.total_pnl_with_hedge = Some(PerContract::new(d(-30)));
        let dropped = TradeGenerationError {
            symbol: "X".into(),
            earnings_date: chrono::NaiveDate::from_ymd_opt(2025, 2, 12).unwrap(),
            earnings_time: cs_domain::EarningsTime::AfterMarketClose,
            reason: "SELECTION_FAILED".into(),
            details: None,
            phase: "selection".into(),
        };
        let mut result = MatrixBacktestResult {
            signal_name: "s".into(),
            vehicles: vec!["a".into(), "empty".into()],
            results: vec![winner, loser],
            dropped_events: vec![("empty".into(), dropped)],
            total_opportunities: 3,
            return_basis: ReturnBasis::CapitalRequired,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        };

        let capital = result.summary();
        assert_eq!((capital.executed_trades, capital.dropped_trades), (2, 1));
        let a = &capital.vehicles[0];
        assert_eq!((a.n, a.wins, a.win_rate), (2, 1, Some(0.5)));
        assert_eq!((a.total_pnl, a.mean_pnl), (d(20), Some(d(10))));
        assert_eq!(a.mean_return_pct, Some((12.5 - 30.0) / 2.0));
        assert_eq!((a.arb_violations, a.dte0_exits, a.drops), (1, 1, 0));
        let empty = &capital.vehicles[1];
        assert_eq!((empty.n, empty.drops), (0, 1));
        assert_eq!(
            (empty.win_rate, empty.mean_pnl, empty.mean_return_pct),
            (None, None, None)
        );

        result.return_basis = ReturnBasis::Premium;
        let premium = result.summary();
        assert_eq!(premium.return_basis, ReturnBasis::Premium);
        assert_eq!(
            premium.vehicles[0].mean_return_pct,
            Some((25.0 - 5.0) / 2.0)
        );
    }
}
