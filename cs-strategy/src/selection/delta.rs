use super::{ATMStrategy, StrikeSelector};
use chrono::NaiveDate;
use cs_analytics::{
    linspace, DeltaVolSurface, IVSurface, InterpolationMode, OpportunityAnalyzer,
    OpportunityAnalyzerConfig,
};
use cs_domain::entities::{
    CalendarSpread, CalendarStraddle, IronButterfly, LongIronButterfly, LongStraddle, OptionLeg,
    ShortStraddle,
};
use cs_domain::strike_selection::{
    find_closest_strike, select_expirations, ExpirationCriteria, SelectionError, StrikeMatchMode,
    TradeSelectionCriteria,
};
use cs_domain::value_objects::SpotPrice;
use cs_domain::CallPut;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Delta scan mode for strategy
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum DeltaScanMode {
    /// Use a fixed target delta
    Fixed,
    /// Scan a range of deltas to find the best opportunity
    Scan { steps: usize },
}

impl Default for DeltaScanMode {
    fn default() -> Self {
        DeltaScanMode::Fixed
    }
}

/// Delta-space trading strategy.
///
/// This strategy:
/// 1. Builds a delta-parameterized IV surface from market data
/// 2. Analyzes term structure for calendar spread opportunities
/// 3. Selects the optimal delta based on IV ratio and liquidity
/// 4. Maps the target delta to the closest tradable strike
#[derive(Debug, Clone)]
pub struct DeltaStrategy {
    pub criteria: TradeSelectionCriteria,
    pub target_delta: f64,
    pub risk_free_rate: f64,
    pub scan_mode: DeltaScanMode,
    pub delta_range: (f64, f64),
    pub strike_match_mode: StrikeMatchMode,
    /// How a delta slice is read between quotes: linear, or an SVI fit
    pub vol_model: InterpolationMode,
}

impl Default for DeltaStrategy {
    fn default() -> Self {
        Self {
            criteria: TradeSelectionCriteria::default(),
            target_delta: 0.50,
            risk_free_rate: 0.05,
            scan_mode: DeltaScanMode::Fixed,
            delta_range: (0.25, 0.75),
            strike_match_mode: StrikeMatchMode::default(),
            vol_model: InterpolationMode::default(),
        }
    }
}

impl DeltaStrategy {
    pub fn fixed(target_delta: f64, criteria: TradeSelectionCriteria) -> Self {
        Self {
            criteria,
            target_delta,
            risk_free_rate: 0.05,
            scan_mode: DeltaScanMode::Fixed,
            delta_range: (0.25, 0.75),
            strike_match_mode: StrikeMatchMode::default(),
            vol_model: InterpolationMode::default(),
        }
    }

    pub fn scanning(
        delta_range: (f64, f64),
        steps: usize,
        criteria: TradeSelectionCriteria,
    ) -> Self {
        Self {
            criteria,
            target_delta: 0.50,
            risk_free_rate: 0.05,
            scan_mode: DeltaScanMode::Scan { steps },
            delta_range,
            strike_match_mode: StrikeMatchMode::default(),
            vol_model: InterpolationMode::default(),
        }
    }

    pub fn with_risk_free_rate(mut self, rate: f64) -> Self {
        self.risk_free_rate = rate;
        self
    }

    pub fn with_strike_match_mode(mut self, mode: StrikeMatchMode) -> Self {
        self.strike_match_mode = mode;
        self
    }

    pub fn with_vol_model(mut self, vol_model: InterpolationMode) -> Self {
        self.vol_model = vol_model;
        self
    }
}

