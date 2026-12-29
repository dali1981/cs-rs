//! Unified completed-trade result record for all decoupled payoff vehicles.

use std::collections::BTreeSet;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::entities::CostSummary;
use crate::hedging::HedgePosition;
use crate::position::{DailyMarkSnapshot, PositionAttribution};
use crate::trade::{CompositeIV, LegPosition, TradeResult};
use crate::value_objects::{
    CallPut, EarningsTime, EnrichmentDegradation, LegSources, PerContract, PerShare, PriceSource,
    PricingConditionTag, Strike, StructureKind, SurfaceFeatureSnapshot, TradeDirection,
};
use crate::BprTimeline;

/// Per-leg execution prices, IVs, raw unsigned per-share entry Greeks, and price-source provenance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegExecutionRecord {
    pub symbol: String,
    pub strike: Strike,
    pub expiration: NaiveDate,
    pub option_type: CallPut,
    pub position: LegPosition,
    pub entry_price: PerShare,
    pub exit_price: PerShare,
    pub entry_iv: Option<f64>,
    pub exit_iv: Option<f64>,
    /// Raw unsigned per-share option delta at entry (`None` when IV solve failed or non-finite).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_delta: Option<f64>,
    /// Raw unsigned per-share option gamma at entry (`None` when IV solve failed or non-finite).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_gamma: Option<f64>,
    /// Raw unsigned per-share option theta at entry (`None` when IV solve failed or non-finite).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_theta: Option<f64>,
    /// Raw unsigned per-share option vega at entry (`None` when IV solve failed or non-finite).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_vega: Option<f64>,
    pub entry_source: Option<PriceSource>,
    pub exit_source: Option<PriceSource>,
}

/// Unified completed-trade record emitted by `StructuredTrade` execution.
///
/// Sign convention (uniform across all structures and directions):
/// - `entry_net_cost`: signed per-contract entry cost (`> 0` debit paid, `< 0` credit received).
/// - `exit_net_cost`: signed per-contract close value (`gross_pnl = exit_net_cost - entry_net_cost`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructuredTradeResult {
    // Identity & structure metadata
    pub signal_name: String,
    pub vehicle_id: String,
    pub structure_kind: StructureKind,
    pub direction: TradeDirection,
    pub option_type: CallPut,
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_time: Option<EarningsTime>,
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub n_legs: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center_strike: Option<Strike>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lower_strike: Option<Strike>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upper_strike: Option<Strike>,
    pub front_expiry: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back_expiry: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wing_width_abs: Option<PerShare>,
    /// Wing width as percentage points of entry spot (e.g. `5.0` = `5%`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wing_width_pct_spot: Option<f64>,
    pub is_asymmetric_wings: bool,

    // Organic surface features
    pub surface_features: SurfaceFeatureSnapshot,
    pub iv_entry: Option<f64>,
    pub iv_exit: Option<f64>,
    pub iv_change: Option<f64>,

    // Spot & timing
    pub spot_at_entry: f64,
    pub spot_at_exit: f64,
    pub spot_ret_pct: Option<f64>,
    pub is_0dte_exit: bool,

    // Execution & provenance
    pub entry_net_cost: PerContract,
    pub exit_net_cost: PerContract,
    pub capital_required_val: Option<PerContract>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theoretical_max_loss: Option<PerContract>,
    pub has_static_arb_violation: bool,
    #[serde(default)]
    pub entry_leg_sources: LegSources,
    #[serde(default)]
    pub exit_leg_sources: LegSources,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entry_pricing_conditions: Vec<PricingConditionTag>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit_pricing_conditions: Vec<PricingConditionTag>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_surface_time: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_surface_time: Option<DateTime<Utc>>,
    pub legs: Vec<LegExecutionRecord>,

    // Normalized Greeks (per share, plus dimensionless ratios)
    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,
    pub front_vega: Option<f64>,
    pub back_vega: Option<f64>,
    pub weighted_vega: Option<f64>,
    pub gamma_1pct_delta_drift: Option<f64>,
    pub vega_pct_spot: Option<f64>,
    pub theta_pct_spot: Option<f64>,

    // P&L, costs, hedging & attribution
    pub gross_pnl: PerContract,
    pub trading_costs: PerContract,
    pub pnl: PerContract,
    pub pnl_pct: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ret_on_max_loss_pct: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_position: Option<HedgePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_pnl: Option<PerContract>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pnl_with_hedge: Option<PerContract>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_summary: Option<CostSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_attribution: Option<PositionAttribution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bpr_timeline: Option<BprTimeline>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_marks: Option<Vec<DailyMarkSnapshot>>,
    pub delta_pnl: Option<PerContract>,
    pub gamma_pnl: Option<PerContract>,
    pub theta_pnl: Option<PerContract>,
    pub vega_pnl: Option<PerContract>,
    pub unexplained_pnl: Option<PerContract>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub degraded_enrichments: BTreeSet<EnrichmentDegradation>,
    pub success: bool,
}

