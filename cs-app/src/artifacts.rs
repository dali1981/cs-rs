//! Library facade for run artifacts, shared by `cs-cli` and `cs-python`.

use std::path::Path;

use anyhow::Result;
use cs_backtest::artifacts::{matrix_daily_marks_to_rows, matrix_drops_to_rows, matrix_to_rows};
use cs_backtest::{MatrixBacktestResult, PortfolioBacktestResult, TradeGenerationError};

pub use cs_data::artifacts::{
    read_matrix_drop_counts, read_matrix_snapshots, validate_output_extension,
    write_atm_iv_parquet, write_atomic, write_minute_aligned_iv_parquet,
    write_portfolio_allocation_result, write_pure_signal_reports, write_risk_response_curves,
    ArtifactError,
};
use cs_data::artifacts::{
    write_daily_mark_rows, write_matrix_drop_rows, write_matrix_rows,
    write_portfolio_backtest_result, PortfolioBacktestArtifact,
};

/// Write a portfolio run to `.json`, or `.parquet` plus sidecars.
pub fn save_portfolio_backtest_result(
    result: &PortfolioBacktestResult,
    run_config: &serde_json::Value,
    output_path: &Path,
) -> Result<()> {
    let dropped_events = matrix_drops_to_rows(&result.dropped_events);
    let artifact = PortfolioBacktestArtifact {
        run_config,
        initial_equity: result.initial_equity,
        final_equity: result.final_equity,
        series_mode: result.series_mode,
        total_opportunities: result.total_opportunities,
        realized_metrics: &result.realized_metrics,
        summary: result.summary.as_ref(),
        attributions: &result.attributions,
        equity_curve: &result.equity_curve,
        sized_trades: &result.sized_trades,
        decisions: &result.decisions,
        unresolved_exits: &result.unresolved_exits,
        rebalance_history: &result.rebalance_history,
        dropped_events: &dropped_events,
    };
    Ok(write_portfolio_backtest_result(&artifact, output_path)?)
}

/// Write tidy matrix results to `.parquet` or `.json`.
pub fn save_matrix_result(result: &MatrixBacktestResult, output_path: &Path) -> Result<()> {
    validate_output_extension(output_path, "--output")?;
    Ok(write_matrix_rows(&matrix_to_rows(result)?, output_path)?)
}

/// Write dropped `(vehicle_id, TradeGenerationError)` entries to `.json` or `.parquet`.
pub fn save_matrix_drops(
    drops: &[(String, TradeGenerationError)],
    output_path: &Path,
) -> Result<()> {
    Ok(write_matrix_drop_rows(
        &matrix_drops_to_rows(drops),
        output_path,
    )?)
}

