//! Tests for `BacktestResult` statistics and `symbols_without_events`.

use super::*;
use rust_decimal::Decimal;

/// A result that carries only its percentage return.
struct PctResult(Decimal);

impl TradeResultMethods for PctResult {
    fn is_winner(&self) -> bool {
        self.0 > Decimal::ZERO
    }
    fn pnl(&self) -> Decimal {
        self.0
    }
    fn pnl_pct(&self) -> Decimal {
        self.0
    }
    fn pnl_pct_basis(&self) -> Decimal {
        Decimal::from(100)
    }
}

fn backtest(pcts: &[Decimal]) -> BacktestResult<PctResult> {
    BacktestResult {
        results: pcts.iter().copied().map(PctResult).collect(),
        total_opportunities: pcts.len(),
        dropped_events: Vec::new(),
        return_basis: ReturnBasis::Premium,
        margin_config: MarginConfig::default(),
        hedge_capital_basis: HedgeCapitalBasis::default(),
        hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
    }
}

/// A hedged result: option P&L and total P&L with the hedge, on a
/// $1,000 basis
struct Hedged {
    pnl: Decimal,
    total: Option<Decimal>,
}

impl TradeResultMethods for Hedged {
    fn is_winner(&self) -> bool {
        self.pnl > Decimal::ZERO
    }
    fn pnl(&self) -> Decimal {
        self.pnl
    }
    fn pnl_pct(&self) -> Decimal {
        self.pnl / Decimal::from(10)
    }
    fn pnl_pct_basis(&self) -> Decimal {
        Decimal::from(1000)
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total
    }
}

#[test]
fn avg_pnl_is_total_pnl_over_trades() {
    assert_eq!(backtest(&[]).avg_pnl(), Decimal::ZERO);
    let trades = backtest(&[Decimal::from(10), Decimal::from(-4), Decimal::from(3)]);
    assert_eq!(trades.avg_pnl(), Decimal::from(3));
}

/// SAIA: option -$507.27, hedge +$739.33, total +$230.82 (RS-4.4)
#[test]
fn hedged_winner_counts_as_win() {
    let saia = Hedged {
        pnl: Decimal::new(-50727, 2),
        total: Some(Decimal::new(23082, 2)),
    };
    let unhedged_loser = Hedged {
        pnl: Decimal::from(-100),
        total: None,
    };
    let result = BacktestResult {
        results: vec![saia, unhedged_loser],
        total_opportunities: 2,
        dropped_events: Vec::new(),
        return_basis: ReturnBasis::Premium,
        margin_config: MarginConfig::default(),
        hedge_capital_basis: HedgeCapitalBasis::default(),
        hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
    };

    assert_eq!(result.win_rate(), 0.5);
    assert_eq!(result.avg_winner(), Decimal::new(23082, 2));
    assert!((result.avg_winner_pct() - 0.23082).abs() < 1e-12);
    assert_eq!(result.avg_loser(), Decimal::from(-100));
    // (+23.082% - 10%) / 2
    assert!((result.mean_return() - 0.06541).abs() < 1e-12);
}

/// AAPL on a source with no AAPL rows is reported (RS-6.4)
#[test]
fn reports_symbols_without_events() {
    let events = vec![EarningsEvent::new(
        "msft".into(),
        chrono::NaiveDate::from_ymd_opt(2025, 7, 30).unwrap(),
        cs_domain::EarningsTime::AfterMarketClose,
    )];
    let wanted = vec!["AAPL".to_string(), "MSFT".to_string()];
    assert_eq!(symbols_without_events(&wanted, &events), vec!["AAPL"]);
}

#[test]
fn per_trade_sharpe_is_not_annualized() {
    // +10%, -5%, +20%: mean 8.33%, sample std 12.58%
    let result = backtest(&[Decimal::from(10), Decimal::from(-5), Decimal::from(20)]);

    assert!((result.std_return().unwrap() - 0.12583).abs() < 1e-4);
    assert!((result.per_trade_sharpe().unwrap() - 0.662).abs() < 1e-3);
}