impl StructuredTradeResult {
    pub fn is_winner(&self) -> bool {
        self.success && self.pnl > PerContract::ZERO
    }

    /// Record a degraded optional enrichment in sorted, deduplicated order.
    pub fn record_degraded_enrichment(&mut self, tag: EnrichmentDegradation) {
        self.degraded_enrichments.insert(tag);
    }

    /// Whether any optional enrichment failed or skipped part of the holding period.
    pub fn has_degraded_enrichments(&self) -> bool {
        !self.degraded_enrichments.is_empty()
    }

    fn mean_leg_iv<F>(&self, expiry: NaiveDate, get_iv: F) -> Option<f64>
    where
        F: Fn(&LegExecutionRecord) -> Option<f64>,
    {
        let mut sum = 0.0;
        let mut count = 0usize;
        for leg in &self.legs {
            if leg.expiration == expiry {
                if let Some(iv) = get_iv(leg).filter(|v| v.is_finite() && *v > 0.0) {
                    sum += iv;
                    count += 1;
                }
            }
        }
        if count == 0 {
            None
        } else {
            let mean = sum / count as f64;
            (mean.is_finite() && mean > 0.0).then_some(mean)
        }
    }

    fn calendar_composite_iv<F>(&self, get_iv: F) -> Option<CompositeIV>
    where
        F: Fn(&LegExecutionRecord) -> Option<f64>,
    {
        let front_expiry = self.front_expiry?;
        let back_expiry = self.back_expiry?;
        let front = self.mean_leg_iv(front_expiry, &get_iv)?;
        let back = self.mean_leg_iv(back_expiry, &get_iv)?;
        let ratio = front / back;
        ratio
            .is_finite()
            .then(|| CompositeIV::calendar(front, back))
    }

    /// Entry front/back IV ratio for multi-expiry structures, independent of exit IVs.
    pub fn entry_iv_ratio(&self) -> Option<f64> {
        if !self.structure_kind.is_multi_expiry() {
            return None;
        }
        self.calendar_composite_iv(|leg| leg.entry_iv)
            .and_then(|iv| iv.ratio)
    }

    fn calendar_iv_pair(&self) -> Option<(CompositeIV, CompositeIV)> {
        if !self.structure_kind.is_multi_expiry() {
            return None;
        }
        Some((
            self.calendar_composite_iv(|leg| leg.entry_iv)?,
            self.calendar_composite_iv(|leg| leg.exit_iv)?,
        ))
    }
}

impl StructuredTradeResult {
    /// Store the results of a finished hedging simulation.
    pub fn apply_hedge_results(
        &mut self,
        position: HedgePosition,
        hedge_pnl: PerContract,
        total_pnl: PerContract,
        attribution: Option<PositionAttribution>,
    ) {
        self.hedge_position = Some(position);
        self.hedge_pnl = Some(hedge_pnl);
        self.total_pnl_with_hedge = Some(total_pnl);
        self.position_attribution = attribution;
    }
}

impl TradeResult for StructuredTradeResult {
    fn symbol(&self) -> &str {
        &self.symbol
    }

    fn pnl(&self) -> Decimal {
        self.pnl.value()
    }

    fn entry_cost(&self) -> Decimal {
        self.entry_net_cost.value()
    }

    fn exit_value(&self) -> Decimal {
        self.exit_net_cost.value()
    }

    fn success(&self) -> bool {
        self.success
    }

    fn entry_time(&self) -> DateTime<Utc> {
        self.entry_time
    }

    fn exit_time(&self) -> DateTime<Utc> {
        self.exit_time
    }

    fn spot_at_entry(&self) -> f64 {
        self.spot_at_entry
    }