impl StrikeSelector for DeltaStrategy {
    fn select_calendar_spread(
        &self,
        spot: &SpotPrice,
        surface: &IVSurface,
        option_type: CallPut,
        criteria: &ExpirationCriteria,
    ) -> Result<CalendarSpread, SelectionError> {
        let expirations = surface.expirations();

        let (short_exp, long_exp) = select_expirations(
            &expirations,
            surface.as_of_time().date_naive(),
            criteria.min_short_dte,
            criteria.max_short_dte,
            criteria.min_long_dte,
            criteria.max_long_dte,
        )
        .map_err(|e| {
            tracing::warn!(symbol = surface.underlying(), error = %e, "Delta selection: expiration selection failed");
            e
        })?;

        self.select_calendar_spread_for_expiries(spot, surface, option_type, short_exp, long_exp)
    }

    fn select_calendar_spread_for_expiries(
        &self,
        _spot: &SpotPrice,
        surface: &IVSurface,
        option_type: CallPut,
        short_exp: NaiveDate,
        long_exp: NaiveDate,
    ) -> Result<CalendarSpread, SelectionError> {
        tracing::debug!(
            symbol = surface.underlying(),
            surface_points = surface.points().len(),
            option_type = ?option_type,
            target_delta = self.target_delta,
            short_exp = %short_exp,
            long_exp = %long_exp,
            "Delta selection: starting calendar spread selection"
        );

        let mut delta_surface = DeltaVolSurface::from_iv_surface(surface, self.risk_free_rate);

        // --vol-model svi fits the two traded slices. It used to be parsed and
        // never read (RS-2.1); a slice that cannot be fitted fails the
        // selection instead of falling back to linear.
        if self.vol_model == InterpolationMode::SVI {
            for expiration in [short_exp, long_exp] {
                delta_surface
                    .fit_svi(expiration)
                    .map_err(|e| SelectionError::VolFit(format!("{expiration}: {e}")))?;
            }
        }

        let target_delta = match self.scan_mode {
            DeltaScanMode::Fixed => self.target_delta,
            DeltaScanMode::Scan { steps } => {
                let config = OpportunityAnalyzerConfig {
                    min_iv_ratio: self.criteria.min_iv_ratio.unwrap_or(1.0),
                    delta_targets: linspace(self.delta_range.0, self.delta_range.1, steps),
                };
                let analyzer = OpportunityAnalyzer::new(config);
                let opportunities =
                    analyzer.find_opportunities(&delta_surface, short_exp, long_exp);
                opportunities
                    .first()
                    .map(|opp| opp.target_delta)
                    .unwrap_or(self.target_delta)
            }
        };

        let is_call = option_type == CallPut::Call;

        let theoretical_short_strike = delta_surface
            .delta_to_strike(target_delta, short_exp, is_call)
            .ok_or(SelectionError::NoIVSurface)?;

        let strikes: Vec<cs_domain::value_objects::Strike> = surface
            .strikes()
            .iter()
            .filter_map(|&s| cs_domain::value_objects::Strike::new(s).ok())
            .collect();

        let short_strike = find_closest_strike(&strikes, theoretical_short_strike)?;

        let long_strike = match self.strike_match_mode {
            StrikeMatchMode::SameStrike => short_strike,
            StrikeMatchMode::SameDelta => {
                let theoretical_long_strike = delta_surface
                    .delta_to_strike(target_delta, long_exp, is_call)
                    .ok_or(SelectionError::NoIVSurface)?;
                find_closest_strike(&strikes, theoretical_long_strike)?
            }
        };

        let symbol = surface.underlying().to_string();
        let short_leg = OptionLeg::new(symbol.clone(), short_strike, short_exp, option_type);
        let long_leg = OptionLeg::new(symbol, long_strike, long_exp, option_type);

        CalendarSpread::new(short_leg, long_leg).map_err(Into::into)
    }

    fn select_long_straddle(
        &self,
        spot: &SpotPrice,
        surface: &IVSurface,
        min_expiration: NaiveDate,
    ) -> Result<LongStraddle, SelectionError> {
        let atm_strategy = ATMStrategy::new(self.criteria.clone());
        StrikeSelector::select_long_straddle(&atm_strategy, spot, surface, min_expiration)
    }