/// One trade has no dispersion: undefined, not 0.00 (review 0.9)
#[test]
fn std_and_sharpe_are_undefined_for_fewer_than_two_trades() {
    assert_eq!(backtest(&[]).std_return(), None);
    let one = backtest(&[Decimal::from(10)]);
    assert_eq!(one.std_return(), None);
    assert_eq!(one.per_trade_sharpe(), None);
    // identical returns have a std of 0 and no Sharpe
    let flat = backtest(&[Decimal::from(5), Decimal::from(5)]);
    assert_eq!(flat.std_return(), Some(0.0));
    assert_eq!(flat.per_trade_sharpe(), None);
}

#[test]
fn dom05_accounting_statistics_keeps_trades_separates_costs_and_supports_bpr() {
    use chrono::{NaiveDate, TimeZone, Utc};
    use cs_domain::entities::CostSummary;
    use cs_domain::trading_costs::{TradeSide, TradingCost};

    let d = Decimal::from;
    let make_trade = |cap: Option<Decimal>, bpr: Option<BprTimeline>, hedge: bool| {
        let gross_pnl = d(100);
        let trading_costs = d(10);
        let option_pnl = d(90);
        let (hedge_position, hedge_pnl, total_pnl_with_hedge) = if hedge {
            (
                Some(HedgePosition {
                    total_cost: d(15),
                    peak_long_shares: 10,
                    peak_long_spot: 100.0,
                    ..HedgePosition::default()
                }),
                Some(d(40)),
                Some(d(115)),
            )
        } else {
            (None, None, None)
        };
        StructuredTradeResult {
            signal_name: "s".into(),
            vehicle_id: "straddle-long".into(),
            structure_kind: StructureKind::Straddle,
            direction: TradeDirection::Long,
            option_type: CallPut::Call,
            symbol: "TEST".into(),
            earnings_date: None,
            earnings_time: None,
            entry_time: Utc.with_ymd_and_hms(2025, 1, 10, 15, 0, 0).unwrap(),
            exit_time: Utc.with_ymd_and_hms(2025, 1, 15, 15, 0, 0).unwrap(),
            n_legs: 2,
            center_strike: Some(Strike::new(d(100)).unwrap()),
            lower_strike: None,
            upper_strike: None,
            front_expiry: Some(NaiveDate::from_ymd_opt(2025, 1, 17).unwrap()),
            back_expiry: None,
            wing_width_abs: None,
            wing_width_pct_spot: None,
            is_asymmetric_wings: false,
            surface_features: SurfaceFeatureSnapshot::default(),
            iv_entry: None,
            iv_exit: None,
            iv_change: None,
            spot_at_entry: 100.0,
            spot_at_exit: 101.0,
            spot_ret_pct: Some(1.0),
            is_0dte_exit: false,
            entry_net_cost: PerContract::new(d(500)),
            exit_net_cost: PerContract::new(d(600)),
            capital_required_val: cap.map(PerContract::new),
            theoretical_max_loss: Some(PerContract::new(d(500))),
            has_static_arb_violation: false,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            entry_surface_time: None,
            exit_surface_time: None,
            legs: Vec::new(),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            front_vega: None,
            back_vega: None,
            weighted_vega: None,
            gamma_1pct_delta_drift: None,
            vega_pct_spot: None,
            theta_pct_spot: None,
            gross_pnl: PerContract::new(gross_pnl),
            trading_costs: PerContract::new(trading_costs),
            pnl: PerContract::new(option_pnl),
            pnl_pct: d(18),
            ret_on_max_loss_pct: Some(d(18)),
            hedge_position,
            hedge_pnl: hedge_pnl.map(PerContract::new),
            total_pnl_with_hedge: total_pnl_with_hedge.map(PerContract::new),
            cost_summary: Some(CostSummary::new(
                TradingCost::slippage(trading_costs, TradeSide::RoundTrip),
                gross_pnl,
            )),
            position_attribution: None,
            bpr_timeline: bpr,
            daily_marks: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            degraded_enrichments: std::collections::BTreeSet::new(),
            success: true,
        }
    };

    let tl = BprTimeline::new(vec![BprSnapshot {
        ts: Utc.with_ymd_and_hms(2025, 1, 10, 15, 0, 0).unwrap(),
        option_initial: d(1000),
        option_maint: d(800),
        hedge_initial: d(500),
        hedge_maint: d(400),
    }]);

    let bt = BacktestResult {
        results: vec![
            make_trade(Some(d(500)), Some(tl), true),
            make_trade(None, None, false),
        ],
        total_opportunities: 2,
        dropped_events: Vec::new(),
        return_basis: ReturnBasis::Premium,
        margin_config: MarginConfig::default(),
        hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
        hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
    };
    let stats = bt.accounting_statistics();
    assert_eq!(stats.total_trades, 2, "missing capital must not drop trade");
    assert_eq!(stats.basis_coverage, (2, 2));
    assert_eq!(
        stats.total_option_pnl,
        d(180),
        "option pnl must not absorb hedge costs"
    );
    assert_eq!(
        stats.total_transaction_costs,
        d(35),
        "option + hedge costs missing"
    );
    let cap_stats = bt.accounting_statistics_for_basis(ReturnBasis::CapitalRequired);
    assert_eq!(cap_stats.total_trades, 2);
    assert_eq!(cap_stats.basis_coverage, (1, 2));

    let bpr_stats = bt.accounting_statistics_for_basis(ReturnBasis::BprPeak);
    // MarginConfig::default().use_maintenance is true -> 800 + 400 = 1200.
    assert_eq!(bpr_stats.total_capital_deployed, Some(d(1200)));
    assert_eq!(bpr_stats.basis_coverage, (1, 2));

    let initial_bt = BacktestResult {
        margin_config: MarginConfig {
            use_maintenance: false,
            ..MarginConfig::default()
        },
        ..bt
    };
    // use_maintenance == false -> 1000 + 500 = 1500.
    assert_eq!(
        initial_bt
            .accounting_statistics_for_basis(ReturnBasis::BprPeak)
            .total_capital_deployed,
        Some(d(1500))
    );

    // Non-finite hedge capital clears capital_required rather than falling back to option-only.
    let mut nan_hedge = make_trade(Some(d(500)), None, true);
    nan_hedge.hedge_position.as_mut().unwrap().peak_long_spot = f64::NAN;
    let nan_acct = nan_hedge.to_accounting_with(
        HedgeCapitalBasis::PeakMargin,
        DEFAULT_HEDGE_MARGIN_RATE,
        false,
    );
    assert!(nan_acct.capital_required.is_none());
    let nan_bt = BacktestResult {
        results: vec![nan_hedge],
        total_opportunities: 1,
        dropped_events: Vec::new(),
        return_basis: ReturnBasis::CapitalRequired,
        margin_config: MarginConfig::default(),
        hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
        hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
    };
    let nan_cap_stats = nan_bt.accounting_statistics_for_basis(ReturnBasis::CapitalRequired);
    assert_eq!(nan_cap_stats.total_trades, 1);
    assert_eq!(nan_cap_stats.basis_coverage, (0, 1));
    assert_eq!(nan_cap_stats.total_capital_deployed, None);
    let nan_prem_stats = nan_bt.accounting_statistics_for_basis(ReturnBasis::Premium);
    assert_eq!(nan_prem_stats.basis_coverage, (1, 1));
}