    fn spot_at_exit(&self) -> f64 {
        self.spot_at_exit
    }

    fn net_delta(&self) -> Option<f64> {
        self.net_delta
    }

    fn net_gamma(&self) -> Option<f64> {
        self.net_gamma
    }

    fn entry_iv(&self) -> Option<CompositeIV> {
        if let Some((entry, _)) = self.calendar_iv_pair() {
            return Some(entry);
        }
        self.iv_entry
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(CompositeIV::single)
    }

    fn exit_iv(&self) -> Option<CompositeIV> {
        if let Some((_, exit)) = self.calendar_iv_pair() {
            return Some(exit);
        }
        self.iv_exit
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(CompositeIV::single)
    }

    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl.map(PerContract::value)
    }

    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge.map(PerContract::value)
    }

    fn hedge_position(&self) -> Option<&HedgePosition> {
        self.hedge_position.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::{HasAccounting, ReturnBasis};
    use crate::hedging::{HedgeCapitalBasis, DEFAULT_HEDGE_MARGIN_RATE};
    use crate::pnl::ToPnlRecord;
    use crate::trading_costs::{ApplyCosts, HasTradingCost, TradeSide, TradingCost};
    use chrono::TimeZone;
    use rust_decimal_macros::dec;

    fn sample_result(
        kind: StructureKind,
        direction: TradeDirection,
        entry_net_cost: Decimal,
        exit_net_cost: Decimal,
        capital_required_val: Option<Decimal>,
        theoretical_max_loss: Option<Decimal>,
    ) -> StructuredTradeResult {
        let gross_pnl = exit_net_cost - entry_net_cost;
        let front = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        StructuredTradeResult {
            signal_name: "earnings_pre".to_string(),
            vehicle_id: "iron-butterfly-short".to_string(),
            structure_kind: kind,
            direction,
            option_type: CallPut::Call,
            symbol: "TEST".to_string(),
            earnings_date: Some(NaiveDate::from_ymd_opt(2025, 2, 12).unwrap()),
            earnings_time: Some(EarningsTime::AfterMarketClose),
            entry_time: Utc.with_ymd_and_hms(2025, 2, 11, 20, 55, 0).unwrap(),
            exit_time: Utc.with_ymd_and_hms(2025, 2, 13, 15, 30, 0).unwrap(),
            n_legs: 4,
            center_strike: Some(Strike::new(dec!(100)).unwrap()),
            lower_strike: Some(Strike::new(dec!(90)).unwrap()),
            upper_strike: Some(Strike::new(dec!(110)).unwrap()),
            front_expiry: Some(front),
            back_expiry: None,
            wing_width_abs: Some(PerShare::new(dec!(10))),
            wing_width_pct_spot: Some(10.0),
            is_asymmetric_wings: false,
            surface_features: SurfaceFeatureSnapshot::default(),
            iv_entry: Some(0.45),
            iv_exit: Some(0.30),
            iv_change: Some(-0.15),
            spot_at_entry: 100.0,
            spot_at_exit: 101.0,
            spot_ret_pct: Some(1.0),
            is_0dte_exit: false,
            entry_net_cost: PerContract::new(entry_net_cost),
            exit_net_cost: PerContract::new(exit_net_cost),
            capital_required_val: capital_required_val.map(PerContract::new),
            theoretical_max_loss: theoretical_max_loss.map(PerContract::new),
            has_static_arb_violation: false,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            entry_surface_time: None,
            exit_surface_time: None,
            legs: Vec::new(),
            net_delta: Some(0.01),
            net_gamma: Some(-0.02),
            net_theta: Some(0.10),
            net_vega: Some(-0.15),
            front_vega: Some(-0.15),
            back_vega: None,
            weighted_vega: None,
            gamma_1pct_delta_drift: Some(0.02),
            vega_pct_spot: Some(-0.15),
            theta_pct_spot: Some(0.10),
            gross_pnl: PerContract::new(gross_pnl),
            trading_costs: PerContract::new(Decimal::ZERO),
            pnl: PerContract::new(gross_pnl),
            pnl_pct: Decimal::ZERO,
            ret_on_max_loss_pct: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            cost_summary: None,
            position_attribution: None,
            bpr_timeline: None,
            daily_marks: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            degraded_enrichments: BTreeSet::new(),
            success: true,
        }
    }

    #[test]
    fn structured_result_accounting_costs_and_pnl_record_credit_trade() {
        // Short iron butterfly: collect $800 credit, close for $500 -> gross +$300, max loss $200
        let mut res = sample_result(
            StructureKind::IronButterfly,
            TradeDirection::Short,
            dec!(-800),
            dec!(-500),
            Some(dec!(200)),
            Some(dec!(200)),
        );
        assert_eq!(res.entry_cash_flow(), dec!(800));
        assert_eq!(res.exit_cash_flow(), dec!(-500));
        assert_eq!(
            res.try_capital_required().unwrap().initial_requirement,
            dec!(200)
        );
        assert_eq!(res.max_loss(), Some(dec!(200)));
        assert_eq!(
            res.return_on_basis(ReturnBasis::MaxLoss),
            Some(1.5) // 300 / 200
        );

        res.apply_costs(TradingCost::slippage(dec!(20), TradeSide::RoundTrip));
        assert_eq!(res.gross_pnl, PerContract::new(dec!(300)));
        assert_eq!(res.trading_costs, PerContract::new(dec!(20)));
        assert_eq!(res.pnl, PerContract::new(dec!(280)));
        assert_eq!(res.pnl_pct, dec!(35)); // 280 / 800 * 100
        assert_eq!(res.ret_on_max_loss_pct, Some(dec!(140))); // 280 / 200 * 100
        assert_eq!(res.cost_summary().unwrap().gross_pnl, dec!(300));

        let rec = res
            .to_pnl_record(HedgeCapitalBasis::PeakMargin, DEFAULT_HEDGE_MARGIN_RATE)
            .unwrap();
        assert_eq!(rec.option_premium, dec!(800));
        assert_eq!(rec.option_pnl, dec!(280));
        assert_eq!(rec.peak_capital, dec!(200));
        assert_eq!(rec.total_pnl(), dec!(280));
    }

    fn leg_record(
        expiration: NaiveDate,
        option_type: CallPut,
        position: LegPosition,
        entry_iv: Option<f64>,
        exit_iv: Option<f64>,
    ) -> LegExecutionRecord {
        LegExecutionRecord {
            symbol: "TEST".to_string(),
            strike: Strike::new(dec!(100)).unwrap(),
            expiration,
            option_type,
            position,
            entry_price: PerShare::new(dec!(2.0)),
            exit_price: PerShare::new(dec!(2.5)),
            entry_iv,
            exit_iv,
            entry_delta: None,
            entry_gamma: None,
            entry_theta: None,
            entry_vega: None,
            entry_source: None,
            exit_source: None,
        }
    }

    #[test]
    fn structured_result_debit_trade_and_calendar_iv_from_legs() {
        let mut res = sample_result(
            StructureKind::Calendar,
            TradeDirection::Long,
            dec!(400),
            dec!(550),
            Some(dec!(400)),
            None,
        );
        let front = res.front_expiry.unwrap();
        let back = NaiveDate::from_ymd_opt(2025, 3, 21).unwrap();
        res.back_expiry = Some(back);
        res.legs = vec![
            leg_record(
                front,
                CallPut::Call,
                LegPosition::Short,
                Some(0.60),
                Some(0.30),
            ),
            leg_record(
                back,
                CallPut::Call,
                LegPosition::Long,
                Some(0.40),
                Some(0.30),
            ),
        ];

        assert_eq!(res.entry_cash_flow(), dec!(-400));
        assert_eq!(res.exit_cash_flow(), dec!(550));
        assert_eq!(
            res.try_capital_required().unwrap().initial_requirement,
            dec!(400)
        );
        assert_eq!(res.max_loss(), None);
        let entry_iv = res.entry_iv().unwrap();
        let exit_iv = res.exit_iv().unwrap();
        assert_eq!(entry_iv.primary, 0.60);
        assert!((entry_iv.ratio.unwrap() - 1.5).abs() < 1e-12);
        assert!((res.entry_iv_ratio().unwrap() - 1.5).abs() < 1e-12);
        assert_eq!(exit_iv.primary, 0.30);
        assert!((exit_iv.ratio.unwrap() - 1.0).abs() < 1e-12);
        let iv_chg = res.iv_change().unwrap();
        assert!((iv_chg.primary_change - (-50.0)).abs() < 1e-12);
        assert!((iv_chg.ratio_change.unwrap() - (-100.0 / 3.0)).abs() < 1e-12);
        assert!(res.is_winner());

        // Missing/non-finite back exit IV forces both entry_iv() and exit_iv() to apples-to-apples single IV,
        // while entry_iv_ratio() remains available for entry-time traded-legs filtering.
        res.legs[1].exit_iv = Some(f64::NAN);
        let entry_single = res.entry_iv().unwrap();
        let exit_single = res.exit_iv().unwrap();
        assert_eq!(entry_single.ratio, None);
        assert_eq!(exit_single.ratio, None);
        assert_eq!(entry_single.primary, 0.45);
        assert_eq!(exit_single.primary, 0.30);
        assert_eq!(res.iv_change().unwrap().ratio_change, None);
        assert!((res.entry_iv_ratio().unwrap() - 1.5).abs() < 1e-12);
    }

    #[test]
    fn structured_result_edge_cases_and_idempotent_costs_with_hedge() {
        use crate::hedging::HedgePosition;

        // entry_net_cost == 0 and theoretical_max_loss == Some(0)
        let mut zero_basis = sample_result(
            StructureKind::Butterfly,
            TradeDirection::Long,
            dec!(0),
            dec!(50),
            Some(dec!(0)),
            Some(dec!(0)),
        );
        zero_basis.apply_costs(TradingCost::zero());
        assert_eq!(zero_basis.pnl, PerContract::new(dec!(50)));
        assert_eq!(zero_basis.pnl_pct, dec!(0));
        assert_eq!(zero_basis.ret_on_max_loss_pct, None);
        assert!(zero_basis.cost_summary().is_none());

        zero_basis.apply_costs(TradingCost::slippage(dec!(10), TradeSide::RoundTrip));
        assert_eq!(zero_basis.gross_pnl, PerContract::new(dec!(50)));
        assert_eq!(zero_basis.trading_costs, PerContract::new(dec!(10)));
        assert_eq!(zero_basis.pnl, PerContract::new(dec!(40)));
        assert_eq!(zero_basis.pnl_pct, dec!(0));
        assert_eq!(zero_basis.ret_on_max_loss_pct, None);

        // Double apply_costs is idempotent and updates total_pnl_with_hedge when hedge_pnl is set.
        let mut res = sample_result(
            StructureKind::IronButterfly,
            TradeDirection::Short,
            dec!(-800),
            dec!(-500),
            Some(dec!(200)),
            Some(dec!(200)),
        );
        res.apply_hedge_results(
            HedgePosition::new(),
            PerContract::new(dec!(25)),
            PerContract::new(dec!(325)),
            None,
        );
        res.apply_costs(TradingCost::slippage(dec!(20), TradeSide::RoundTrip));
        assert_eq!(res.gross_pnl, PerContract::new(dec!(300)));
        assert_eq!(res.pnl, PerContract::new(dec!(280)));
        assert_eq!(
            res.total_pnl_with_hedge,
            Some(dec!(305)).map(PerContract::new)
        );
        assert_eq!(res.ret_on_max_loss_pct, Some(dec!(140)));

        // Re-applying costs uses preserved gross_pnl rather than subtracting twice.
        res.apply_costs(TradingCost::slippage(dec!(30), TradeSide::RoundTrip));
        assert_eq!(res.gross_pnl, PerContract::new(dec!(300)));
        assert_eq!(res.trading_costs, PerContract::new(dec!(30)));
        assert_eq!(res.pnl, PerContract::new(dec!(270)));
        assert_eq!(
            res.total_pnl_with_hedge,
            Some(dec!(295)).map(PerContract::new)
        );
        assert_eq!(res.pnl_pct, dec!(33.75)); // 270 / 800 * 100
        assert_eq!(res.ret_on_max_loss_pct, Some(dec!(135))); // 270 / 200 * 100
        assert_eq!(res.cost_summary().unwrap().gross_pnl, dec!(300));
    }

    #[test]
    fn structured_result_apply_costs_subtracts_hedge_cost_and_checks_unbounded_spot() {
        use crate::hedging::{HedgeAction, HedgePosition};

        let mut position = HedgePosition::new();
        position.add_hedge(HedgeAction {
            timestamp: Utc.with_ymd_and_hms(2025, 2, 12, 15, 0, 0).unwrap(),
            shares: -20,
            spot_price: 100.0,
            delta_before: 0.20,
            delta_after: 0.0,
            cost: dec!(5),
        });
        assert_eq!(position.total_cost, dec!(5));

        let mut res = sample_result(
            StructureKind::IronButterfly,
            TradeDirection::Short,
            dec!(-800),
            dec!(-500),
            Some(dec!(200)),
            Some(dec!(200)),
        );
        // gross = 300, hedge_pnl = 25, hedge_cost = 5 => total_pnl_with_hedge = 320
        res.apply_hedge_results(
            position,
            PerContract::new(dec!(25)),
            PerContract::new(dec!(320)),
            None,
        );
        res.apply_costs(TradingCost::slippage(dec!(20), TradeSide::RoundTrip));
        assert_eq!(res.pnl, PerContract::new(dec!(280)));
        assert_eq!(
            res.total_pnl_with_hedge,
            Some(dec!(300)).map(PerContract::new)
        ); // 280 + 25 - 5

        // Re-apply idempotently with different cost.
        res.apply_costs(TradingCost::slippage(dec!(30), TradeSide::RoundTrip));
        assert_eq!(res.pnl, PerContract::new(dec!(270)));
        assert_eq!(
            res.total_pnl_with_hedge,
            Some(dec!(290)).map(PerContract::new)
        ); // 270 + 25 - 5

        // try_capital_required returns None on zero/non-finite spot for short unbounded trades.
        for kind in [
            StructureKind::Straddle,
            StructureKind::Strangle,
            StructureKind::Calendar,
            StructureKind::CalendarStraddle,
        ] {
            let mut unbounded = sample_result(
                kind,
                TradeDirection::Short,
                dec!(-400),
                dec!(-200),
                Some(dec!(2500)),
                None,
            );
            unbounded.spot_at_entry = 0.0;
            assert!(unbounded.try_capital_required().is_none());
            unbounded.spot_at_entry = f64::NAN;
            assert!(unbounded.try_capital_required().is_none());
            unbounded.spot_at_entry = 100.0;
            assert!(unbounded.try_capital_required().is_some());
        }

        // Defined-risk short iron butterfly still succeeds with spot = 0 when capital is known.
        let mut defined = sample_result(
            StructureKind::IronButterfly,
            TradeDirection::Short,
            dec!(-800),
            dec!(-500),
            Some(dec!(200)),
            Some(dec!(200)),
        );
        defined.spot_at_entry = 0.0;
        assert!(defined.try_capital_required().is_some());

        // Missing capital_required_val returns None from try_capital_required() and return_on_capital(),
        // while to_accounting() keeps the trade with capital_required = None (no credit fallback, no dropped trade).
        defined.capital_required_val = None;
        assert!(defined.try_capital_required().is_none());
        assert_eq!(defined.return_on_capital(), None);
        let acct = defined.to_accounting();
        assert!(acct.capital_required.is_none());
        assert_eq!(acct.return_on_capital, None);
        assert_eq!(acct.return_on_basis(ReturnBasis::Premium), Some(0.375));
    }

    #[test]
    fn trade_result_gross_identity_for_long_and_short_structured_results() {
        let assert_gross = |label: &str, r: &dyn TradeResult, expected_entry_sign: i8| {
            if expected_entry_sign > 0 {
                assert!(
                    r.entry_cost() > Decimal::ZERO,
                    "{label}: entry_cost must be > 0"
                );
            } else {
                assert!(
                    r.entry_cost() < Decimal::ZERO,
                    "{label}: entry_cost must be < 0"
                );
            }
            assert_eq!(
                r.exit_value() - r.entry_cost(),
                r.pnl(),
                "{label}: gross identity exit_value - entry_cost == pnl"
            );
        };

        let long_res = sample_result(
            StructureKind::Straddle,
            TradeDirection::Long,
            dec!(400),
            dec!(550),
            Some(dec!(400)),
            Some(dec!(400)),
        );
        let short_res = sample_result(
            StructureKind::Straddle,
            TradeDirection::Short,
            dec!(-400),
            dec!(-250),
            Some(dec!(2500)),
            None,
        );
        assert_gross("structured long", &long_res, 1);
        assert_gross("structured short", &short_res, -1);
    }
}
