//! Strategy-agnostic result views for library and FFI consumers (e.g. Python).

use cs_domain::decimal_to_f64;
use cs_domain::trade::LegPosition;
use cs_domain::{LegExecutionRecord, PriceSource, StructuredTradeResult};
use rust_decimal::Decimal;

fn checked_field(value: Decimal, field: &str) -> Result<f64, String> {
    decimal_to_f64(value).ok_or_else(|| format!("non-finite or unrepresentable {field}: {value}"))
}

fn opt_decimal_to_f64(value: Option<Decimal>, field: &str) -> Result<Option<f64>, String> {
    value.map(|d| checked_field(d, field)).transpose()
}

fn opt_finite(value: Option<f64>) -> Option<f64> {
    value.filter(|v| v.is_finite())
}

fn price_source_str(source: Option<PriceSource>) -> Option<String> {
    source.map(|s| format!("{s:?}"))
}

/// Strategy-agnostic per-leg execution view carrying raw prices, IVs, and
/// unsigned per-share entry Greeks (`None` when unavailable or non-finite).
#[derive(Debug, Clone, PartialEq)]
pub struct LegExecutionView {
    pub symbol: String,
    pub strike: f64,
    pub expiration: String,
    pub option_type: String,
    pub position: String,
    pub entry_price: f64,
    pub exit_price: f64,
    pub entry_iv: Option<f64>,
    pub exit_iv: Option<f64>,
    /// Raw unsigned per-share option delta at entry (`None` when IV solve failed or non-finite).
    pub entry_delta: Option<f64>,
    /// Raw unsigned per-share option gamma at entry (`None` when IV solve failed or non-finite).
    pub entry_gamma: Option<f64>,
    /// Raw unsigned per-share option theta at entry (`None` when IV solve failed or non-finite).
    pub entry_theta: Option<f64>,
    /// Raw unsigned per-share option vega at entry (`None` when IV solve failed or non-finite).
    pub entry_vega: Option<f64>,
    pub entry_source: Option<String>,
    pub exit_source: Option<String>,
}

impl LegExecutionView {
    pub fn try_from_record(leg: &LegExecutionRecord) -> Result<Self, String> {
        Ok(Self {
            symbol: leg.symbol.clone(),
            strike: checked_field(leg.strike.value(), "leg.strike")?,
            expiration: leg.expiration.to_string(),
            option_type: leg.option_type.as_str().to_string(),
            position: match leg.position {
                LegPosition::Long => "long".to_string(),
                LegPosition::Short => "short".to_string(),
            },
            entry_price: checked_field(leg.entry_price.value(), "leg.entry_price")?,
            exit_price: checked_field(leg.exit_price.value(), "leg.exit_price")?,
            entry_iv: opt_finite(leg.entry_iv),
            exit_iv: opt_finite(leg.exit_iv),
            entry_delta: opt_finite(leg.entry_delta),
            entry_gamma: opt_finite(leg.entry_gamma),
            entry_theta: opt_finite(leg.entry_theta),
            entry_vega: opt_finite(leg.entry_vega),
            entry_source: price_source_str(leg.entry_source),
            exit_source: price_source_str(leg.exit_source),
        })
    }
}

/// Strategy-agnostic completed-trade view for Python and other FFI callers.
///
/// Omits constant/redundant fields (`pnl_per_contract`, `success`, `failure_reason`)
/// because executed trades in `BacktestResult.results` are always successful
/// (drops are routed separately to `dropped_events`).
#[derive(Debug, Clone, PartialEq)]
pub struct TradeResultView {
    pub signal_name: String,
    pub vehicle_id: String,
    pub structure_kind: String,
    pub direction: String,
    pub option_type: String,
    pub symbol: String,
    pub earnings_date: Option<String>,
    pub earnings_time: Option<String>,
    pub entry_time: String,
    pub exit_time: String,
    pub center_strike: Option<f64>,
    pub lower_strike: Option<f64>,
    pub upper_strike: Option<f64>,
    pub front_expiry: Option<String>,
    pub back_expiry: Option<String>,
    pub entry_net_cost: f64,
    pub exit_net_cost: f64,
    pub capital_required: Option<f64>,
    pub pnl: f64,
    pub pnl_pct: f64,
    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,
    pub iv_entry: Option<f64>,
    pub iv_exit: Option<f64>,
    pub iv_change: Option<f64>,
    /// Front/back entry IV ratio for multi-expiry structures (delegates to `StructuredTradeResult::entry_iv_ratio`).
    pub entry_iv_ratio: Option<f64>,
    pub delta_pnl: Option<f64>,
    pub gamma_pnl: Option<f64>,
    pub theta_pnl: Option<f64>,
    pub vega_pnl: Option<f64>,
    pub unexplained_pnl: Option<f64>,
    pub spot_at_entry: f64,
    pub spot_at_exit: f64,
    pub legs: Vec<LegExecutionView>,
}