/// Write the tidy daily MTM sidecar for all results containing `daily_marks`.
pub fn write_daily_marks(result: &MatrixBacktestResult, output_path: &Path) -> Result<()> {
    validate_output_extension(output_path, "--daily-marks-output")?;
    Ok(write_daily_mark_rows(
        &matrix_daily_marks_to_rows(result)?,
        output_path,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone, Utc};
    use cs_backtest::TradeGenerationError;
    use cs_domain::artifacts::{MatrixDropRow, StructuredMatrixRow};
    use cs_domain::{
        CallPut, DailyAttribution, EarningsTime, HedgeAction, HedgeCapitalBasis, HedgePosition,
        LegSources, MarginConfig, PositionAttribution, ReturnBasis, Strike, StructureKind,
        SurfaceFeatureSnapshot, DEFAULT_HEDGE_MARGIN_RATE,
    };
    use cs_domain::{PerContract, PerShare};
    use cs_domain::{PricingConditionTag, StructuredTradeResult, TradeDirection};
    use polars::prelude::*;
    use rust_decimal::Decimal;
    use std::path::Path;

    const EXPECTED_COLUMNS: &[&str] = &[
        "schema_version",
        "trade_id",
        "signal_name",
        "vehicle_id",
        "structure_kind",
        "direction",
        "option_type",
        "symbol",
        "earnings_date",
        "earnings_time",
        "entry_time",
        "exit_time",
        "n_legs",
        "center_strike",
        "lower_strike",
        "upper_strike",
        "front_expiry",
        "back_expiry",
        "wing_width_abs",
        "wing_width_pct_spot",
        "is_asymmetric_wings",
        "spot_entry",
        "spot_exit",
        "spot_ret_pct",
        "dte_front",
        "dte_back",
        "days_to_earnings",
        "atm_iv_front",
        "atm_iv_back",
        "iv_term_ratio",
        "iv_term_diff",
        "skew_25d_front",
        "butterfly_25d_front",
        "surface_point_count",
        "iv_entry",
        "iv_exit",
        "iv_change",
        "net_delta",
        "net_gamma",
        "net_theta",
        "net_vega",
        "front_vega",
        "back_vega",
        "weighted_vega",
        "gamma_1pct_delta_drift",
        "vega_pct_spot",
        "theta_pct_spot",
        "entry_net_cost",
        "exit_net_cost",
        "capital_required",
        "bpr_peak_option",
        "hedge_capital",
        "min_capital_floor",
        "entry_initial_margin",
        "notional_100x",
        "expected_move_100x",
        "hold_trading_days",
        "ex_ante_stress_loss",
        "gross_leg_premium_entry",
        "gross_leg_premium_exit",
        "theoretical_max_loss",
        "has_static_arb_violation",
        "entry_static_arb_violation",
        "is_0dte_exit",
        "entry_print_legs",
        "entry_parity_legs",
        "entry_surface_legs",
        "entry_stale_legs",
        "exit_print_legs",
        "exit_parity_legs",
        "exit_surface_legs",
        "exit_stale_legs",
        "all_entry_print",
        "all_exit_print",
        "all_print",
        "any_surface",
        "entry_pricing_conditions",
        "exit_pricing_conditions",
        "gross_pnl",
        "trading_costs",
        "option_pnl",
        "hedge_pnl",
        "total_pnl",
        "option_ret_on_capital_pct",
        "ret_on_capital_pct",
        "ret_on_max_loss_pct",
        "rehedge_count",
        "realized_vol",
        "delta_pnl",
        "gamma_pnl",
        "theta_pnl",
        "vega_pnl",
        "unexplained_pnl",
        "has_daily_attr",
        "degraded_enrichments",
        "success",
    ];

    fn sample_structured_result(with_daily_attr: bool) -> StructuredTradeResult {
        let front = NaiveDate::from_ymd_opt(2025, 8, 15).unwrap();
        let mut hedge = HedgePosition::new();
        hedge.add_hedge(HedgeAction {
            timestamp: Utc.with_ymd_and_hms(2025, 8, 5, 16, 0, 0).unwrap(),
            shares: -10,
            spot_price: 200.0,
            delta_before: 0.1,
            delta_after: 0.0,
            cost: Decimal::new(10, 2),
        });
        let position_attribution = if with_daily_attr {
            Some(PositionAttribution {
                daily: vec![DailyAttribution {
                    date: NaiveDate::from_ymd_opt(2025, 8, 5).unwrap(),
                    spot_open: 200.0,
                    spot_close: 202.0,
                    spot_change: 2.0,
                    iv_open: 0.40,
                    iv_close: 0.35,
                    iv_change: -0.05,
                    option_delta: 10.1,
                    option_gamma: -1.0,
                    hedge_shares: -10,
                    net_delta: 0.1,
                    gross_delta_pnl: 20.0,
                    hedge_delta_pnl: -20.0,
                    net_delta_pnl: 0.0,
                    gamma_pnl: 12.0,
                    theta_pnl: -5.0,
                    vega_pnl: -8.0,
                }],
                total_gross_delta_pnl: Decimal::from(20),
                total_hedge_delta_pnl: Decimal::from(-20),
                total_net_delta_pnl: Decimal::from(1),
                total_gamma_pnl: Decimal::from(12),
                total_theta_pnl: Decimal::from(-5),
                total_vega_pnl: Decimal::from(-8),
                total_unexplained: Decimal::from(3),
                hedge_efficiency: 100.0,
                missing_days: 0,
            })
        } else {
            None
        };

        StructuredTradeResult {
            signal_name: "pre-earnings-7-2".to_string(),
            vehicle_id: if with_daily_attr {
                "iron-butterfly-short".to_string()
            } else {
                "calendar-call".to_string()
            },
            structure_kind: if with_daily_attr {
                StructureKind::IronButterfly
            } else {
                StructureKind::Calendar
            },
            direction: if with_daily_attr {
                TradeDirection::Short
            } else {
                TradeDirection::Long
            },
            option_type: CallPut::Call,
            symbol: "AAPL".to_string(),
            earnings_date: Some(NaiveDate::from_ymd_opt(2025, 8, 7).unwrap()),
            earnings_time: Some(EarningsTime::AfterMarketClose),
            entry_time: Utc.with_ymd_and_hms(2025, 7, 30, 14, 30, 0).unwrap(),
            exit_time: Utc.with_ymd_and_hms(2025, 8, 5, 19, 55, 0).unwrap(),
            n_legs: if with_daily_attr { 4 } else { 2 },
            center_strike: Some(Strike::new(Decimal::from(200)).unwrap()),
            lower_strike: with_daily_attr.then(|| Strike::new(Decimal::from(190)).unwrap()),
            upper_strike: with_daily_attr.then(|| Strike::new(Decimal::from(210)).unwrap()),
            front_expiry: Some(front),
            back_expiry: (!with_daily_attr).then(|| NaiveDate::from_ymd_opt(2025, 9, 19).unwrap()),
            wing_width_abs: with_daily_attr
                .then(|| Decimal::from(10))
                .map(PerShare::new),
            wing_width_pct_spot: with_daily_attr.then_some(5.0),
            is_asymmetric_wings: false,
            surface_features: SurfaceFeatureSnapshot {
                atm_iv_front: Some(0.42),
                atm_iv_back: (!with_daily_attr).then_some(0.30),
                iv_term_ratio: (!with_daily_attr).then_some(1.4),
                iv_term_diff: (!with_daily_attr).then_some(0.12),
                skew_25d_front: Some(0.06),
                butterfly_25d_front: Some(0.02),
                surface_point_count: 42,
                dte_front: Some(16),
                dte_back: (!with_daily_attr).then_some(51),
                days_to_earnings: Some(8),
            },
            iv_entry: Some(0.42),
            iv_exit: Some(0.36),
            iv_change: Some(-0.06),
            spot_at_entry: 200.0,
            spot_at_exit: 204.0,
            spot_ret_pct: Some(2.0),
            is_0dte_exit: false,
            entry_net_cost: if with_daily_attr {
                PerContract::new(Decimal::from(-600))
            } else {
                PerContract::new(Decimal::from(300))
            },
            exit_net_cost: if with_daily_attr {
                PerContract::new(Decimal::from(-450))
            } else {
                PerContract::new(Decimal::from(360))
            },
            capital_required_val: Some(PerContract::new(Decimal::from(400))),
            theoretical_max_loss: with_daily_attr
                .then(|| Decimal::from(400))
                .map(PerContract::new),
            has_static_arb_violation: false,
            entry_leg_sources: if with_daily_attr {
                LegSources {
                    print: 4,
                    parity: 0,
                    surface: 0,
                    stale: 0,
                }
            } else {
                LegSources {
                    print: 1,
                    parity: 0,
                    surface: 1,
                    stale: 0,
                }
            },
            exit_leg_sources: if with_daily_attr {
                LegSources {
                    print: 4,
                    parity: 0,
                    surface: 0,
                    stale: 0,
                }
            } else {
                LegSources {
                    print: 0,
                    parity: 1,
                    surface: 0,
                    stale: 1,
                }
            },
            entry_pricing_conditions: if with_daily_attr {
                Vec::new()
            } else {
                vec![
                    PricingConditionTag::OppositeTypeIvFallback,
                    PricingConditionTag::CalendarStaticArbDetected,
                ]
            },
            exit_pricing_conditions: if with_daily_attr {
                Vec::new()
            } else {
                vec![
                    PricingConditionTag::DeepItmIntrinsic,
                    PricingConditionTag::PutCallParityPrice,
                ]
            },
            entry_surface_time: None,
            exit_surface_time: None,
            legs: Vec::new(),
            net_delta: Some(0.02),
            net_gamma: Some(-0.01),
            net_theta: Some(0.05),
            net_vega: Some(-0.12),
            front_vega: Some(-0.12),
            back_vega: (!with_daily_attr).then_some(0.20),
            weighted_vega: (!with_daily_attr).then_some(0.04),
            gamma_1pct_delta_drift: Some(0.02),
            vega_pct_spot: Some(-0.06),
            theta_pct_spot: Some(0.025),
            gross_pnl: PerContract::new(Decimal::from(150)),
            trading_costs: PerContract::new(Decimal::from(10)),
            pnl: PerContract::new(Decimal::from(140)),
            pnl_pct: Decimal::from(35),
            ret_on_max_loss_pct: with_daily_attr.then(|| Decimal::from(35)),
            hedge_position: with_daily_attr.then_some(hedge),
            hedge_pnl: with_daily_attr
                .then(|| Decimal::from(20))
                .map(PerContract::new),
            total_pnl_with_hedge: with_daily_attr
                .then(|| Decimal::from(160))
                .map(PerContract::new),
            cost_summary: None,
            position_attribution,
            bpr_timeline: None,
            daily_marks: None,
            delta_pnl: Some(PerContract::new(Decimal::from(99))),
            gamma_pnl: Some(PerContract::new(Decimal::from(88))),
            theta_pnl: Some(PerContract::new(Decimal::from(77))),
            vega_pnl: Some(PerContract::new(Decimal::from(66))),
            unexplained_pnl: Some(PerContract::new(Decimal::from(55))),
            degraded_enrichments: std::collections::BTreeSet::new(),
            success: true,
        }
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("cs_matrix_{}_{name}", std::process::id()))
    }

    #[test]
    fn parquet_and_json_round_trip_preserve_schema_nulls_and_units() {
        let matrix = MatrixBacktestResult {
            signal_name: "pre-earnings-7-2".to_string(),
            vehicles: vec!["iron-butterfly-short".into(), "calendar-call".into()],
            results: vec![
                sample_structured_result(true),
                sample_structured_result(false),
            ],
            dropped_events: vec![(
                "vertical-put-long".into(),
                TradeGenerationError {
                    symbol: "MSFT".into(),
                    earnings_date: NaiveDate::from_ymd_opt(2025, 7, 30).unwrap(),
                    earnings_time: EarningsTime::AfterMarketClose,
                    reason: "SELECTION_FAILED".into(),
                    details: Some("collapsed strikes".into()),
                    phase: "selection".into(),
                },
            )],
            total_opportunities: 4,
            return_basis: ReturnBasis::CapitalRequired,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        };

        let pq_path = temp_path("roundtrip.parquet");
        save_matrix_result(&matrix, &pq_path).expect("write parquet");
        let file = std::fs::File::open(&pq_path).unwrap();
        let df = ParquetReader::new(file).finish().expect("read parquet");

        assert_eq!(df.height(), 2);
        let cols: Vec<&str> = df.get_column_names();
        assert_eq!(cols, EXPECTED_COLUMNS);

        // Percentage points preserved (5.0 = 5%), null preserved on calendar row.
        let wing_pct = df.column("wing_width_pct_spot").unwrap().f64().unwrap();
        assert_eq!(wing_pct.get(0), Some(5.0));
        assert_eq!(wing_pct.get(1), None);

        // Daily attribution preferred when has_daily_attr == true; single-step otherwise.
        let has_daily = df.column("has_daily_attr").unwrap().bool().unwrap();
        assert_eq!(has_daily.get(0), Some(true));
        assert_eq!(has_daily.get(1), Some(false));
        let delta_pnl = df.column("delta_pnl").unwrap().f64().unwrap();
        assert_eq!(delta_pnl.get(0), Some(1.0));
        assert_eq!(delta_pnl.get(1), Some(99.0));

        // Hedged total_pnl, option-only return on capital, and hedge-capital-aware return on capital.
        // Row 0 has hedge action: -10 shares @ $200 => notional $2,000, PeakMargin @ 50% = $1,000.
        // Option capital = $400 => total capital = $1,400.
        let option_pnl = df.column("option_pnl").unwrap().f64().unwrap();
        let total_pnl = df.column("total_pnl").unwrap().f64().unwrap();
        let opt_roc = df
            .column("option_ret_on_capital_pct")
            .unwrap()
            .f64()
            .unwrap();
        let roc = df.column("ret_on_capital_pct").unwrap().f64().unwrap();
        assert_eq!(option_pnl.get(0), Some(140.0));
        assert_eq!(total_pnl.get(0), Some(160.0));
        assert_eq!(opt_roc.get(0), Some(35.0)); // 140 / 400 * 100
        let expected_hedged_roc = 160.0 / 1400.0 * 100.0;
        assert!((roc.get(0).unwrap() - expected_hedged_roc).abs() < 1e-9);
        assert_eq!(total_pnl.get(1), Some(140.0));
        assert_eq!(opt_roc.get(1), Some(35.0)); // 140 / 400 * 100
        assert_eq!(roc.get(1), Some(35.0)); // 140 / 400 * 100

        // Print/parity/surface/stale leg provenance, pricing conditions, and earnings_time.
        assert_eq!(
            df.column("earnings_time").unwrap().str().unwrap().get(0),
            Some("amc")
        );
        assert_eq!(
            df.column("exit_parity_legs").unwrap().u32().unwrap().get(1),
            Some(1)
        );
        assert_eq!(
            df.column("exit_stale_legs").unwrap().u32().unwrap().get(1),
            Some(1)
        );
        assert_eq!(
            df.column("entry_pricing_conditions")
                .unwrap()
                .str()
                .unwrap()
                .get(0),
            None
        );
        assert_eq!(
            df.column("entry_pricing_conditions")
                .unwrap()
                .str()
                .unwrap()
                .get(1),
            Some("opposite_type_iv_fallback,calendar_static_arb_detected")
        );
        assert_eq!(
            df.column("exit_pricing_conditions")
                .unwrap()
                .str()
                .unwrap()
                .get(1),
            Some("deep_itm_intrinsic,put_call_parity_price")
        );
        assert_eq!(
            df.column("all_print").unwrap().bool().unwrap().get(0),
            Some(true)
        );
        assert_eq!(
            df.column("any_surface").unwrap().bool().unwrap().get(0),
            Some(false)
        );
        assert_eq!(
            df.column("all_print").unwrap().bool().unwrap().get(1),
            Some(false)
        );
        assert_eq!(
            df.column("any_surface").unwrap().bool().unwrap().get(1),
            Some(true)
        );
        assert_eq!(
            df.column("degraded_enrichments")
                .unwrap()
                .str()
                .unwrap()
                .get(0),
            None
        );
        assert_eq!(
            df.column("rehedge_count").unwrap().u32().unwrap().get(0),
            Some(1)
        );
        assert!(validate_output_extension(Path::new("bad.csv"), "--output").is_err());

        let json_path = temp_path("roundtrip.json");
        save_matrix_result(&matrix, &json_path).expect("write json");
        let parsed: Vec<StructuredMatrixRow> =
            serde_json::from_slice(&std::fs::read(&json_path).unwrap()).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].wing_width_pct_spot, Some(5.0));
        assert_eq!(parsed[1].wing_width_pct_spot, None);
        assert_eq!(parsed[0].delta_pnl, Some(1.0));
        assert_eq!(parsed[1].delta_pnl, Some(99.0));
        assert_eq!(parsed[0].option_ret_on_capital_pct, Some(35.0));
        assert!((parsed[0].ret_on_capital_pct.unwrap() - expected_hedged_roc).abs() < 1e-9);
        assert_eq!(parsed[1].exit_parity_legs, 1);
        assert_eq!(parsed[1].exit_stale_legs, 1);
        assert_eq!(parsed[0].earnings_time.as_deref(), Some("amc"));

        let drops_json = temp_path("drops.json");
        save_matrix_drops(&matrix.dropped_events, &drops_json).expect("write drops json");
        let drops_parsed: Vec<MatrixDropRow> =
            serde_json::from_slice(&std::fs::read(&drops_json).unwrap()).unwrap();
        assert_eq!(drops_parsed.len(), 1);
        assert_eq!(drops_parsed[0].vehicle_id, "vertical-put-long");
        assert_eq!(drops_parsed[0].earnings_time, "amc");

        let drops_pq = temp_path("drops.parquet");
        save_matrix_drops(&matrix.dropped_events, &drops_pq).expect("write drops parquet");
        let drops_df = ParquetReader::new(std::fs::File::open(&drops_pq).unwrap())
            .finish()
            .unwrap();
        assert_eq!(drops_df.height(), 1);

        let _ = std::fs::remove_file(pq_path);
        let _ = std::fs::remove_file(json_path);
        let _ = std::fs::remove_file(drops_json);
        let _ = std::fs::remove_file(drops_pq);
    }

    /// Parquet column and value contract of the Stage 1 and Stage 2 report writers.
    #[test]
    fn evaluate_and_sweep_parquet_reports_keep_their_columns_and_values() {
        use cs_backtest::evaluation::SignalEvaluator;
        use cs_backtest::portfolio::{
            PortfolioAllocator, PortfolioAllocatorConfig, RiskTargetConfig, RiskTargetSimulator,
            StrategyInput,
        };
        use cs_domain::portfolio::{PureSignalConfig, StrategySpec};

        let temp = |name: &str| {
            std::env::temp_dir().join(format!("cs_app_art_{}_{name}", std::process::id()))
        };
        let rows: Vec<StructuredMatrixRow> = [120.0, 80.0, -50.0]
            .iter()
            .enumerate()
            .map(|(i, &pnl)| StructuredMatrixRow {
                schema_version: cs_domain::artifacts::MATRIX_SCHEMA_VERSION,
                trade_id: format!("t{i}"),
                signal_name: "organic".into(),
                vehicle_id: "straddle-short".into(),
                symbol: "TEST".into(),
                structure_kind: "straddle".into(),
                direction: "short".into(),
                entry_time: format!("2025-02-{:02}T20:55:00Z", 3 + 7 * i),
                exit_time: format!("2025-02-{:02}T15:30:00Z", 5 + 7 * i),
                n_legs: 2,
                spot_entry: 100.0,
                atm_iv_front: Some(0.35),
                entry_net_cost: -200.0,
                capital_required: Some(300.0),
                entry_initial_margin: Some(300.0),
                theoretical_max_loss: Some(300.0),
                hedge_capital: Some(0.0),
                gross_leg_premium_entry: Some(600.0),
                gross_leg_premium_exit: Some(300.0),
                hold_trading_days: 2,
                gross_pnl: pnl,
                option_pnl: pnl,
                total_pnl: pnl,
                all_print: true,
                ..StructuredMatrixRow::default()
            })
            .collect();
        let matrix = temp("m.json");
        write_matrix_rows(&rows, &matrix).unwrap();
        let snaps = read_matrix_snapshots(&matrix, None, None).unwrap();

        let report = SignalEvaluator
            .evaluate_snapshots(&snaps, &PureSignalConfig::default())
            .unwrap();
        let eval_out = temp("eval.parquet");
        let drops = std::collections::BTreeMap::from([("straddle-short".to_string(), 2usize)]);
        write_pure_signal_reports(std::slice::from_ref(&report), &eval_out, Some(&drops)).unwrap();
        let df = ParquetReader::new(std::fs::File::open(&eval_out).unwrap())
            .finish()
            .unwrap();
        assert_eq!(df.height(), 1);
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
            assert!(df.column(col).is_ok(), "missing expected column '{col}'");
        }
        let u = |c: &str| df.column(c).unwrap().u64().unwrap().get(0).unwrap();
        let f = |c: &str| df.column(c).unwrap().f64().unwrap().get(0).unwrap();
        assert_eq!(u("total_trades"), 3);
        assert_eq!(u("win_n") + u("loss_n") + u("flat_n"), u("clean_trades"));
        assert_eq!(u("dropped_n"), 2);
        assert_eq!(u("opportunities_n"), 5);
        assert!((f("fill_rate_pct") - 60.0).abs() < 1e-12);
        assert!(f("mean_loss") < 0.0);
        assert!(f("gain_to_pain") > 0.0);
        assert!(u("pure_print_win_n") > 0);
        assert!(f("pure_print_gain_to_pain") > 0.0);

        // A vehicle with no drops reports zero dropped and a full fill rate.
        let other: Vec<_> = snaps
            .iter()
            .cloned()
            .map(|mut s| {
                s.vehicle_id = "iron-butterfly-short".into();
                s
            })
            .collect();
        let other_report = SignalEvaluator
            .evaluate_snapshots(&other, &PureSignalConfig::default())
            .unwrap();
        write_pure_signal_reports(&[report, other_report], &eval_out, Some(&drops)).unwrap();
        let df = ParquetReader::new(std::fs::File::open(&eval_out).unwrap())
            .finish()
            .unwrap();
        assert_eq!(df.height(), 2);
        assert_eq!(
            df.column("dropped_n").unwrap().u64().unwrap().get(1),
            Some(0)
        );
        assert_eq!(
            df.column("fill_rate_pct").unwrap().f64().unwrap().get(1),
            Some(100.0)
        );

        let cfg = RiskTargetConfig::default();
        let curve = RiskTargetSimulator::default()
            .simulate_curve(
                &snaps,
                &[cfg.policy.clone()],
                &[Decimal::from(25_000), Decimal::from(100_000)],
                &cfg,
            )
            .unwrap();
        let sweep_out = temp("sweep.parquet");
        write_risk_response_curves(&[curve], &sweep_out).unwrap();
        let sweep = ParquetReader::new(std::fs::File::open(&sweep_out).unwrap())
            .finish()
            .unwrap();
        assert_eq!(sweep.height(), 2);
        let unresolved = sweep.column("trades_unresolved_exit").unwrap();
        assert_eq!(unresolved.u64().unwrap().get(0), Some(0));

        let strategies = [StrategyInput {
            spec: StrategySpec::new("straddle-short", "organic", "straddle-short").unwrap(),
            snapshots: snaps,
        }];
        let alloc = PortfolioAllocator
            .allocate(
                &strategies,
                Decimal::from(100_000),
                &PortfolioAllocatorConfig::default(),
            )
            .unwrap();
        let alloc_out = temp("alloc.parquet");
        write_portfolio_allocation_result(&alloc, &alloc_out).unwrap();
        let side =
            ParquetReader::new(std::fs::File::open(temp("alloc_strategies.parquet")).unwrap())
                .finish()
                .unwrap();
        assert!(side.column("trades_unresolved_exit").is_ok());
        for side in ["strategies", "correlations", "weights", "equity_curve"] {
            let _ = std::fs::remove_file(temp(&format!("alloc_{side}.parquet")));
        }
        let _ = std::fs::remove_file(alloc_out);

        for p in [matrix, eval_out, sweep_out] {
            let _ = std::fs::remove_file(p);
        }
        for side in ["eval_cost_ladder.parquet", "eval_calendar_series.parquet"] {
            let _ = std::fs::remove_file(temp(side));
        }
    }

    #[test]
    fn portfolio_result_round_trips_unresolved_exits_to_json_and_parquet() {
        use cs_backtest::PortfolioBacktestResult;
        use cs_domain::portfolio::{
            CalendarSeriesMode, PortfolioRealizedMetrics, SizingDecision, UnresolvedExitRecord,
        };

        let entry = chrono::Utc::now();
        let result = PortfolioBacktestResult {
            initial_equity: Decimal::from(100_000),
            final_equity: Decimal::from(100_000),
            equity_curve: Vec::new(),
            sized_trades: Vec::new(),
            decisions: Vec::new(),
            unresolved_exits: vec![UnresolvedExitRecord {
                strategy_id: "s".into(),
                trade_id: "t1".into(),
                symbol: "NVDA".into(),
                vehicle_id: "straddle-long".into(),
                entry_time: entry,
                scheduled_exit_time: entry,
                decision: SizingDecision {
                    trade_id: "t1".into(),
                    entry_time: entry,
                    equity_at_entry: Decimal::from(100_000),
                    unit_min_capital: None,
                    unit_risk_estimate: None,
                    risk_estimate_source: None,
                    continuous_contracts: None,
                    risk_limited_contracts: 2,
                    bpr_limited_contracts: 2,
                    final_contracts: 2,
                    skip_reason: None,
                },
                capital_committed: Decimal::from(3072),
                reason: "PRICING_ERROR".into(),
                details: Some("no exit print".into()),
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
        let run_config = serde_json::json!({"k": 1});

        let json_out = temp_path("pf.json");
        save_portfolio_backtest_result(&result, &run_config, &json_out).unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&json_out).unwrap()).unwrap();
        assert_eq!(json["run_config"]["k"], 1);
        assert_eq!(json["unresolved_exits"][0]["trade_id"], "t1");

        let out = temp_path("pf.parquet");
        save_portfolio_backtest_result(&result, &run_config, &out).unwrap();
        let read = |p: std::path::PathBuf| {
            ParquetReader::new(std::fs::File::open(&p).unwrap())
                .finish()
                .unwrap()
        };
        let summary = read(out.clone());
        assert_eq!(
            summary
                .column("trades_unresolved_exit")
                .unwrap()
                .u64()
                .unwrap()
                .get(0),
            Some(1)
        );
        let exits = read(temp_path("pf_unresolved_exits.parquet"));
        assert_eq!(exits.column("q").unwrap().u32().unwrap().get(0), Some(2));
        assert_eq!(
            exits
                .column("capital_committed")
                .unwrap()
                .f64()
                .unwrap()
                .get(0),
            Some(3072.0)
        );
        for side in [
            "equity_curve",
            "sized_trades",
            "decisions",
            "attributions",
            "dropped_events",
        ] {
            assert_eq!(read(temp_path(&format!("pf_{side}.parquet"))).height(), 0);
        }
        let attributions = read(temp_path("pf_attributions.parquet"));
        for column in [
            "trades_executed",
            "trades_skipped_min_lot",
            "trades_skipped_bpr",
            "trades_unresolved_exit",
        ] {
            assert!(
                attributions.column(column).unwrap().u64().is_ok(),
                "{column}"
            );
        }
        for f in std::fs::read_dir(std::env::temp_dir()).unwrap().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if name.starts_with(&format!("cs_matrix_{}_pf", std::process::id())) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
}