#[test]
fn total_and_average_pnl_include_the_hedge() {
    let result = hedged_backtest(vec![Hedged {
        pnl: Decimal::new(-50727, 2),
        total: Some(Decimal::new(23082, 2)),
    }]);
    assert_eq!(result.total_pnl(), Decimal::new(23082, 2));
    assert_eq!(result.avg_pnl(), Decimal::new(23082, 2));
}

fn hedged_backtest(results: Vec<Hedged>) -> BacktestResult<Hedged> {
    BacktestResult {
        total_opportunities: results.len(),
        results,
        dropped_events: Vec::new(),
        return_basis: ReturnBasis::Premium,
        margin_config: MarginConfig::default(),
        hedge_capital_basis: HedgeCapitalBasis::default(),
        hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
    }
}

/// A trade with every P&L component: option, gross hedge, hedge cost, legs
#[derive(Default)]
struct Parts {
    option: i64,
    hedge: Option<(i64, i64)>,
    legs: Vec<LegExecutionRecord>,
}

impl TradeResultMethods for Parts {
    fn is_winner(&self) -> bool {
        self.net_total_pnl() > Decimal::ZERO
    }
    fn pnl(&self) -> Decimal {
        Decimal::new(self.option, 2)
    }
    fn pnl_pct(&self) -> Decimal {
        self.pnl()
    }
    fn pnl_pct_basis(&self) -> Decimal {
        Decimal::from(100)
    }
    fn has_hedge_data(&self) -> bool {
        self.hedge.is_some()
    }
    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge.map(|h| Decimal::new(h.0, 2))
    }
    fn hedge_cost(&self) -> Decimal {
        Decimal::new(self.hedge.map_or(0, |h| h.1), 2)
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.net_hedge_pnl().map(|h| self.pnl() + h)
    }
    fn legs(&self) -> &[LegExecutionRecord] {
        &self.legs
    }
}

