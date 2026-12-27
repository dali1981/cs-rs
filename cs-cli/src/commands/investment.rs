//! Thin CLI command handlers for `cs evaluate`, `cs risk-sweep`, and `cs allocate`.

use std::collections::BTreeMap;

use anyhow::{ensure, Context, Result};
use async_trait::async_trait;
use console::style;
use cs_backtest::investment::{
    PortfolioAllocator, PortfolioAllocatorConfig, PureSignalEvaluator, RiskTargetConfig,
    RiskTargetSimulator, SleeveInput,
};
use cs_domain::investment::{
    EntryOrdering, PureSignalConfig, SleeveScreeningConfig, SleeveSpec, TradeUnitSnapshot,
    UnitRiskMeasure,
};
use cs_domain::{HedgeCapitalBasis, DEFAULT_HEDGE_MARGIN_RATE};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use tabled::{Table, Tabled};

use super::CommandHandler;
use crate::args::{AllocateArgs, EvaluateArgs, GlobalArgs, RiskSweepArgs};
use crate::output;
use crate::output::investment_io::{
    read_matrix_drop_counts, read_matrix_snapshots, write_portfolio_allocation_result,
    write_pure_signal_reports, write_risk_response_curves,
};
use crate::output::structured_df::DEFAULT_RISK_FREE_RATE;

fn group_by_signal_vehicle(
    snapshots: Vec<TradeUnitSnapshot>,
) -> BTreeMap<(String, String), Vec<TradeUnitSnapshot>> {
    let mut grouped: BTreeMap<(String, String), Vec<TradeUnitSnapshot>> = BTreeMap::new();
    for snap in snapshots {
        grouped
            .entry((snap.signal_name.clone(), snap.vehicle_id.clone()))
            .or_default()
            .push(snap);
    }
    grouped
}

/// Handler for `cs evaluate`.
pub struct EvaluateCommand {
    args: EvaluateArgs,
    _global: GlobalArgs,
}

impl EvaluateCommand {
    pub fn new(args: EvaluateArgs, global: GlobalArgs) -> Self {
        Self {
            args,
            _global: global,
        }
    }
}

#[derive(Tabled)]
struct EvaluateRow {
    #[tabled(rename = "Vehicle")]
    vehicle: String,
    #[tabled(rename = "N")]
    total: usize,
    #[tabled(rename = "Clean")]
    clean: usize,
    #[tabled(rename = "Fill%")]
    fill_pct: String,
    #[tabled(rename = "Mean%")]
    mean_pct: String,
    #[tabled(rename = "Median%")]
    median_pct: String,
    #[tabled(rename = "Win%")]
    win_pct: String,
    #[tabled(rename = "MeanWin%")]
    mean_win_pct: String,
    #[tabled(rename = "MeanLoss%")]
    mean_loss_pct: String,
    #[tabled(rename = "Payoff")]
    payoff_ratio: String,
    #[tabled(rename = "SR(tr)")]
    sharpe: String,
    #[tabled(rename = "t(cl)")]
    t_cluster: String,
    #[tabled(rename = "PSR")]
    psr: String,
    #[tabled(rename = "Mode")]
    mode: String,
    #[tabled(rename = "BE hs%")]
    be_hs: String,
}

