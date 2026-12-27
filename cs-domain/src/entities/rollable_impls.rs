//! RollableTrade implementations for core trade types

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;

use crate::entities::*;
use crate::ports::TradeFactory;
use crate::trade::{CompositeIV, RollableTrade, TradeConstructionError, TradeResult};

// ============================================================================
// LongStraddle
// ============================================================================

#[async_trait]
impl RollableTrade for LongStraddle {
    type Result = StraddleResult;

    async fn create(
        factory: &dyn TradeFactory,
        symbol: &str,
        dt: DateTime<Utc>,
        min_expiration: NaiveDate,
    ) -> Result<Self, TradeConstructionError> {
        factory
            .create_atm_straddle(symbol, dt, min_expiration)
            .await
            .map_err(|e| TradeConstructionError::FactoryError(e.to_string()))
    }

    fn expiration(&self) -> NaiveDate {
        self.expiration()
    }

    fn strike(&self) -> Decimal {
        self.strike().value()
    }

    fn symbol(&self) -> &str {
        self.symbol()
    }
}

impl TradeResult for StraddleResult {
    fn symbol(&self) -> &str {
        &self.symbol
    }

    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn entry_cost(&self) -> Decimal {
        self.entry_debit
    }

    fn exit_value(&self) -> Decimal {
        self.exit_credit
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
        self.iv_entry.map(CompositeIV::single)
    }

    fn exit_iv(&self) -> Option<CompositeIV> {
        self.iv_exit.map(CompositeIV::single)
    }

    // iv_change() uses default trait implementation (computed from entry/exit)

    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }

    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }

    fn hedge_position(&self) -> Option<&crate::hedging::HedgePosition> {
        self.hedge_position.as_ref()
    }

    fn apply_hedge_results(
        &mut self,
        position: crate::hedging::HedgePosition,
        hedge_pnl: Decimal,
        total_pnl: Decimal,
        attribution: Option<crate::PositionAttribution>,
    ) {
        self.hedge_position = Some(position);
        self.hedge_pnl = Some(hedge_pnl);
        self.total_pnl_with_hedge = Some(total_pnl);
        self.position_attribution = attribution;
    }
}

// ============================================================================
// CalendarSpread
// ============================================================================

#[async_trait]
impl RollableTrade for CalendarSpread {
    type Result = CalendarSpreadResult;

    async fn create(
        factory: &dyn TradeFactory,
        symbol: &str,
        dt: DateTime<Utc>,
        _min_expiration: NaiveDate,
    ) -> Result<Self, TradeConstructionError> {
        // Use default DTE ranges for calendar spread
        // Short: 0-45 DTE, Long: 45+ DTE (typical pre-earnings calendar)
        // Note: These can be parameterized in future via campaign configuration
        factory
            .create_calendar_spread(
                symbol,
                dt,
                0,                                   // min_short_dte
                45,                                  // max_short_dte
                45,                                  // min_long_dte (must be >= max_short_dte)
                crate::value_objects::CallPut::Call, // Default to Call; can be parameterized
            )
            .await
            .map_err(|e| TradeConstructionError::FactoryError(e.to_string()))
    }

    fn expiration(&self) -> NaiveDate {
        self.short_leg.expiration // Roll based on short leg
    }

    fn strike(&self) -> Decimal {
        self.short_leg.strike.value()
    }

    fn symbol(&self) -> &str {
        &self.short_leg.symbol
    }
}

impl TradeResult for CalendarSpreadResult {
    fn symbol(&self) -> &str {
        &self.symbol
    }

    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn entry_cost(&self) -> Decimal {
        self.entry_cost
    }

    fn exit_value(&self) -> Decimal {
        self.exit_value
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
        // Net delta = long_delta - short_delta (since we're short the near leg)
        match (self.long_delta, self.short_delta) {
            (Some(long), Some(short)) => Some(long - short),
            _ => None,
        }
    }

    fn net_gamma(&self) -> Option<f64> {
        // Net gamma = long_gamma - short_gamma
        match (self.long_gamma, self.short_gamma) {
            (Some(long), Some(short)) => Some(long - short),
            _ => None,
        }
    }

    /// Short and long leg IVs at entry: primary is the short (earnings)
    /// leg, ratio short / long. The default None made campaign sessions
    /// report no IV and entry-IV hedging fail on every calendar (RS-4.7).
    fn entry_iv(&self) -> Option<CompositeIV> {
        Some(CompositeIV::calendar(
            self.iv_short_entry?,
            self.iv_long_entry?,
        ))
    }