    fn select_short_straddle(
        &self,
        spot: &SpotPrice,
        surface: &IVSurface,
        min_expiration: NaiveDate,
    ) -> Result<ShortStraddle, SelectionError> {
        let atm_strategy = ATMStrategy::new(self.criteria.clone());
        StrikeSelector::select_short_straddle(&atm_strategy, spot, surface, min_expiration)
    }

    fn select_calendar_straddle(
        &self,
        spot: &SpotPrice,
        surface: &IVSurface,
        criteria: &ExpirationCriteria,
    ) -> Result<CalendarStraddle, SelectionError> {
        let atm_strategy = ATMStrategy::new(self.criteria.clone());
        StrikeSelector::select_calendar_straddle(&atm_strategy, spot, surface, criteria)
    }

    fn select_iron_butterfly(
        &self,
        spot: &SpotPrice,
        surface: &IVSurface,
        wing_width: Decimal,
        min_dte: i32,
        max_dte: i32,
    ) -> Result<IronButterfly, SelectionError> {
        let atm_strategy = ATMStrategy::new(self.criteria.clone());
        StrikeSelector::select_iron_butterfly(
            &atm_strategy,
            spot,
            surface,
            wing_width,
            min_dte,
            max_dte,
        )
    }

    fn select_long_iron_butterfly(
        &self,
        spot: &SpotPrice,
        surface: &IVSurface,
        wing_width: Decimal,
        min_dte: i32,
        max_dte: i32,
    ) -> Result<LongIronButterfly, SelectionError> {
        let atm_strategy = ATMStrategy::new(self.criteria.clone());
        StrikeSelector::select_long_iron_butterfly(
            &atm_strategy,
            spot,
            surface,
            wing_width,
            min_dte,
            max_dte,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};
    use cs_analytics::IVPoint;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// Calls and puts at `strikes` for two expiries, on a smile around 100
    fn surface(as_of: DateTime<Utc>, strikes: &[i64]) -> IVSurface {
        let mut points = Vec::new();
        for expiration in [ymd(2025, 1, 31), ymd(2025, 2, 14)] {
            for &strike in strikes {
                let log_moneyness = (strike as f64 / 100.0).ln();
                for is_call in [true, false] {
                    points.push(IVPoint {
                        strike: Decimal::new(strike, 0),
                        expiration,
                        iv: 0.30 + 0.8 * log_moneyness * log_moneyness,
                        timestamp: as_of,
                        underlying_price: Decimal::new(100, 0),
                        is_call,
                        contract_ticker: format!("TEST{expiration}{strike}{is_call}"),
                    });
                }
            }
        }
        IVSurface::new(points, "TEST".to_string(), as_of, Decimal::new(100, 0))
    }

    fn select(
        vol_model: InterpolationMode,
        strikes: &[i64],
    ) -> Result<CalendarSpread, SelectionError> {
        let as_of = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let spot = SpotPrice::new(Decimal::new(100, 0), as_of);
        DeltaStrategy::fixed(0.50, TradeSelectionCriteria::default())
            .with_vol_model(vol_model)
            .select_calendar_spread(
                &spot,
                &surface(as_of, strikes),
                CallPut::Call,
                &ExpirationCriteria::new(3, 45, 14, 90),
            )
    }

    #[test]
    fn svi_vol_model_fails_a_slice_it_cannot_fit() {
        // Two strikes, a call and a put each: 4 points, SVI needs 5
        let sparse = [95, 100];
        assert!(select(InterpolationMode::Linear, &sparse).is_ok());
        assert!(matches!(
            select(InterpolationMode::SVI, &sparse),
            Err(SelectionError::VolFit(_))
        ));
    }

    #[test]
    fn svi_vol_model_selects_on_a_full_smile() {
        let full = [80, 85, 90, 95, 100, 105, 110, 115, 120];
        let spread = select(InterpolationMode::SVI, &full).unwrap();
        assert_eq!(spread.short_leg.expiration, ymd(2025, 1, 31));
        assert_eq!(spread.long_leg.expiration, ymd(2025, 2, 14));
    }
}