#[async_trait]
impl CommandHandler for EvaluateCommand {
    async fn execute(&self) -> Result<()> {
        ensure!(
            self.args.min_capital_floor.is_finite() && self.args.min_capital_floor > 0.0,
            "--min-capital-floor must be finite and > 0, got {}",
            self.args.min_capital_floor
        );
        if let Some(ref out) = self.args.output {
            output::check_parent_dir(out, "--output")?;
            output::structured_df::validate_output_extension(out, "--output")?;
        }

        let drop_counts = self
            .args
            .drops
            .as_deref()
            .map(read_matrix_drop_counts)
            .transpose()?;

        let snapshots = read_matrix_snapshots(
            &self.args.matrix,
            self.args.daily_marks.as_deref(),
            self.args.vehicles.as_deref(),
        )?;
        let grouped = group_by_signal_vehicle(snapshots);
        ensure!(
            !grouped.is_empty(),
            "no matching trades found in matrix file"
        );

        let min_floor = Decimal::try_from(self.args.min_capital_floor).with_context(|| {
            format!(
                "cannot convert --min-capital-floor={} to Decimal",
                self.args.min_capital_floor
            )
        })?;
        let cfg = PureSignalConfig {
            min_capital_floor: min_floor,
            include_hedge_pnl: !self.args.option_only,
            trial_count: grouped.len().max(1),
            ..PureSignalConfig::default()
        };
        cfg.validate().map_err(anyhow::Error::msg)?;

        let evaluator = PureSignalEvaluator;
        let snapshot_groups: Vec<Vec<TradeUnitSnapshot>> = grouped.into_values().collect();
        let reports = evaluator
            .evaluate_group_with_dsr(&snapshot_groups, &cfg)
            .map_err(anyhow::Error::msg)?;
        if let Some(ref drops) = drop_counts {
            let unique_signals: std::collections::BTreeSet<&str> =
                reports.iter().map(|r| r.signal_name.as_str()).collect();
            ensure!(
                unique_signals.len() <= 1,
                "--drops cannot be attributed per signal when evaluating multiple signals ({} found); \
                 MatrixDropRow has no signal_name column",
                unique_signals.len()
            );
            if !drops.is_empty() && !reports.is_empty() {
                let matched = reports
                    .iter()
                    .filter(|r| drops.contains_key(&r.vehicle_id))
                    .count();
                if matched == 0 {
                    tracing::warn!(
                        "--drops file ({} vehicle_id entries) matched 0 of {} evaluated vehicles",
                        drops.len(),
                        reports.len()
                    );
                }
            }
        }
        let mut rows = Vec::with_capacity(reports.len());
        for rep in &reports {
            let dist = rep.min_capital_dist.as_ref();
            let fill_pct = drop_counts.as_ref().and_then(|drops| {
                let dropped = *drops.get(&rep.vehicle_id).unwrap_or(&0);
                let opportunities = rep.hygiene_audit.total_trades + dropped;
                (opportunities > 0)
                    .then(|| 100.0 * rep.hygiene_audit.total_trades as f64 / opportunities as f64)
            });
            rows.push(EvaluateRow {
                vehicle: rep.vehicle_id.clone(),
                total: rep.hygiene_audit.total_trades,
                clean: rep.hygiene_audit.clean_trades,
                fill_pct: output::or_na(fill_pct, 1, "%"),
                mean_pct: output::or_na(dist.map(|d| d.mean * 100.0), 2, "%"),
                median_pct: output::or_na(dist.map(|d| d.median * 100.0), 2, "%"),
                win_pct: output::or_na(dist.map(|d| d.win_rate * 100.0), 1, "%"),
                mean_win_pct: output::or_na(
                    dist.and_then(|d| d.mean_win).map(|v| v * 100.0),
                    2,
                    "%",
                ),
                mean_loss_pct: output::or_na(
                    dist.and_then(|d| d.mean_loss).map(|v| v * 100.0),
                    2,
                    "%",
                ),
                payoff_ratio: output::or_na(dist.and_then(|d| d.payoff_ratio), 2, ""),
                sharpe: output::or_na(dist.and_then(|d| d.per_trade_sharpe), 2, ""),
                t_cluster: output::or_na(rep.inference.date_clustered_t_stat, 2, ""),
                psr: output::or_na(rep.inference.psr_vs_zero, 2, ""),
                mode: rep
                    .calendar_book
                    .as_ref()
                    .map_or("n/a", |c| c.series_mode.as_str())
                    .to_string(),
                be_hs: output::or_na(rep.breakeven_half_spread_pct.map(|v| v * 100.0), 2, "%"),
            });
        }

        println!("{}", style("Stage 1 Pure Signal Report:").bold().green());
        println!("{}", Table::new(rows));

        if self.args.cost_ladder {
            println!();
            println!("{}", style("Cost Sensitivity Ladder:").bold());
            for rep in &reports {
                println!("  {}", style(&rep.vehicle_id).cyan());
                for o in &rep.cost_stress_outcomes {
                    println!(
                        "    {:20} n={:<4} mean={} sr={}",
                        o.spec.label,
                        o.n_clean,
                        output::or_na(o.mean_min_capital_return.map(|v| v * 100.0), 2, "%"),
                        output::or_na(o.per_trade_sharpe, 2, ""),
                    );
                }
            }
        }

        if let Some(ref out) = self.args.output {
            write_pure_signal_reports(&reports, out, drop_counts.as_ref())?;
            println!("  Saved Stage 1 report to {}", style(out.display()).cyan());
        }
        Ok(())
    }
}

/// Handler for `cs risk-sweep`.
pub struct RiskSweepCommand {
    args: RiskSweepArgs,
    _global: GlobalArgs,
}

impl RiskSweepCommand {
    pub fn new(args: RiskSweepArgs, global: GlobalArgs) -> Self {
        Self {
            args,
            _global: global,
        }
    }
}

#[derive(Tabled)]
struct RiskSweepRow {
    #[tabled(rename = "Vehicle")]
    vehicle: String,
    #[tabled(rename = "Target")]
    target: String,
    #[tabled(rename = "Equity")]
    equity: String,
    #[tabled(rename = "Ret%")]
    ret_pct: String,
    #[tabled(rename = "AnnVol%")]
    ann_vol: String,
    #[tabled(rename = "Sharpe")]
    sharpe: String,
    #[tabled(rename = "MaxDD%")]
    max_dd: String,
    #[tabled(rename = "SkipLot%")]
    skip_lot: String,
    #[tabled(rename = "MVE90")]
    mve90: String,
}