    fn exit_iv(&self) -> Option<CompositeIV> {
        Some(CompositeIV::calendar(
            self.iv_short_exit?,
            self.iv_long_exit?,
        ))
    }

    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }

    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }

    fn hedge_position(&self) -> Option<&crate::hedging::HedgePosition> {
        self.hedge_position.as_ref()
    }

    fn apply_hedge_results(
        &mut self,
        position: crate::hedging::HedgePosition,
        hedge_pnl: Decimal,
        total_pnl: Decimal,
        attribution: Option<crate::PositionAttribution>,
    ) {
        self.hedge_position = Some(position);
        self.hedge_pnl = Some(hedge_pnl);
        self.total_pnl_with_hedge = Some(total_pnl);
        self.position_attribution = attribution;
    }
}

// ============================================================================
// IronButterfly
// ============================================================================

#[async_trait]
impl RollableTrade for IronButterfly {
    type Result = IronButterflyResult;

    async fn create(
        factory: &dyn TradeFactory,
        symbol: &str,
        dt: DateTime<Utc>,
        min_expiration: NaiveDate,
    ) -> Result<Self, TradeConstructionError> {
        // Use default wing width of $10 for iron butterfly
        // Note: This can be parameterized in future via campaign configuration
        factory
            .create_iron_butterfly(
                symbol,
                dt,
                min_expiration,
                Decimal::new(10, 0), // $10 wing width
            )
            .await
            .map_err(|e| TradeConstructionError::FactoryError(e.to_string()))
    }

    fn expiration(&self) -> NaiveDate {
        self.expiration()
    }

    fn strike(&self) -> Decimal {
        self.center_strike().value()
    }

    fn symbol(&self) -> &str {
        self.symbol()
    }
}

impl TradeResult for IronButterflyResult {
    fn symbol(&self) -> &str {
        &self.symbol
    }

    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn entry_cost(&self) -> Decimal {
        // entry_credit is signed (+credit for short, -debit for long); negate to signed cost.
        -self.entry_credit
    }

    fn exit_value(&self) -> Decimal {
        // Short pays exit_cost to close (-exit_cost); long receives exit_cost (+exit_cost).
        match self.direction {
            IronButterflyDirection::Short => -self.exit_cost,
            IronButterflyDirection::Long => self.exit_cost,
        }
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
        self.iv_entry.map(CompositeIV::single)
    }

    fn exit_iv(&self) -> Option<CompositeIV> {
        self.iv_exit.map(CompositeIV::single)
    }

    // iv_change() uses default trait implementation (computed from entry/exit)
    // Note: This replaces the previous iv_crush field usage

    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }

    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }

    fn hedge_position(&self) -> Option<&crate::hedging::HedgePosition> {
        self.hedge_position.as_ref()
    }

    fn apply_hedge_results(
        &mut self,
        position: crate::hedging::HedgePosition,
        hedge_pnl: Decimal,
        total_pnl: Decimal,
        attribution: Option<crate::PositionAttribution>,
    ) {
        self.hedge_position = Some(position);
        self.hedge_pnl = Some(hedge_pnl);
        self.total_pnl_with_hedge = Some(total_pnl);
        self.position_attribution = attribution;
    }
}

// ============================================================================
// CalendarStraddle
// ============================================================================

impl TradeResult for CalendarStraddleResult {
    fn symbol(&self) -> &str {
        &self.symbol
    }

    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn entry_cost(&self) -> Decimal {
        self.entry_cost
    }

    fn exit_value(&self) -> Decimal {
        self.exit_value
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

    /// Short and long IVs at entry, as for the calendar spread (RS-4.7)
    fn entry_iv(&self) -> Option<CompositeIV> {
        Some(CompositeIV::calendar(
            self.short_iv_entry?,
            self.long_iv_entry?,
        ))
    }

    fn exit_iv(&self) -> Option<CompositeIV> {
        Some(CompositeIV::calendar(
            self.short_iv_exit?,
            self.long_iv_exit?,
        ))
    }

    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }

    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }

    fn hedge_position(&self) -> Option<&crate::hedging::HedgePosition> {
        self.hedge_position.as_ref()
    }

    fn apply_hedge_results(
        &mut self,
        position: crate::hedging::HedgePosition,
        hedge_pnl: Decimal,
        total_pnl: Decimal,
        attribution: Option<crate::PositionAttribution>,
    ) {
        self.hedge_position = Some(position);
        self.hedge_pnl = Some(hedge_pnl);
        self.total_pnl_with_hedge = Some(total_pnl);
        self.position_attribution = attribution;
    }
}

// ============================================================================
// Strangle
// ============================================================================

#[async_trait]
impl RollableTrade for Strangle {
    type Result = StrangleResult;

