use super::{build_calendar_structured_trade, StrikeSelector};
use chrono::NaiveDate;
use cs_analytics::{bs_delta, DeltaVolSurface, IVSurface, OptionDelta};
use cs_domain::entities::{OptionLeg, StructuredTrade};
use cs_domain::strike_selection::{
    find_closest_strike, SelectionError, StrikeMatchMode, TradeSelectionCriteria,
};
use cs_domain::value_objects::{CallPut, SpotPrice, Strike, TradeDirection};

/// ATM strategy — select strike closest to spot.
///
/// This is the default strike selection strategy. It selects the strike
/// closest to the spot price for calendar spreads.
pub struct ATMStrategy {
    pub criteria: TradeSelectionCriteria,
    /// Strike matching mode (for calendar spreads)
    pub strike_match_mode: StrikeMatchMode,
    /// Risk-free rate for delta calculations (used when strike_match_mode is SameDelta)
    pub risk_free_rate: f64,
}

impl Default for ATMStrategy {
    fn default() -> Self {
        Self {
            criteria: TradeSelectionCriteria::default(),
            strike_match_mode: StrikeMatchMode::default(),
            risk_free_rate: 0.05,
        }
    }
}

impl ATMStrategy {
    pub fn new(criteria: TradeSelectionCriteria) -> Self {
        Self {
            criteria,
            strike_match_mode: StrikeMatchMode::default(),
            risk_free_rate: 0.05,
        }
    }

    pub fn with_strike_match_mode(mut self, mode: StrikeMatchMode) -> Self {
        self.strike_match_mode = mode;
        self
    }

    pub fn with_risk_free_rate(mut self, rate: f64) -> Self {
        self.risk_free_rate = rate;
        self
    }
}