#[async_trait]
impl CommandHandler for RiskSweepCommand {
    async fn execute(&self) -> Result<()> {
        if let Some(ref out) = self.args.output {
            output::check_parent_dir(out, "--output")?;
            output::structured_df::validate_output_extension(out, "--output")?;
        }
        let policies = self.args.parse_target_grid()?;
        let equities = self.args.parse_equity_grid()?;
        let risk_measure: UnitRiskMeasure = self.args.risk_measure.into();

        let snapshots = read_matrix_snapshots(
            &self.args.matrix,
            self.args.daily_marks.as_deref(),
            self.args.vehicles.as_deref(),
        )?;
        let grouped = group_by_signal_vehicle(snapshots);
        ensure!(
            !grouped.is_empty(),
            "no matching trades found in matrix file"
        );

        let sim = RiskTargetSimulator::default();
        let mut curves = Vec::with_capacity(grouped.len());
        let mut rows = Vec::new();

        for ((_sig, _veh), snaps) in grouped {
            let base_cfg = RiskTargetConfig {
                policy: policies[0].clone(),
                unit_risk_measure: risk_measure,
                entry_ordering: EntryOrdering::EqualSharePreAllocate,
                min_capital_floor: Decimal::from(50),
                include_hedge_pnl: !self.args.option_only,
                risk_free_rate: DEFAULT_RISK_FREE_RATE,
                cost_stress: None,
                hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
                hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
            };
            let curve = sim
                .simulate_curve(&snaps, &policies, &equities, &base_cfg)
                .map_err(anyhow::Error::msg)?;
            for p in &curve.points {
                let mve = curve
                    .min_viable_equity_90pct
                    .iter()
                    .find(|(t, _)| (*t - p.target_risk).abs() <= 1e-12)
                    .and_then(|(_, eq)| eq.and_then(|v| v.to_f64()));
                rows.push(RiskSweepRow {
                    vehicle: curve.vehicle_id.clone(),
                    target: format!("{:.3}", p.target_risk),
                    equity: format!("${:.0}", p.initial_equity.to_f64().unwrap_or(0.0)),
                    ret_pct: format!("{:.2}%", p.total_return_pct),
                    ann_vol: output::or_na(p.realized_ann_vol.map(|v| v * 100.0), 2, "%"),
                    sharpe: output::or_na(p.ann_sharpe, 2, ""),
                    max_dd: format!("{:.2}%", p.max_drawdown_pct),
                    skip_lot: format!("{:.1}%", p.skip_rate_min_lot_pct),
                    mve90: output::or_na(mve, 0, ""),
                });
            }
            curves.push(curve);
        }

        println!("{}", style("Stage 2 Risk-Response Sweep:").bold().green());
        println!("{}", Table::new(rows));

        if let Some(ref out) = self.args.output {
            write_risk_response_curves(&curves, out)?;
            println!("  Saved Stage 2 sweep to {}", style(out.display()).cyan());
        }
        Ok(())
    }
}

/// Handler for `cs allocate`.
pub struct AllocateCommand {
    args: AllocateArgs,
    _global: GlobalArgs,
}

impl AllocateCommand {
    pub fn new(args: AllocateArgs, global: GlobalArgs) -> Self {
        Self {
            args,
            _global: global,
        }
    }
}

#[derive(Tabled)]
struct SleeveAllocationRow {
    #[tabled(rename = "Sleeve")]
    sleeve: String,
    #[tabled(rename = "Qual")]
    qualified: bool,
    #[tabled(rename = "Weight%")]
    weight_pct: String,
    #[tabled(rename = "RC%")]
    rc_pct: String,
    #[tabled(rename = "P&L")]
    pnl: String,
    #[tabled(rename = "Exec")]
    executed: usize,
    #[tabled(rename = "SkipLot")]
    skip_lot: usize,
    #[tabled(rename = "SkipBPR")]
    skip_bpr: usize,
}