    async fn create(
        factory: &dyn TradeFactory,
        symbol: &str,
        dt: DateTime<Utc>,
        min_expiration: NaiveDate,
    ) -> Result<Self, TradeConstructionError> {
        // Use 25-delta strangle configuration
        let config = crate::value_objects::MultiLegStrategyConfig::strangle_delta(0.25);
        factory
            .create_strangle(symbol, dt, min_expiration, &config)
            .await
            .map_err(|e| TradeConstructionError::FactoryError(e.to_string()))
    }

    fn expiration(&self) -> NaiveDate {
        self.expiration()
    }

    fn strike(&self) -> Decimal {
        // Use call strike as representative strike
        self.call_leg.strike.value()
    }

    fn symbol(&self) -> &str {
        self.symbol()
    }
}

// ============================================================================
// Butterfly
// ============================================================================

#[async_trait]
impl RollableTrade for Butterfly {
    type Result = ButterflyResult;

    async fn create(
        factory: &dyn TradeFactory,
        symbol: &str,
        dt: DateTime<Utc>,
        min_expiration: NaiveDate,
    ) -> Result<Self, TradeConstructionError> {
        // Use 25-delta butterfly configuration
        let config = crate::value_objects::MultiLegStrategyConfig::butterfly_delta(0.25);
        factory
            .create_butterfly(symbol, dt, min_expiration, &config)
            .await
            .map_err(|e| TradeConstructionError::FactoryError(e.to_string()))
    }

    fn expiration(&self) -> NaiveDate {
        self.short_call.expiration
    }

    fn strike(&self) -> Decimal {
        self.short_call.strike.value()
    }

    fn symbol(&self) -> &str {
        self.symbol()
    }
}

// ============================================================================
// Condor
// ============================================================================

#[async_trait]
impl RollableTrade for Condor {
    type Result = CondorResult;

    async fn create(
        factory: &dyn TradeFactory,
        symbol: &str,
        dt: DateTime<Utc>,
        min_expiration: NaiveDate,
    ) -> Result<Self, TradeConstructionError> {
        // Use 10/20-delta condor configuration
        let config = crate::value_objects::MultiLegStrategyConfig::condor_delta(0.10, 0.20);
        factory
            .create_condor(symbol, dt, min_expiration, &config)
            .await
            .map_err(|e| TradeConstructionError::FactoryError(e.to_string()))
    }

    fn expiration(&self) -> NaiveDate {
        self.near_call.expiration
    }

    fn strike(&self) -> Decimal {
        self.near_call.strike.value()
    }

    fn symbol(&self) -> &str {
        self.symbol()
    }
}

// ============================================================================
// IronCondor
// ============================================================================

#[async_trait]
impl RollableTrade for IronCondor {
    type Result = IronCondorResult;

    async fn create(
        factory: &dyn TradeFactory,
        symbol: &str,
        dt: DateTime<Utc>,
        min_expiration: NaiveDate,
    ) -> Result<Self, TradeConstructionError> {
        // Use 10/20-delta iron condor configuration
        let config = crate::value_objects::MultiLegStrategyConfig::iron_condor_delta(0.10, 0.20);
        factory
            .create_iron_condor(symbol, dt, min_expiration, &config)
            .await
            .map_err(|e| TradeConstructionError::FactoryError(e.to_string()))
    }

    fn expiration(&self) -> NaiveDate {
        self.near_call.expiration
    }

    fn strike(&self) -> Decimal {
        self.near_call.strike.value()
    }

    fn symbol(&self) -> &str {
        self.symbol()
    }
}

#[cfg(test)]
mod dom14_tests {
    use super::*;
    use crate::accounting::HasAccounting;
    use crate::entities::PricingSource;
    use crate::value_objects::{
        CallPut, LegSources, Strike, StructureKind, SurfaceFeatureSnapshot, TradeDirection,
    };
    use chrono::TimeZone;
    use rust_decimal_macros::dec;
    use std::collections::BTreeSet;