impl TradeResultView {
    pub fn try_from_structured(r: &StructuredTradeResult) -> Result<Self, String> {
        if r.legs.is_empty() {
            return Err("trade result has no legs".to_string());
        }
        if !r.spot_at_entry.is_finite() || !r.spot_at_exit.is_finite() {
            return Err("spot_at_entry and spot_at_exit must be finite".to_string());
        }
        let legs = r
            .legs
            .iter()
            .map(LegExecutionView::try_from_record)
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            signal_name: r.signal_name.clone(),
            vehicle_id: r.vehicle_id.clone(),
            structure_kind: r.structure_kind.as_str().to_string(),
            direction: format!("{:?}", r.direction).to_lowercase(),
            option_type: r.option_type.as_str().to_string(),
            symbol: r.symbol.clone(),
            earnings_date: r.earnings_date.map(|d| d.to_string()),
            earnings_time: r.earnings_time.map(|t| format!("{t:?}")),
            entry_time: r.entry_time.to_rfc3339(),
            exit_time: r.exit_time.to_rfc3339(),
            center_strike: opt_decimal_to_f64(r.center_strike.map(|s| s.value()), "center_strike")?,
            lower_strike: opt_decimal_to_f64(r.lower_strike.map(|s| s.value()), "lower_strike")?,
            upper_strike: opt_decimal_to_f64(r.upper_strike.map(|s| s.value()), "upper_strike")?,
            front_expiry: r.front_expiry.map(|d| d.to_string()),
            back_expiry: r.back_expiry.map(|d| d.to_string()),
            entry_net_cost: checked_field(r.entry_net_cost.value(), "entry_net_cost")?,
            exit_net_cost: checked_field(r.exit_net_cost.value(), "exit_net_cost")?,
            capital_required: opt_decimal_to_f64(
                r.capital_required_val.map(|v| v.value()),
                "capital_required_val",
            )?,
            pnl: checked_field(r.pnl.value(), "pnl")?,
            pnl_pct: checked_field(r.pnl_pct, "pnl_pct")?,
            net_delta: opt_finite(r.net_delta),
            net_gamma: opt_finite(r.net_gamma),
            net_theta: opt_finite(r.net_theta),
            net_vega: opt_finite(r.net_vega),
            iv_entry: opt_finite(r.iv_entry),
            iv_exit: opt_finite(r.iv_exit),
            iv_change: opt_finite(r.iv_change),
            entry_iv_ratio: opt_finite(r.entry_iv_ratio()),
            delta_pnl: opt_decimal_to_f64(r.delta_pnl.map(|v| v.value()), "delta_pnl")?,
            gamma_pnl: opt_decimal_to_f64(r.gamma_pnl.map(|v| v.value()), "gamma_pnl")?,
            theta_pnl: opt_decimal_to_f64(r.theta_pnl.map(|v| v.value()), "theta_pnl")?,
            vega_pnl: opt_decimal_to_f64(r.vega_pnl.map(|v| v.value()), "vega_pnl")?,
            unexplained_pnl: opt_decimal_to_f64(
                r.unexplained_pnl.map(|v| v.value()),
                "unexplained_pnl",
            )?,
            spot_at_entry: r.spot_at_entry,
            spot_at_exit: r.spot_at_exit,
            legs,
        })
    }

    pub fn is_winner(&self) -> bool {
        self.pnl > 0.0
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone, Utc};
    use cs_domain::{
        CallPut, EarningsTime, LegSources, Strike, StructureKind, SurfaceFeatureSnapshot,
        TradeDirection,
    };
    use cs_domain::{PerContract, PerShare};
    use std::collections::BTreeSet;

    fn make_leg(
        strike: i64,
        expiration: NaiveDate,
        option_type: CallPut,
        position: LegPosition,
        entry_iv: Option<f64>,
        greeks: Option<(f64, f64, f64, f64)>,
    ) -> LegExecutionRecord {
        LegExecutionRecord {
            symbol: "AAPL".into(),
            strike: Strike::new(Decimal::from(strike)).unwrap(),
            expiration,
            option_type,
            position,
            qty: std::num::NonZeroU32::MIN,
            entry_price: PerShare::new(Decimal::new(300, 2)),
            exit_price: PerShare::new(Decimal::new(200, 2)),
            entry_iv,
            exit_iv: Some(0.30),
            entry_delta: greeks.map(|g| g.0),
            entry_gamma: greeks.map(|g| g.1),
            entry_theta: greeks.map(|g| g.2),
            entry_vega: greeks.map(|g| g.3),
            entry_source: Some(PriceSource::Print),
            exit_source: Some(PriceSource::Print),
        }
    }

    pub(crate) fn make_result(
        kind: StructureKind,
        direction: TradeDirection,
        legs: Vec<LegExecutionRecord>,
        front_expiry: Option<NaiveDate>,
        back_expiry: Option<NaiveDate>,
        earnings_date: Option<NaiveDate>,
    ) -> StructuredTradeResult {
        StructuredTradeResult {
            signal_name: "pre_earnings".into(),
            vehicle_id: "test-vehicle".into(),
            structure_kind: kind,
            direction,
            option_type: CallPut::Call,
            symbol: "AAPL".into(),
            earnings_date,
            earnings_time: earnings_date.map(|_| EarningsTime::AfterMarketClose),
            entry_time: Utc.with_ymd_and_hms(2025, 2, 11, 14, 35, 0).unwrap(),
            exit_time: Utc.with_ymd_and_hms(2025, 2, 13, 20, 55, 0).unwrap(),
            n_legs: legs.len(),
            center_strike: Some(Strike::new(Decimal::from(100)).unwrap()),
            lower_strike: None,
            upper_strike: None,
            front_expiry,
            back_expiry,
            wing_width_abs: None,
            wing_width_pct_spot: None,
            is_asymmetric_wings: false,
            surface_features: SurfaceFeatureSnapshot::default(),
            iv_entry: Some(0.42),
            iv_exit: Some(0.30),
            iv_change: Some(-0.12),
            spot_at_entry: 100.0,
            spot_at_exit: 101.0,
            spot_ret_pct: Some(1.0),
            is_0dte_exit: false,
            entry_net_cost: PerContract::new(Decimal::from(200)),
            exit_net_cost: PerContract::new(Decimal::from(250)),
            capital_required_val: Some(PerContract::new(Decimal::from(200))),
            theoretical_max_loss: None,
            has_static_arb_violation: false,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            entry_surface_time: None,
            exit_surface_time: None,
            legs,
            net_delta: Some(0.05),
            net_gamma: Some(0.01),
            net_theta: Some(-0.04),
            net_vega: Some(0.03),
            front_vega: None,
            back_vega: None,
            weighted_vega: None,
            gamma_1pct_delta_drift: None,
            vega_pct_spot: None,
            theta_pct_spot: None,
            gross_pnl: PerContract::new(Decimal::from(50)),
            trading_costs: PerContract::new(Decimal::ZERO),
            pnl: PerContract::new(Decimal::from(50)),
            pnl_pct: Decimal::from(25),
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
    fn converts_long_and_short_calendars_with_front_over_back_iv_ratio_and_raw_leg_greeks() {
        let front = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let back = NaiveDate::from_ymd_opt(2025, 3, 21).unwrap();
        let ed = NaiveDate::from_ymd_opt(2025, 2, 12).unwrap();

        let long_cal = make_result(
            StructureKind::Calendar,
            TradeDirection::Long,
            vec![
                make_leg(
                    100,
                    front,
                    CallPut::Call,
                    LegPosition::Short,
                    Some(0.50),
                    Some((0.52, 0.04, -0.15, 0.08)),
                ),
                make_leg(
                    100,
                    back,
                    CallPut::Call,
                    LegPosition::Long,
                    Some(0.35),
                    Some((0.55, 0.02, -0.08, 0.14)),
                ),
            ],
            Some(front),
            Some(back),
            Some(ed),
        );
        let view = TradeResultView::try_from_structured(&long_cal).unwrap();
        assert_eq!(view.structure_kind, "calendar");
        assert_eq!(view.direction, "long");
        assert_eq!(view.front_expiry.as_deref(), Some("2025-02-21"));
        assert_eq!(view.back_expiry.as_deref(), Some("2025-03-21"));
        assert_eq!(view.earnings_date.as_deref(), Some("2025-02-12"));
        assert_eq!(view.earnings_time.as_deref(), Some("AfterMarketClose"));
        assert!((view.entry_iv_ratio.unwrap() - (0.50 / 0.35)).abs() < 1e-12);
        assert_eq!(view.legs[0].position, "short");
        assert_eq!(view.legs[0].entry_delta, Some(0.52));
        assert_eq!(view.legs[0].entry_vega, Some(0.08));
        assert_eq!(view.legs[1].position, "long");
        assert_eq!(view.legs[1].entry_delta, Some(0.55));
        assert!(view.is_winner());

        // Short calendar keeps front/back ratio (same ordering as StructuredTradeResult::entry_iv_ratio).
        let short_cal = make_result(
            StructureKind::Calendar,
            TradeDirection::Short,
            vec![
                make_leg(
                    100,
                    front,
                    CallPut::Call,
                    LegPosition::Long,
                    Some(0.50),
                    None,
                ),
                make_leg(
                    100,
                    back,
                    CallPut::Call,
                    LegPosition::Short,
                    Some(0.35),
                    None,
                ),
            ],
            Some(front),
            Some(back),
            None,
        );
        let short_view = TradeResultView::try_from_structured(&short_cal).unwrap();
        assert_eq!(short_view.direction, "short");
        assert_eq!(short_view.earnings_date, None);
        assert_eq!(short_view.earnings_time, None);
        assert!((short_view.entry_iv_ratio.unwrap() - (0.50 / 0.35)).abs() < 1e-12);
        assert_eq!(short_view.legs[0].entry_delta, None);
    }

    #[test]
    fn converts_straddles_and_iron_butterflies_and_filters_non_finite_values() {
        let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let straddle = make_result(
            StructureKind::Straddle,
            TradeDirection::Short,
            vec![
                make_leg(
                    100,
                    exp,
                    CallPut::Call,
                    LegPosition::Short,
                    Some(0.45),
                    Some((0.50, 0.03, -0.10, f64::NAN)),
                ),
                make_leg(
                    100,
                    exp,
                    CallPut::Put,
                    LegPosition::Short,
                    Some(f64::INFINITY),
                    Some((-0.50, 0.03, -0.09, 0.12)),
                ),
            ],
            Some(exp),
            None,
            None,
        );
        let s_view = TradeResultView::try_from_structured(&straddle).unwrap();
        assert_eq!(s_view.structure_kind, "straddle");
        assert_eq!(s_view.legs.len(), 2);
        assert_eq!(s_view.entry_iv_ratio, None);
        assert_eq!(s_view.legs[0].entry_vega, None);
        assert_eq!(s_view.legs[1].entry_iv, None);

        let ib = make_result(
            StructureKind::IronButterfly,
            TradeDirection::Short,
            vec![
                make_leg(
                    100,
                    exp,
                    CallPut::Call,
                    LegPosition::Short,
                    Some(0.45),
                    None,
                ),
                make_leg(100, exp, CallPut::Put, LegPosition::Short, Some(0.44), None),
                make_leg(110, exp, CallPut::Call, LegPosition::Long, Some(0.35), None),
                make_leg(90, exp, CallPut::Put, LegPosition::Long, Some(0.38), None),
            ],
            Some(exp),
            None,
            None,
        );
        let ib_view = TradeResultView::try_from_structured(&ib).unwrap();
        assert_eq!(ib_view.structure_kind, "iron_butterfly");
        assert_eq!(ib_view.legs.len(), 4);
    }

    #[test]
    fn rejects_empty_legs_and_non_finite_spots() {
        let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let empty = make_result(
            StructureKind::Straddle,
            TradeDirection::Long,
            Vec::new(),
            Some(exp),
            None,
            None,
        );
        assert!(TradeResultView::try_from_structured(&empty).is_err());

        let mut bad_spot = make_result(
            StructureKind::Straddle,
            TradeDirection::Long,
            vec![make_leg(
                100,
                exp,
                CallPut::Call,
                LegPosition::Long,
                Some(0.4),
                None,
            )],
            Some(exp),
            None,
            None,
        );
        bad_spot.spot_at_entry = f64::NAN;
        assert!(TradeResultView::try_from_structured(&bad_spot).is_err());
    }
}