fn of_parts(results: Vec<Parts>) -> BacktestResult<Parts> {
    BacktestResult {
        total_opportunities: results.len(),
        results,
        dropped_events: Vec::new(),
        return_basis: ReturnBasis::Premium,
        margin_config: MarginConfig::default(),
        hedge_capital_basis: HedgeCapitalBasis::default(),
        hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
    }
}

#[test]
fn option_and_hedge_slices_add_up_to_the_total() {
    let result = of_parts(vec![
        Parts {
            option: -50727,
            hedge: Some((73933, 124)),
            ..Default::default()
        },
        Parts {
            option: 20000,
            hedge: Some((-25000, 500)),
            ..Default::default()
        },
        Parts {
            option: -10000,
            ..Default::default()
        },
    ]);
    let (option, hedge, total) = (
        result.option_summary(),
        result.hedge_summary().unwrap(),
        result.summary(),
    );
    assert_eq!(option.total_pnl, Decimal::new(-40727, 2));
    assert_eq!(hedge.total_pnl, Decimal::new(48309, 2));
    assert_eq!(option.total_pnl + hedge.total_pnl, total.total_pnl);
    assert_eq!((option.count, hedge.count, total.count), (3, 2, 3));
    assert_eq!(option.win_rate, 1.0 / 3.0);
    assert_eq!(hedge.win_rate, 0.5);
    assert_eq!(total.win_rate, 1.0 / 3.0);
    assert_eq!(result.total_pnl(), total.total_pnl);
    assert_eq!(result.avg_pnl(), total.avg_pnl);
    assert_eq!(result.win_rate(), total.win_rate);
    assert!(of_parts(vec![Parts::default()]).hedge_summary().is_none());
}

/// A long call bought at 2.00 and sold at `exit` cents
fn call_leg(exit: i64) -> LegExecutionRecord {
    LegExecutionRecord {
        symbol: "TEST".into(),
        strike: Strike::new(Decimal::from(100)).unwrap(),
        expiration: chrono::NaiveDate::from_ymd_opt(2025, 2, 21).unwrap(),
        option_type: CallPut::Call,
        position: LegPosition::Long,
        qty: std::num::NonZeroU32::MIN,
        entry_price: PerShare::new(Decimal::from(2)),
        exit_price: PerShare::new(Decimal::new(exit, 2)),
        entry_iv: None,
        exit_iv: None,
        entry_delta: None,
        entry_gamma: None,
        entry_theta: None,
        entry_vega: None,
        entry_source: None,
        exit_source: None,
    }
}

#[test]
fn leg_summaries_sum_leg_fills_and_report_combo_trades() {
    // Combo P&L $80 differs from its legs' $50 (price improvement)
    let result = of_parts(vec![
        Parts {
            option: 8000,
            legs: vec![call_leg(250), call_leg(200)],
            ..Default::default()
        },
        Parts {
            option: -3000,
            legs: vec![call_leg(150), call_leg(200)],
            ..Default::default()
        },
        Parts {
            option: 1000,
            ..Default::default()
        },
    ]);
    let legs = result.leg_summaries();
    assert_eq!((legs.trades_with_legs, legs.total_trades), (2, 3));
    assert_eq!(legs.by_leg.len(), 2);
    let first = legs.by_leg.values().next().unwrap();
    assert_eq!((first.count, first.total_pnl), (2, Decimal::ZERO));
    assert_eq!(first.avg_winner, Decimal::from(50));
    assert_eq!(result.option_summary().total_pnl, Decimal::from(60));
    assert_eq!(result.summary().total_pnl, Decimal::from(60));
}