    #[test]
    fn trade_result_gross_identity_across_all_nine_result_types() {
        let entry_time = Utc.with_ymd_and_hms(2025, 1, 10, 14, 35, 0).unwrap();
        let exit_time = Utc.with_ymd_and_hms(2025, 1, 15, 20, 55, 0).unwrap();
        let exp = NaiveDate::from_ymd_opt(2025, 1, 17).unwrap();
        let exp2 = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let k = Strike::new(dec!(100)).unwrap();

        let assert_gross = |label: &str, r: &dyn TradeResult, expected_entry_sign: i8| {
            if expected_entry_sign > 0 {
                assert!(
                    r.entry_cost() > Decimal::ZERO,
                    "{label}: entry_cost must be > 0"
                );
            } else if expected_entry_sign < 0 {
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

        // 1. StraddleResult (Long & Short)
        let make_straddle = |direction, entry_debit, exit_credit, pnl| StraddleResult {
            symbol: "S".into(),
            earnings_date: None,
            earnings_time: None,
            strike: k,
            expiration: exp,
            entry_time,
            call_entry_price: entry_debit / dec!(2),
            put_entry_price: entry_debit / dec!(2),
            entry_debit,
            exit_time,
            call_exit_price: exit_credit / dec!(2),
            put_exit_price: exit_credit / dec!(2),
            exit_credit,
            entry_surface_time: None,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            exit_pricing_method: PricingSource::Market,
            pnl,
            pnl_pct: dec!(25),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            iv_change: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 100.0,
            spot_at_exit: 100.0,
            spot_move: 0.0,
            spot_move_pct: 0.0,
            expected_move_pct: None,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            direction: Some(direction),
            bpr_timeline: None,
        };
        assert_gross(
            "long straddle",
            &make_straddle(StraddleDirection::Long, dec!(400), dec!(550), dec!(150)),
            1,
        );
        assert_gross(
            "short straddle",
            &make_straddle(StraddleDirection::Short, dec!(-400), dec!(-250), dec!(150)),
            -1,
        );

        // 2. CalendarSpreadResult
        let cal = crate::entities::test_fixtures::calendar_result(dec!(200), dec!(50));
        assert_gross("calendar", &cal, 1);

        // 3. CalendarStraddleResult
        let cal_straddle = CalendarStraddleResult {
            symbol: "CS".into(),
            earnings_date: None,
            earnings_time: None,
            short_strike: k,
            long_strike: k,
            short_expiry: exp,
            long_expiry: exp2,
            entry_time,
            short_call_entry: dec!(100),
            short_put_entry: dec!(100),
            long_call_entry: dec!(200),
            long_put_entry: dec!(200),
            entry_cost: dec!(200),
            exit_time,
            short_call_exit: dec!(50),
            short_put_exit: dec!(50),
            long_call_exit: dec!(175),
            long_put_exit: dec!(175),
            exit_value: dec!(250),
            entry_surface_time: None,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            pnl: dec!(50),
            pnl_pct: dec!(25),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            short_iv_entry: None,
            long_iv_entry: None,
            short_iv_exit: None,
            long_iv_exit: None,
            iv_ratio_entry: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 100.0,
            spot_at_exit: 100.0,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
        };
        assert_gross("calendar straddle", &cal_straddle, 1);

        // 4. IronButterflyResult (Short & Long + negative close cost sign preservation)
        let make_ib = |direction, entry_credit, exit_cost, pnl| IronButterflyResult {
            symbol: "IB".into(),
            earnings_date: None,
            earnings_time: None,
            direction,
            center_strike: k,
            upper_strike: Strike::new(dec!(110)).unwrap(),
            lower_strike: Strike::new(dec!(90)).unwrap(),
            expiration: exp,
            wing_width: dec!(10),
            entry_time,
            short_call_entry: dec!(300),
            short_put_entry: dec!(300),
            long_call_entry: dec!(100),
            long_put_entry: dec!(100),
            entry_credit,
            exit_time,
            short_call_exit: dec!(150),
            short_put_exit: dec!(150),
            long_call_exit: dec!(25),
            long_put_exit: dec!(25),
            exit_cost,
            entry_surface_time: None,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            pnl,
            pnl_pct: dec!(25),
            max_loss: dec!(600),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            iv_crush: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 100.0,
            spot_at_exit: 100.0,
            spot_move: 0.0,
            spot_move_pct: 0.0,
            breakeven_up: 104.0,
            breakeven_down: 96.0,
            within_breakeven: true,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
        };
        assert_gross(
            "short IB",
            &make_ib(
                IronButterflyDirection::Short,
                dec!(400),
                dec!(250),
                dec!(150),
            ),
            -1,
        );
        assert_gross(
            "long IB",
            &make_ib(
                IronButterflyDirection::Long,
                dec!(-400),
                dec!(550),
                dec!(150),
            ),
            1,
        );
        let neg_close_short_ib = make_ib(
            IronButterflyDirection::Short,
            dec!(400),
            dec!(-10),
            dec!(410),
        );
        assert_eq!(neg_close_short_ib.exit_cash_flow(), dec!(10));
        assert_gross("short IB neg close", &neg_close_short_ib, -1);

        // 5. StrangleResult (per-share raw fields -> per-contract signed trait)
        let strangle = StrangleResult {
            symbol: "ST".into(),
            earnings_date: None,
            earnings_time: None,
            call_strike: Strike::new(dec!(105)).unwrap(),
            put_strike: Strike::new(dec!(95)).unwrap(),
            expiration: exp,
            entry_time,
            call_entry_price: dec!(2),
            put_entry_price: dec!(2),
            entry_debit: dec!(4),
            exit_time,
            call_exit_price: dec!(3),
            put_exit_price: dec!(2),
            exit_credit: dec!(5),
            pnl: dec!(100),
            pnl_pct: dec!(25),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            spot_at_entry: 100.0,
            spot_at_exit: 100.0,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
        };
        assert_gross("strangle", &strangle, 1);

        // 6. ButterflyResult
        let butterfly = ButterflyResult {
            symbol: "BF".into(),
            earnings_date: None,
            earnings_time: None,
            short_strike: k,
            upper_strike: Strike::new(dec!(110)).unwrap(),
            lower_strike: Strike::new(dec!(90)).unwrap(),
            expiration: exp,
            entry_time,
            entry_debit: dec!(2),
            exit_time,
            exit_credit: dec!(3.5),
            pnl: dec!(150),
            pnl_pct: dec!(75),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            spot_at_entry: 100.0,
            spot_at_exit: 100.0,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
        };
        assert_gross("butterfly", &butterfly, 1);

        // 7. CondorResult
        let condor = CondorResult {
            symbol: "CN".into(),
            earnings_date: None,
            earnings_time: None,
            near_call_strike: Strike::new(dec!(105)).unwrap(),
            near_put_strike: Strike::new(dec!(95)).unwrap(),
            far_call_strike: Strike::new(dec!(110)).unwrap(),
            far_put_strike: Strike::new(dec!(90)).unwrap(),
            expiration: exp,
            entry_time,
            entry_debit: dec!(2),
            exit_time,
            exit_credit: dec!(1.25),
            pnl: dec!(-75),
            pnl_pct: dec!(-37.5),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            spot_at_entry: 100.0,
            spot_at_exit: 100.0,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
        };
        assert_gross("condor", &condor, 1);

        // 8. IronCondorResult (per-share credit fields -> signed per-contract trait)
        let iron_condor = IronCondorResult {
            symbol: "IC".into(),
            earnings_date: None,
            earnings_time: None,
            near_call_strike: Strike::new(dec!(105)).unwrap(),
            near_put_strike: Strike::new(dec!(95)).unwrap(),
            far_call_strike: Strike::new(dec!(110)).unwrap(),
            far_put_strike: Strike::new(dec!(90)).unwrap(),
            expiration: exp,
            entry_time,
            entry_credit: dec!(2),
            exit_time,
            exit_cost: dec!(1),
            pnl: dec!(100),
            pnl_pct: dec!(50),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            spot_at_entry: 100.0,
            spot_at_exit: 100.0,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
        };
        assert_gross("iron condor", &iron_condor, -1);

        // 9. StructuredTradeResult (Long & Short)
        let make_structured =
            |direction, entry_net_cost, exit_net_cost, gross_pnl| StructuredTradeResult {
                signal_name: "s".into(),
                vehicle_id: "v".into(),
                structure_kind: StructureKind::Straddle,
                direction,
                option_type: CallPut::Call,
                symbol: "ST".into(),
                earnings_date: None,
                earnings_time: None,
                entry_time,
                exit_time,
                n_legs: 2,
                center_strike: Some(k),
                lower_strike: None,
                upper_strike: None,
                front_expiry: Some(exp),
                back_expiry: None,
                wing_width_abs: None,
                wing_width_pct_spot: None,
                is_asymmetric_wings: false,
                surface_features: SurfaceFeatureSnapshot::default(),
                iv_entry: None,
                iv_exit: None,
                iv_change: None,
                spot_at_entry: 100.0,
                spot_at_exit: 100.0,
                spot_ret_pct: Some(0.0),
                is_0dte_exit: false,
                entry_net_cost,
                exit_net_cost,
                capital_required_val: Some(dec!(500)),
                theoretical_max_loss: None,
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
                gross_pnl,
                trading_costs: Decimal::ZERO,
                pnl: gross_pnl,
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
                failure_reason: None,
            };
        assert_gross(
            "structured long",
            &make_structured(TradeDirection::Long, dec!(400), dec!(550), dec!(150)),
            1,
        );
        assert_gross(
            "structured short",
            &make_structured(TradeDirection::Short, dec!(-400), dec!(-250), dec!(150)),
            -1,
        );
    }
}
