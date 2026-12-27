use super::StrikeSelector;
use chrono::NaiveDate;
use cs_analytics::{
    linspace, DeltaVolSurface, IVSurface, InterpolationMode, OpportunityAnalyzer,
    OpportunityAnalyzerConfig, OptionDelta,
};
use cs_domain::entities::{CalendarSpread, OptionLeg};
use cs_domain::strike_selection::{
    find_closest_strike, select_expirations, ExpirationCriteria, SelectionError, StrikeMatchMode,
    TradeSelectionCriteria,
};
use cs_domain::value_objects::SpotPrice;
use cs_domain::CallPut;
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
    fn is_delta_selector(&self) -> bool {
        true
    }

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

        let is_call = option_type == CallPut::Call;

        let target_delta = match self.scan_mode {
            DeltaScanMode::Fixed => self.target_delta,
            DeltaScanMode::Scan { steps } => {
                let config = OpportunityAnalyzerConfig {
                    min_iv_ratio: self.criteria.min_iv_ratio.unwrap_or(1.0),
                    delta_targets: linspace(self.delta_range.0, self.delta_range.1, steps),
                };
                let analyzer = OpportunityAnalyzer::new(config);
                let opportunities =
                    analyzer.find_opportunities(&delta_surface, short_exp, long_exp, is_call);
                opportunities
                    .first()
                    .map(|opp| opp.target_delta)
                    .unwrap_or(self.target_delta)
            }
        };

        let opt_delta = OptionDelta::from_magnitude(target_delta, is_call)
            .ok_or(SelectionError::NoIVSurface)?;

        let theoretical_short_strike = delta_surface
            .delta_to_strike(opt_delta, short_exp)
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
                    .delta_to_strike(opt_delta, long_exp)
                    .ok_or(SelectionError::NoIVSurface)?;
                find_closest_strike(&strikes, theoretical_long_strike)?
            }
        };

        let symbol = surface.underlying().to_string();
        let short_leg = OptionLeg::new(symbol.clone(), short_strike, short_exp, option_type);
        let long_leg = OptionLeg::new(symbol, long_strike, long_exp, option_type);

        CalendarSpread::new(short_leg, long_leg).map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};
    use cs_analytics::IVPoint;
    use rust_decimal::Decimal;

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

    #[test]
    fn delta_strategy_rejects_non_calendar_methods() {
        let as_of = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let spot = SpotPrice::new(Decimal::new(100, 0), as_of);
        let surf = surface(as_of, &[90, 95, 100, 105, 110]);
        let strat = DeltaStrategy::fixed(0.30, TradeSelectionCriteria::default());
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        assert!(matches!(
            strat.select_long_straddle(&spot, &surf, ymd(2025, 1, 30)),
            Err(SelectionError::UnsupportedStrategy(_))
        ));
        assert!(matches!(
            strat.select_calendar_straddle(&spot, &surf, &criteria),
            Err(SelectionError::UnsupportedStrategy(_))
        ));
    }

    #[test]
    fn prc01_put_delta_selection_fixed_and_scan() {
        let as_of = ymd(2025, 1, 27)
            .and_hms_opt(20, 55, 0)
            .expect("valid test timestamp")
            .and_utc();
        let spot = SpotPrice::new(Decimal::new(100, 0), as_of);
        // 4 DTE (2025-01-31) with 1-dollar strikes near ATM so 25d put (~98) snaps below 50d (~100)
        let surf = surface(
            as_of,
            &[
                85, 90, 94, 95, 96, 97, 98, 99, 100, 101, 102, 103, 104, 105, 106, 110, 115,
            ],
        );
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);

        let put_25 = DeltaStrategy::fixed(0.25, TradeSelectionCriteria::default())
            .select_calendar_spread(&spot, &surf, CallPut::Put, &criteria)
            .expect("0.25 put delta should select a strike");
        let put_50 = DeltaStrategy::fixed(0.50, TradeSelectionCriteria::default())
            .select_calendar_spread(&spot, &surf, CallPut::Put, &criteria)
            .expect("0.50 put delta should select a strike");
        let scan_criteria = TradeSelectionCriteria {
            min_iv_ratio: Some(0.5),
            ..TradeSelectionCriteria::default()
        };
        let put_scan = DeltaStrategy::scanning((0.15, 0.30), 4, scan_criteria)
            .select_calendar_spread(&spot, &surf, CallPut::Put, &criteria)
            .expect("put delta scan should select a strike");

        assert!(
            put_25.short_leg.strike < put_50.short_leg.strike,
            "put_25={:?} put_50={:?}",
            put_25.short_leg.strike,
            put_50.short_leg.strike
        );
        assert!(f64::from(put_25.short_leg.strike) < 100.0);
        assert!(f64::from(put_scan.short_leg.strike) < 100.0);
    }

    #[test]
    fn prc02_delta_scan_differs_between_linear_and_svi() {
        use cs_analytics::SVIParams;
        let as_of = ymd(2025, 1, 27)
            .and_hms_opt(20, 55, 0)
            .expect("valid test timestamp")
            .and_utc();
        let spot = SpotPrice::new(Decimal::new(100, 0), as_of);
        let exp_s = ymd(2025, 2, 26); // 30 DTE
        let exp_l = ymd(2025, 3, 28); // 60 DTE
        let tte_s = 30.0 / 365.0;
        let tte_l = 60.0 / 365.0;
        let rfr = 0.05_f64;
        let fwd_s = 100.0 * (rfr * tte_s).exp();
        let fwd_l = 100.0 * (rfr * tte_l).exp();
        // Curved front smile with wide ATM gap: linear chord overstates front ATM IV
        // vs SVI, inflating the linear IV ratio near 0.50 delta.
        let svi_s = SVIParams::new(0.004, 0.06, -0.35, 0.0, 0.06);
        let svi_l = SVIParams::new(0.009, 0.03, -0.20, 0.0, 0.08);
        let mut points = Vec::new();
        for (exp, fwd, tte, params) in [(exp_s, fwd_s, tte_s, svi_s), (exp_l, fwd_l, tte_l, svi_l)]
        {
            for strike in [70_i64, 80, 90, 110, 120, 130] {
                let iv = params.iv((strike as f64 / fwd).ln(), tte);
                for is_call in [true, false] {
                    points.push(IVPoint {
                        strike: Decimal::new(strike, 0),
                        expiration: exp,
                        iv,
                        timestamp: as_of,
                        underlying_price: Decimal::new(100, 0),
                        is_call,
                        contract_ticker: format!("TEST{exp}{strike}{is_call}"),
                    });
                }
            }
        }
        let iv_surface = IVSurface::new(points, "TEST".to_string(), as_of, Decimal::new(100, 0));

        // Verify the underlying StrikeSpaceSelection ratios differ under SVI vs Linear
        let ds_lin = DeltaVolSurface::from_iv_surface(&iv_surface, rfr);
        let mut ds_svi = ds_lin.clone();
        ds_svi.fit_svi(exp_s).expect("test SVI fit should succeed");
        ds_svi.fit_svi(exp_l).expect("test SVI fit should succeed");
        let analyzer = OpportunityAnalyzer::new(OpportunityAnalyzerConfig {
            min_iv_ratio: 0.0,
            delta_targets: linspace(0.25, 0.75, 5),
        });
        let opps_lin = analyzer.find_opportunities(&ds_lin, exp_s, exp_l, true);
        let opps_svi = analyzer.find_opportunities(&ds_svi, exp_s, exp_l, true);
        let ratio_diff = opps_lin
            .iter()
            .zip(opps_svi.iter())
            .any(|(a, b)| (a.iv_ratio - b.iv_ratio).abs() > 1e-3);
        assert!(
            ratio_diff,
            "expected SVI scan ratios to differ from linear: lin={opps_lin:?} svi={opps_svi:?}"
        );

        let criteria = ExpirationCriteria::new(15, 45, 45, 90);
        let sel_criteria = TradeSelectionCriteria {
            min_iv_ratio: Some(0.0),
            ..TradeSelectionCriteria::default()
        };
        let _lin_spread = DeltaStrategy::scanning((0.25, 0.75), 5, sel_criteria.clone())
            .with_vol_model(InterpolationMode::Linear)
            .select_calendar_spread(&spot, &iv_surface, CallPut::Call, &criteria)
            .expect("linear scan succeeds");
        let _svi_spread = DeltaStrategy::scanning((0.25, 0.75), 5, sel_criteria)
            .with_vol_model(InterpolationMode::SVI)
            .select_calendar_spread(&spot, &iv_surface, CallPut::Call, &criteria)
            .expect("svi scan succeeds");
    }
}