#[async_trait]
impl CommandHandler for AllocateCommand {
    async fn execute(&self) -> Result<()> {
        ensure!(
            self.args.target_vol.is_finite() && self.args.target_vol > 0.0,
            "--target-vol must be finite and > 0, got {}",
            self.args.target_vol
        );
        ensure!(
            self.args.equity.is_finite() && self.args.equity > 0.0,
            "--equity must be finite and > 0, got {}",
            self.args.equity
        );
        if let Some(ref out) = self.args.output {
            output::check_parent_dir(out, "--output")?;
            output::structured_df::validate_output_extension(out, "--output")?;
        }

        let snapshots = read_matrix_snapshots(
            &self.args.matrix,
            self.args.daily_marks.as_deref(),
            self.args.vehicles.as_deref(),
        )?;
        let grouped = group_by_signal_vehicle(snapshots);
        ensure!(
            !grouped.is_empty(),
            "no matching trades found in matrix file"
        );

        let unique_signals: std::collections::BTreeSet<&str> =
            grouped.keys().map(|(s, _)| s.as_str()).collect();
        let multi_signal = unique_signals.len() > 1;
        let sleeves: Vec<SleeveInput> = grouped
            .into_iter()
            .map(|((sig, veh), snaps)| {
                let sleeve_id = if multi_signal {
                    format!("{sig}:{veh}")
                } else {
                    veh.clone()
                };
                Ok(SleeveInput {
                    spec: SleeveSpec::new(sleeve_id, sig, veh).map_err(anyhow::Error::msg)?,
                    snapshots: snaps,
                })
            })
            .collect::<Result<Vec<_>>>()?;

        let initial_equity = Decimal::try_from(self.args.equity)
            .with_context(|| format!("cannot convert --equity={} to Decimal", self.args.equity))?;
        let include_hedge = !self.args.option_only;
        let cfg = PortfolioAllocatorConfig {
            policy: self.args.policy.into(),
            rebalance_cadence: self.args.rebalance.into(),
            target_ann_vol: self.args.target_vol,
            screening: SleeveScreeningConfig {
                diagnostic_pass_all: self.args.diagnostic_all,
                ..SleeveScreeningConfig::default()
            },
            pure_signal_config: PureSignalConfig {
                include_hedge_pnl: include_hedge,
                trial_count: sleeves.len().max(1),
                ..PureSignalConfig::default()
            },
            include_hedge_pnl: include_hedge,
            risk_free_rate: DEFAULT_RISK_FREE_RATE,
            ..PortfolioAllocatorConfig::default()
        };

        let result = PortfolioAllocator
            .allocate(&sleeves, initial_equity, &cfg)
            .map_err(anyhow::Error::msg)?;
        let rep = &result.report;
        let rm = &result.realized_metrics;

        println!(
            "{}",
            style("Stage 3 Portfolio Allocation Report:").bold().green()
        );
        if rep.is_in_sample_only {
            println!(
                "  {}",
                style("WARNING: IN-SAMPLE ONLY (not out-of-sample)")
                    .bold()
                    .yellow()
            );
        }
        println!(
            "  Equity: ${:.2} -> ${:.2} ({:.2}%) | AnnVol: {} | Sharpe: {} | MaxDD: {:.2}%",
            rep.initial_equity.to_f64().unwrap_or(0.0),
            rep.final_equity.to_f64().unwrap_or(0.0),
            rm.total_return_pct,
            output::or_na(rm.ann_vol.map(|v| v * 100.0), 2, "%"),
            output::or_na(rm.ann_sharpe, 2, ""),
            rm.max_drawdown_pct,
        );
        println!(
            "  SeriesMode: {} | Cash Weight: {:.1}% | Peak BPR Util: {:.1}%",
            rep.series_mode.as_str(),
            rep.cash_weight * 100.0,
            rm.peak_bpr_util_pct,
        );
        for w in &rep.warnings {
            println!("  {} {}", style("!").yellow(), w);
        }

        let rows: Vec<SleeveAllocationRow> = rep
            .screening_outcomes
            .iter()
            .map(|s| {
                let w = rep
                    .weights
                    .iter()
                    .find(|x| x.sleeve_id == s.sleeve.sleeve_id);
                let a = rep
                    .attributions
                    .iter()
                    .find(|x| x.sleeve_id == s.sleeve.sleeve_id);
                SleeveAllocationRow {
                    sleeve: s.sleeve.sleeve_id.clone(),
                    qualified: s.qualified,
                    weight_pct: format!("{:.1}%", w.map_or(0.0, |x| x.weight * 100.0)),
                    rc_pct: output::or_na(w.and_then(|x| x.risk_contribution_pct), 1, "%"),
                    pnl: format!(
                        "${:.2}",
                        a.map_or(0.0, |x| x.realized_pnl.to_f64().unwrap_or(0.0))
                    ),
                    executed: a.map_or(0, |x| x.trades_executed),
                    skip_lot: a.map_or(0, |x| x.trades_skipped_min_lot),
                    skip_bpr: a.map_or(0, |x| x.trades_skipped_bpr),
                }
            })
            .collect();
        println!("{}", Table::new(rows));

        if let Some(ref out) = self.args.output {
            write_portfolio_allocation_result(&result, out)?;
            println!(
                "  Saved Stage 3 allocation report to {}",
                style(out.display()).cyan()
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, NaiveDate, TimeZone, Utc};
    use cs_backtest::MatrixBacktestResult;
    use cs_domain::position::DailyMarkSnapshot;
    use cs_domain::{
        CallPut, EarningsTime, LegSources, MarginConfig, ReturnBasis, Strike, StructureKind,
        StructuredTradeResult, SurfaceFeatureSnapshot, TradeDirection, TradingCalendar,
    };
    use polars::prelude::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("cs_inv_cli_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_structured(
        vehicle: &str,
        symbol: &str,
        entry_date: NaiveDate,
        exit_date: NaiveDate,
        gross_pnl: Decimal,
        cap: Decimal,
    ) -> StructuredTradeResult {
        let entry_time = Utc
            .with_ymd_and_hms(
                entry_date.year(),
                entry_date.month(),
                entry_date.day(),
                15,
                0,
                0,
            )
            .unwrap();
        let exit_time = Utc
            .with_ymd_and_hms(
                exit_date.year(),
                exit_date.month(),
                exit_date.day(),
                19,
                55,
                0,
            )
            .unwrap();
        let costs = Decimal::new(260, 2);
        let net = gross_pnl - costs;
        let marks = vec![
            DailyMarkSnapshot {
                date: entry_date,
                spot: 150.0,
                option_mark_value: Decimal::from(-800),
                hedge_cum_pnl: Decimal::ZERO,
                daily_mtm_pnl: Decimal::ZERO,
                option_daily_mtm_pnl: Some(Decimal::ZERO),
                bpr_required: Some(cap),
            },
            DailyMarkSnapshot {
                date: exit_date,
                spot: 152.0,
                option_mark_value: Decimal::from(-800) + gross_pnl,
                hedge_cum_pnl: Decimal::ZERO,
                daily_mtm_pnl: net,
                option_daily_mtm_pnl: Some(net),
                bpr_required: Some(cap),
            },
        ];
        StructuredTradeResult {
            signal_name: "pre-earn".to_string(),
            vehicle_id: vehicle.to_string(),
            structure_kind: StructureKind::Straddle,
            direction: TradeDirection::Short,
            option_type: CallPut::Call,
            symbol: symbol.to_string(),
            earnings_date: Some(exit_date),
            earnings_time: Some(EarningsTime::AfterMarketClose),
            entry_time,
            exit_time,
            n_legs: 2,
            center_strike: Some(Strike::new(Decimal::from(150)).unwrap()),
            lower_strike: None,
            upper_strike: None,
            front_expiry: Some(exit_date + chrono::Duration::days(10)),
            back_expiry: None,
            wing_width_abs: None,
            wing_width_pct_spot: None,
            is_asymmetric_wings: false,
            surface_features: SurfaceFeatureSnapshot {
                atm_iv_front: Some(0.40),
                ..SurfaceFeatureSnapshot::default()
            },
            iv_entry: Some(0.40),
            iv_exit: Some(0.32),
            iv_change: Some(-0.08),
            spot_at_entry: 150.0,
            spot_at_exit: 152.0,
            spot_ret_pct: Some(1.33),
            is_0dte_exit: false,
            entry_net_cost: Decimal::from(-800),
            exit_net_cost: Decimal::from(-800) + gross_pnl,
            capital_required_val: Some(cap),
            theoretical_max_loss: None,
            has_static_arb_violation: false,
            entry_leg_sources: LegSources {
                print: 2,
                parity: 0,
                surface: 0,
                stale: 0,
            },
            exit_leg_sources: LegSources {
                print: 2,
                parity: 0,
                surface: 0,
                stale: 0,
            },
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            entry_surface_time: None,
            exit_surface_time: None,
            legs: Vec::new(),
            net_delta: Some(0.0),
            net_gamma: Some(-0.01),
            net_theta: Some(0.05),
            net_vega: Some(-0.10),
            front_vega: Some(-0.10),
            back_vega: None,
            weighted_vega: None,
            gamma_1pct_delta_drift: None,
            vega_pct_spot: None,
            theta_pct_spot: None,
            gross_pnl,
            trading_costs: costs,
            pnl: net,
            pnl_pct: net / cap * Decimal::from(100),
            ret_on_max_loss_pct: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            cost_summary: None,
            position_attribution: None,
            bpr_timeline: None,
            daily_marks: Some(marks),
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            degraded_enrichments: std::collections::BTreeSet::new(),
            success: true,
            failure_reason: None,
        }
    }

    #[tokio::test]
    async fn parquet_round_trip_and_investment_cli_commands_execute_end_to_end() {
        let dir = temp_dir("e2e");
        let matrix_pq = dir.join("matrix.parquet");
        let marks_pq = dir.join("daily_marks.parquet");

        let days: Vec<NaiveDate> = TradingCalendar::trading_days_between(
            NaiveDate::from_ymd_opt(2025, 1, 6).unwrap(),
            NaiveDate::from_ymd_opt(2025, 6, 20).unwrap(),
        )
        .collect();
        let mut results = Vec::new();
        for (i, chunk) in days.chunks(3).enumerate() {
            if chunk.len() < 2 {
                continue;
            }
            let pnl1 = if i % 4 == 0 {
                Decimal::from(-100)
            } else {
                Decimal::from(180 + (i as i64 % 5) * 15)
            };
            let pnl2 = if i % 3 == 0 {
                Decimal::from(-80)
            } else {
                Decimal::from(150 + ((i * 2) as i64 % 5) * 10)
            };
            results.push(make_structured(
                "straddle-short",
                "AAPL",
                chunk[0],
                chunk[chunk.len() - 1],
                pnl1,
                Decimal::from(2000),
            ));
            results.push(make_structured(
                "iron-butterfly-short",
                "MSFT",
                chunk[0],
                chunk[chunk.len() - 1],
                pnl2,
                Decimal::from(1500),
            ));
        }

        let matrix = MatrixBacktestResult {
            signal_name: "pre-earn".to_string(),
            vehicles: vec!["straddle-short".into(), "iron-butterfly-short".into()],
            results,
            dropped_events: Vec::new(),
            total_opportunities: 40,
            return_basis: ReturnBasis::CapitalRequired,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        };
        output::structured_df::save_matrix_result(&matrix, &matrix_pq).unwrap();
        output::structured_df::write_daily_marks_parquet(&matrix, &marks_pq).unwrap();

        // Verify Parquet read back preserves exact trade count, daily marks, and derived fields.
        let loaded = read_matrix_snapshots(&matrix_pq, Some(&marks_pq), None).unwrap();
        assert_eq!(loaded.len(), matrix.results.len());
        assert!(loaded
            .iter()
            .all(|s| s.daily_marks.as_ref().is_some_and(|m| m.len() == 2)));
        assert!(loaded.iter().all(|s| s.entry_initial_margin.is_some()));

        // 1. cs evaluate -> Parquet & sidecars (with --drops fill-rate verification)
        let drops_json = dir.join("drops.json");
        std::fs::write(
            &drops_json,
            serde_json::to_vec(&vec![
                serde_json::json!({
                    "vehicle_id": "straddle-short",
                    "symbol": "AAPL",
                    "earnings_date": "2025-01-15",
                    "earnings_time": "amc",
                    "reason": "no_expiry",
                    "details": null,
                    "phase": "entry"
                }),
                serde_json::json!({
                    "vehicle_id": "straddle-short",
                    "symbol": "TSLA",
                    "earnings_date": "2025-02-01",
                    "earnings_time": "amc",
                    "reason": "no_quote",
                    "details": null,
                    "phase": "entry"
                }),
            ])
            .unwrap(),
        )
        .unwrap();
        let eval_out = dir.join("eval.parquet");
        EvaluateCommand::new(
            EvaluateArgs {
                matrix: matrix_pq.clone(),
                daily_marks: Some(marks_pq.clone()),
                drops: Some(drops_json),
                vehicles: None,
                cost_ladder: true,
                min_capital_floor: 50.0,
                option_only: false,
                output: Some(eval_out.clone()),
            },
            GlobalArgs {
                data_dir: None,
                verbose: false,
                no_system_config: false,
            },
        )
        .execute()
        .await
        .unwrap();
        assert!(eval_out.exists());
        assert!(dir.join("eval_cost_ladder.parquet").exists());
        assert!(dir.join("eval_calendar_series.parquet").exists());
        let eval_df = ParquetReader::new(std::fs::File::open(&eval_out).unwrap())
            .finish()
            .unwrap();
        assert_eq!(eval_df.height(), 2);
        for col in [
            "win_n",
            "loss_n",
            "flat_n",
            "loss_rate",
            "mean_win",
            "mean_loss",
            "median_win",
            "median_loss",
            "payoff_ratio",
            "gain_to_pain",
            "pure_print_median_ret",
            "pure_print_win_n",
            "pure_print_loss_n",
            "pure_print_flat_n",
            "pure_print_win_rate",
            "pure_print_loss_rate",
            "pure_print_mean_win",
            "pure_print_mean_loss",
            "pure_print_median_win",
            "pure_print_median_loss",
            "pure_print_payoff_ratio",
            "pure_print_gain_to_pain",
            "dropped_n",
            "opportunities_n",
            "fill_rate_pct",
        ] {
            assert!(
                eval_df.column(col).is_ok(),
                "missing expected column '{col}' in eval.parquet"
            );
        }
        // Verify exact numeric values for win/loss partition, mean_loss sign, gain_to_pain, and fill rate
        let vid_col = eval_df.column("vehicle_id").unwrap().str().unwrap();
        let straddle_row = (0..eval_df.height())
            .find(|&i| vid_col.get(i) == Some("straddle-short"))
            .unwrap();
        let ib_row = (0..eval_df.height())
            .find(|&i| vid_col.get(i) == Some("iron-butterfly-short"))
            .unwrap();
        let total_col = eval_df.column("total_trades").unwrap().u64().unwrap();
        let clean_col = eval_df.column("clean_trades").unwrap().u64().unwrap();
        let dropped_col = eval_df.column("dropped_n").unwrap().u64().unwrap();
        let opps_col = eval_df.column("opportunities_n").unwrap().u64().unwrap();
        let fill_col = eval_df.column("fill_rate_pct").unwrap().f64().unwrap();
        let win_n_col = eval_df.column("win_n").unwrap().u64().unwrap();
        let loss_n_col = eval_df.column("loss_n").unwrap().u64().unwrap();
        let flat_n_col = eval_df.column("flat_n").unwrap().u64().unwrap();
        let mean_loss_col = eval_df.column("mean_loss").unwrap().f64().unwrap();
        let gtp_col = eval_df.column("gain_to_pain").unwrap().f64().unwrap();
        let pp_win_n_col = eval_df.column("pure_print_win_n").unwrap().u64().unwrap();
        let pp_gtp_col = eval_df
            .column("pure_print_gain_to_pain")
            .unwrap()
            .f64()
            .unwrap();

        let straddle_total = total_col.get(straddle_row).unwrap();
        assert_eq!(dropped_col.get(straddle_row), Some(2));
        assert_eq!(opps_col.get(straddle_row), Some(straddle_total + 2));
        let expected_fill = 100.0 * straddle_total as f64 / (straddle_total + 2) as f64;
        assert!((fill_col.get(straddle_row).unwrap() - expected_fill).abs() < 1e-12);
        assert_eq!(dropped_col.get(ib_row), Some(0));
        assert_eq!(fill_col.get(ib_row), Some(100.0));
        for row in [straddle_row, ib_row] {
            assert_eq!(
                win_n_col.get(row).unwrap()
                    + loss_n_col.get(row).unwrap()
                    + flat_n_col.get(row).unwrap(),
                clean_col.get(row).unwrap()
            );
            assert!(mean_loss_col.get(row).unwrap() < 0.0);
            assert!(gtp_col.get(row).unwrap() > 0.0);
            assert!(pp_win_n_col.get(row).unwrap() > 0);
            assert!(pp_gtp_col.get(row).unwrap() > 0.0);
        }

        // Verify Parquet branch of read_matrix_drop_counts
        let drops_pq = dir.join("drops.parquet");
        output::structured_df::save_matrix_drops(
            &[
                (
                    "straddle-short".to_string(),
                    cs_backtest::TradeGenerationError {
                        symbol: "AAPL".to_string(),
                        earnings_date: NaiveDate::from_ymd_opt(2025, 1, 15).unwrap(),
                        earnings_time: EarningsTime::AfterMarketClose,
                        reason: "no_expiry".to_string(),
                        details: None,
                        phase: "entry".to_string(),
                    },
                ),
                (
                    "straddle-short".to_string(),
                    cs_backtest::TradeGenerationError {
                        symbol: "MSFT".to_string(),
                        earnings_date: NaiveDate::from_ymd_opt(2025, 1, 16).unwrap(),
                        earnings_time: EarningsTime::AfterMarketClose,
                        reason: "no_quote".to_string(),
                        details: None,
                        phase: "entry".to_string(),
                    },
                ),
                (
                    "iron-butterfly-short".to_string(),
                    cs_backtest::TradeGenerationError {
                        symbol: "NVDA".to_string(),
                        earnings_date: NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
                        earnings_time: EarningsTime::AfterMarketClose,
                        reason: "no_quote".to_string(),
                        details: None,
                        phase: "entry".to_string(),
                    },
                ),
            ],
            &drops_pq,
        )
        .unwrap();
        let pq_counts = read_matrix_drop_counts(&drops_pq).unwrap();
        assert_eq!(pq_counts.get("straddle-short"), Some(&2));
        assert_eq!(pq_counts.get("iron-butterfly-short"), Some(&1));

        // Verify multi-signal --drops is rejected cleanly
        let mut multi_sig_results = matrix.results.clone();
        let mut second_sig = multi_sig_results[0].clone();
        second_sig.signal_name = "cross-earn".to_string();
        multi_sig_results.push(second_sig);
        let multi_pq = dir.join("multi_matrix.parquet");
        let multi_matrix = MatrixBacktestResult {
            signal_name: "mixed".to_string(),
            vehicles: matrix.vehicles.clone(),
            results: multi_sig_results,
            dropped_events: Vec::new(),
            total_opportunities: matrix.total_opportunities,
            return_basis: matrix.return_basis,
            margin_config: matrix.margin_config.clone(),
            hedge_capital_basis: matrix.hedge_capital_basis,
            hedge_margin_rate: matrix.hedge_margin_rate,
        };
        output::structured_df::save_matrix_result(&multi_matrix, &multi_pq).unwrap();
        let multi_res = EvaluateCommand::new(
            EvaluateArgs {
                matrix: multi_pq,
                daily_marks: None,
                drops: Some(drops_pq),
                vehicles: None,
                cost_ladder: false,
                min_capital_floor: 50.0,
                option_only: false,
                output: None,
            },
            GlobalArgs {
                data_dir: None,
                verbose: false,
                no_system_config: false,
            },
        )
        .execute()
        .await;
        assert!(
            multi_res.is_err(),
            "expected multi-signal --drops to fail cleanly"
        );

        // 2. cs risk-sweep -> Parquet
        let sweep_out = dir.join("sweep.parquet");
        RiskSweepCommand::new(
            RiskSweepArgs {
                matrix: matrix_pq.clone(),
                daily_marks: Some(marks_pq.clone()),
                vehicles: Some(vec!["straddle-short".into()]),
                policy: crate::args::investment::RiskSweepPolicyArg::FixedFractional,
                target_grid: "0.02,0.05".into(),
                equity_grid: "25000,100000".into(),
                risk_measure: crate::args::investment::RiskMeasureArg::MaxLoss,
                option_only: false,
                output: Some(sweep_out.clone()),
            },
            GlobalArgs {
                data_dir: None,
                verbose: false,
                no_system_config: false,
            },
        )
        .execute()
        .await
        .unwrap();
        let sweep_df = ParquetReader::new(std::fs::File::open(&sweep_out).unwrap())
            .finish()
            .unwrap();
        assert_eq!(sweep_df.height(), 4);

        // 3. cs allocate -> Parquet + 4 sidecars + JSON
        let alloc_out = dir.join("alloc.parquet");
        let alloc_json = dir.join("alloc.json");
        AllocateCommand::new(
            AllocateArgs {
                matrix: matrix_pq.clone(),
                daily_marks: Some(marks_pq.clone()),
                vehicles: None,
                policy: crate::args::investment::AllocationPolicyArg::Erc,
                target_vol: 0.15,
                equity: 500_000.0,
                rebalance: crate::args::investment::RebalanceArg::Quarterly,
                diagnostic_all: true,
                option_only: false,
                output: Some(alloc_out.clone()),
            },
            GlobalArgs {
                data_dir: None,
                verbose: false,
                no_system_config: false,
            },
        )
        .execute()
        .await
        .unwrap();
        for f in [
            "alloc.parquet",
            "alloc_sleeves.parquet",
            "alloc_correlations.parquet",
            "alloc_weights.parquet",
            "alloc_equity_curve.parquet",
        ] {
            assert!(dir.join(f).exists(), "missing output file {f}");
        }

        AllocateCommand::new(
            AllocateArgs {
                matrix: matrix_pq,
                daily_marks: Some(marks_pq),
                vehicles: None,
                policy: crate::args::investment::AllocationPolicyArg::Erc,
                target_vol: 0.15,
                equity: 500_000.0,
                rebalance: crate::args::investment::RebalanceArg::StaticDiagnostic,
                diagnostic_all: true,
                option_only: false,
                output: Some(alloc_json.clone()),
            },
            GlobalArgs {
                data_dir: None,
                verbose: false,
                no_system_config: false,
            },
        )
        .execute()
        .await
        .unwrap();
        let json_val: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&alloc_json).unwrap()).unwrap();
        assert_eq!(json_val["report"]["is_in_sample_only"], true);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn hedged_bpr_timeline_parquet_round_trip_matches_evaluate_results() {
        use cs_domain::{BprSnapshot, BprTimeline, HedgeAction, HedgePosition};

        let dir = temp_dir("hedged_equiv");
        let matrix_pq = dir.join("hedged.parquet");
        let marks_pq = dir.join("hedged_marks.parquet");

        let d0 = NaiveDate::from_ymd_opt(2025, 3, 3).unwrap();
        let d1 = NaiveDate::from_ymd_opt(2025, 3, 6).unwrap();
        let mut r = make_structured(
            "straddle-short",
            "AAPL",
            d0,
            d1,
            Decimal::from(240),
            Decimal::from(2000),
        );
        let mut hp = HedgePosition::new();
        hp.add_hedge(HedgeAction {
            timestamp: Utc.with_ymd_and_hms(2025, 3, 4, 16, 0, 0).unwrap(),
            shares: -20,
            spot_price: 150.0,
            delta_before: 0.2,
            delta_after: 0.0,
            cost: Decimal::new(20, 2),
        });
        r.hedge_position = Some(hp);
        r.hedge_pnl = Some(Decimal::from(60));
        r.total_pnl_with_hedge = Some(r.pnl + Decimal::from(60));
        // Non-trivial BPR timeline peak option_initial ($3,100 > capital_required_val $2,000).
        r.bpr_timeline = Some(BprTimeline::new(vec![
            BprSnapshot {
                ts: r.entry_time,
                option_initial: Decimal::from(2000),
                option_maint: Decimal::from(1500),
                hedge_initial: Decimal::ZERO,
                hedge_maint: Decimal::ZERO,
            },
            BprSnapshot {
                ts: Utc.with_ymd_and_hms(2025, 3, 5, 16, 0, 0).unwrap(),
                option_initial: Decimal::from(3100),
                option_maint: Decimal::from(2400),
                hedge_initial: Decimal::from(1550),
                hedge_maint: Decimal::from(1550),
            },
        ]));

        let results = vec![r];
        let matrix = MatrixBacktestResult {
            signal_name: "pre-earn".to_string(),
            vehicles: vec!["straddle-short".into()],
            results: results.clone(),
            dropped_events: Vec::new(),
            total_opportunities: 1,
            return_basis: ReturnBasis::CapitalRequired,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        };
        output::structured_df::save_matrix_result(&matrix, &matrix_pq).unwrap();
        output::structured_df::write_daily_marks_parquet(&matrix, &marks_pq).unwrap();

        let cfg = PureSignalConfig::default();
        let evaluator = PureSignalEvaluator;
        let direct = evaluator
            .evaluate_results(
                &results,
                HedgeCapitalBasis::PeakMargin,
                DEFAULT_HEDGE_MARGIN_RATE,
                DEFAULT_RISK_FREE_RATE,
                &cfg,
            )
            .unwrap();
        let loaded = read_matrix_snapshots(&matrix_pq, Some(&marks_pq), None).unwrap();
        let round_tripped = evaluator.evaluate_snapshots(&loaded, &cfg).unwrap();

        assert_eq!(
            direct.unit_economics[0].min_capital_floor,
            round_tripped.unit_economics[0].min_capital_floor
        );
        assert!(
            (direct.unit_economics[0].min_capital_return.unwrap()
                - round_tripped.unit_economics[0].min_capital_return.unwrap())
            .abs()
                < 1e-12
        );
        // Expected min_capital_floor = bpr_peak_option ($3,100) + hedge_capital (20 * 150 * 0.5 = $1,500) = $4,600.
        assert_eq!(
            round_tripped.unit_economics[0].min_capital_floor,
            Some(Decimal::from(4600))
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn invalid_cli_grids_missing_files_and_empty_vehicle_filter_fail_cleanly() {
        let dir = temp_dir("invalid_cli");
        let matrix_pq = dir.join("m.parquet");
        let d0 = NaiveDate::from_ymd_opt(2025, 3, 3).unwrap();
        let d1 = NaiveDate::from_ymd_opt(2025, 3, 6).unwrap();
        let matrix = MatrixBacktestResult {
            signal_name: "pre-earn".to_string(),
            vehicles: vec!["straddle-short".into()],
            results: vec![make_structured(
                "straddle-short",
                "AAPL",
                d0,
                d1,
                Decimal::from(200),
                Decimal::from(2000),
            )],
            dropped_events: Vec::new(),
            total_opportunities: 1,
            return_basis: ReturnBasis::CapitalRequired,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        };
        output::structured_df::save_matrix_result(&matrix, &matrix_pq).unwrap();

        let bad_ff = RiskSweepArgs {
            matrix: matrix_pq.clone(),
            daily_marks: None,
            vehicles: None,
            policy: crate::args::investment::RiskSweepPolicyArg::FixedFractional,
            target_grid: "1.5".into(),
            equity_grid: "100000".into(),
            risk_measure: crate::args::investment::RiskMeasureArg::MaxLoss,
            option_only: false,
            output: None,
        };
        assert!(bad_ff.parse_target_grid().is_err());

        let bad_nan = RiskSweepArgs {
            target_grid: "NaN".into(),
            ..bad_ff.clone()
        };
        assert!(bad_nan.parse_target_grid().is_err());

        let bad_bpr = RiskSweepArgs {
            policy: crate::args::investment::RiskSweepPolicyArg::BprCapped,
            target_grid: "1.2".into(),
            ..bad_ff
        };
        assert!(bad_bpr.parse_target_grid().is_err());

        // Missing file returns error.
        assert!(read_matrix_snapshots(&dir.join("does_not_exist.parquet"), None, None).is_err());

        // Empty vehicle filter returns error in EvaluateCommand.
        let empty_res = EvaluateCommand::new(
            EvaluateArgs {
                matrix: matrix_pq,
                daily_marks: None,
                drops: None,
                vehicles: Some(vec!["nonexistent-vehicle".into()]),
                cost_ladder: false,
                min_capital_floor: 50.0,
                option_only: false,
                output: None,
            },
            GlobalArgs {
                data_dir: None,
                verbose: false,
                no_system_config: false,
            },
        )
        .execute()
        .await;
        assert!(empty_res.is_err());

        let _ = std::fs::remove_dir_all(dir);
    }
}