impl StrikeSelector for ATMStrategy {
    fn select_calendar_spread_for_expiries(
        &self,
        vehicle_id: &str,
        direction: TradeDirection,
        spot: &SpotPrice,
        surface: &IVSurface,
        option_type: CallPut,
        short_exp: NaiveDate,
        long_exp: NaiveDate,
    ) -> Result<StructuredTrade, SelectionError> {
        let strikes: Vec<Strike> = surface
            .strikes()
            .iter()
            .filter_map(|&s| Strike::new(s).ok())
            .collect();

        if strikes.is_empty() {
            return Err(SelectionError::NoStrikes);
        }

        let spot_f64: f64 = spot.value.try_into().unwrap_or(0.0);
        let short_atm_strike = find_closest_strike(&strikes, spot_f64)?;

        let long_strike = match self.strike_match_mode {
            StrikeMatchMode::SameStrike => short_atm_strike,
            StrikeMatchMode::SameDelta => {
                let delta_surface = DeltaVolSurface::from_iv_surface(surface, self.risk_free_rate);

                let is_call = option_type == CallPut::Call;
                let short_strike_f64: f64 = short_atm_strike.into();

                let short_slice = delta_surface
                    .slice(short_exp)
                    .ok_or(SelectionError::NoIVSurface)?;
                let short_iv = short_slice
                    .get_iv_at_strike(short_strike_f64)
                    .ok_or(SelectionError::NoIVSurface)?;

                let short_tte = delta_surface
                    .tte(short_exp)
                    .ok_or(SelectionError::NoIVSurface)?;

                let atm_delta = bs_delta(
                    spot_f64,
                    short_strike_f64,
                    short_tte,
                    short_iv,
                    is_call,
                    self.risk_free_rate,
                );

                let opt_delta = OptionDelta::from_signed(atm_delta, is_call)
                    .ok_or(SelectionError::NoIVSurface)?;
                let theoretical_long_strike = delta_surface
                    .delta_to_strike(opt_delta, long_exp)
                    .ok_or(SelectionError::NoIVSurface)?;

                strikes
                    .iter()
                    .min_by(|a, b| {
                        let a_diff = (f64::from(**a) - theoretical_long_strike).abs();
                        let b_diff = (f64::from(**b) - theoretical_long_strike).abs();
                        a_diff.total_cmp(&b_diff)
                    })
                    .copied()
                    .ok_or(SelectionError::NoStrikes)?
            }
        };

        let symbol = surface.underlying().to_string();
        let short_leg = OptionLeg::new(symbol.clone(), short_atm_strike, short_exp, option_type);
        let long_leg = OptionLeg::new(symbol, long_strike, long_exp, option_type);

        build_calendar_structured_trade(vehicle_id, direction, short_leg, long_leg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};
    use cs_analytics::IVPoint;
    use cs_domain::trade::LegPosition;
    use cs_domain::value_objects::ValidationError;
    use rust_decimal::Decimal;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// ATM call and put at strike 100 for each expiration, spot 100.
    fn surface_with_expirations(as_of: DateTime<Utc>, expirations: &[NaiveDate]) -> IVSurface {
        let points = expirations
            .iter()
            .flat_map(|&expiration| {
                [true, false].map(|is_call| IVPoint {
                    strike: Decimal::new(100, 0),
                    expiration,
                    iv: 0.40,
                    timestamp: as_of,
                    underlying_price: Decimal::new(100, 0),
                    is_call,
                    contract_ticker: format!("TEST{expiration}{is_call}"),
                })
            })
            .collect();
        IVSurface::new(points, "TEST".to_string(), as_of, Decimal::new(100, 0))
    }

    #[test]
    fn calendar_rejects_non_increasing_expiries_and_flips_short_legs() {
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let near = ymd(2025, 1, 31);
        let far = ymd(2025, 2, 14);
        let surface = surface_with_expirations(entry, &[near, far]);
        let spot = SpotPrice::new(Decimal::new(100, 0), entry);
        let selector = ATMStrategy::default();

        let err_eq = selector
            .select_calendar_spread_for_expiries(
                "calendar-call",
                TradeDirection::Long,
                &spot,
                &surface,
                CallPut::Call,
                near,
                near,
            )
            .unwrap_err();
        assert!(matches!(
            err_eq,
            SelectionError::SpreadCreation(ValidationError::ExpirationMismatch { .. })
        ));

        let err_rev = selector
            .select_calendar_spread_for_expiries(
                "calendar-call",
                TradeDirection::Long,
                &spot,
                &surface,
                CallPut::Call,
                far,
                near,
            )
            .unwrap_err();
        assert!(matches!(
            err_rev,
            SelectionError::SpreadCreation(ValidationError::ExpirationMismatch { .. })
        ));

        let long_cal = selector
            .select_calendar_spread_for_expiries(
                "calendar-call",
                TradeDirection::Long,
                &spot,
                &surface,
                CallPut::Call,
                near,
                far,
            )
            .unwrap();
        assert_eq!(long_cal.legs[0].0.expiration, near);
        assert_eq!(long_cal.legs[0].1, LegPosition::Short);
        assert_eq!(long_cal.legs[1].0.expiration, far);
        assert_eq!(long_cal.legs[1].1, LegPosition::Long);

        let short_cal = selector
            .select_calendar_spread_for_expiries(
                "calendar-call-short",
                TradeDirection::Short,
                &spot,
                &surface,
                CallPut::Call,
                near,
                far,
            )
            .unwrap();
        assert_eq!(short_cal.vehicle_id, "calendar-call-short");
        assert_eq!(short_cal.direction, TradeDirection::Short);
        assert_eq!(short_cal.legs[0].0.expiration, near);
        assert_eq!(short_cal.legs[0].1, LegPosition::Long);
        assert_eq!(short_cal.legs[1].0.expiration, far);
        assert_eq!(short_cal.legs[1].1, LegPosition::Short);
    }

    #[test]
    fn calendar_rejects_mismatched_symbol_and_option_type() {
        let near = ymd(2025, 1, 31);
        let far = ymd(2025, 2, 14);
        let strike = Strike::new(Decimal::new(100, 0)).unwrap();

        let sym_err = build_calendar_structured_trade(
            "calendar-call",
            TradeDirection::Long,
            OptionLeg::new("AAPL".into(), strike, near, CallPut::Call),
            OptionLeg::new("GOOGL".into(), strike, far, CallPut::Call),
        )
        .unwrap_err();
        assert!(matches!(
            sym_err,
            SelectionError::SpreadCreation(ValidationError::SymbolMismatch(_, _))
        ));

        let opt_err = build_calendar_structured_trade(
            "calendar-call",
            TradeDirection::Long,
            OptionLeg::new("AAPL".into(), strike, near, CallPut::Call),
            OptionLeg::new("AAPL".into(), strike, far, CallPut::Put),
        )
        .unwrap_err();
        assert!(matches!(
            opt_err,
            SelectionError::SpreadCreation(ValidationError::OptionTypeMismatch { .. })
        ));
    }
}
