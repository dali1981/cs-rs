use cs_domain::trade::LegPosition;
use cs_domain::{CallPut, StructureKind, StructuredTradeResult, CONTRACT_MULTIPLIER};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

/// Calendar spread backtest result for a single trade
#[pyclass]
#[derive(Clone)]
pub struct PyCalendarSpreadResult {
    /// Stock symbol
    #[pyo3(get)]
    pub symbol: String,
    /// Earnings date
    #[pyo3(get)]
    pub earnings_date: String,
    /// Earnings time (BMO/AMC/Unknown)
    #[pyo3(get)]
    pub earnings_time: String,
    /// Strike price
    #[pyo3(get)]
    pub strike: f64,
    /// Option type (Call/Put)
    #[pyo3(get)]
    pub option_type: String,
    /// Short leg expiration date
    #[pyo3(get)]
    pub short_expiry: String,
    /// Long leg expiration date
    #[pyo3(get)]
    pub long_expiry: String,
    /// Entry timestamp
    #[pyo3(get)]
    pub entry_time: String,
    /// Short leg entry price
    #[pyo3(get)]
    pub short_entry_price: f64,
    /// Long leg entry price
    #[pyo3(get)]
    pub long_entry_price: f64,
    /// Total entry cost (debit)
    #[pyo3(get)]
    pub entry_cost: f64,
    /// Exit timestamp
    #[pyo3(get)]
    pub exit_time: String,
    /// Short leg exit price
    #[pyo3(get)]
    pub short_exit_price: f64,
    /// Long leg exit price
    #[pyo3(get)]
    pub long_exit_price: f64,
    /// Total exit value
    #[pyo3(get)]
    pub exit_value: f64,
    /// Profit/loss
    #[pyo3(get)]
    pub pnl: f64,
    /// P&L per contract
    #[pyo3(get)]
    pub pnl_per_contract: f64,
    /// P&L percentage
    #[pyo3(get)]
    pub pnl_pct: f64,
    /// Short leg delta at entry
    #[pyo3(get)]
    pub short_delta: Option<f64>,
    /// Short leg gamma at entry
    #[pyo3(get)]
    pub short_gamma: Option<f64>,
    /// Short leg theta at entry
    #[pyo3(get)]
    pub short_theta: Option<f64>,
    /// Short leg vega at entry
    #[pyo3(get)]
    pub short_vega: Option<f64>,
    /// Long leg delta at entry
    #[pyo3(get)]
    pub long_delta: Option<f64>,
    /// Long leg gamma at entry
    #[pyo3(get)]
    pub long_gamma: Option<f64>,
    /// Long leg theta at entry
    #[pyo3(get)]
    pub long_theta: Option<f64>,
    /// Long leg vega at entry
    #[pyo3(get)]
    pub long_vega: Option<f64>,
    /// Short leg IV at entry
    #[pyo3(get)]
    pub iv_short_entry: Option<f64>,
    /// Long leg IV at entry
    #[pyo3(get)]
    pub iv_long_entry: Option<f64>,
    /// Short leg IV at exit
    #[pyo3(get)]
    pub iv_short_exit: Option<f64>,
    /// Long leg IV at exit
    #[pyo3(get)]
    pub iv_long_exit: Option<f64>,
    /// P&L attributed to delta
    #[pyo3(get)]
    pub delta_pnl: Option<f64>,
    /// P&L attributed to gamma
    #[pyo3(get)]
    pub gamma_pnl: Option<f64>,
    /// P&L attributed to theta
    #[pyo3(get)]
    pub theta_pnl: Option<f64>,
    /// P&L attributed to vega
    #[pyo3(get)]
    pub vega_pnl: Option<f64>,
    /// Unexplained P&L
    #[pyo3(get)]
    pub unexplained_pnl: Option<f64>,
    /// Spot price at entry
    #[pyo3(get)]
    pub spot_at_entry: f64,
    /// Spot price at exit
    #[pyo3(get)]
    pub spot_at_exit: f64,
    /// Whether trade was successful
    #[pyo3(get)]
    pub success: bool,
    /// Failure reason if unsuccessful
    #[pyo3(get)]
    pub failure_reason: Option<String>,
}

#[pymethods]
impl PyCalendarSpreadResult {
    /// Check if this trade was a winner (positive P&L)
    pub fn is_winner(&self) -> bool {
        self.pnl > 0.0
    }

    /// Get IV ratio (long IV / short IV) at entry
    fn iv_ratio(&self) -> Option<f64> {
        match (self.iv_long_entry, self.iv_short_entry) {
            (Some(long), Some(short)) if short.is_finite() && short > 0.0 && long.is_finite() => {
                let ratio = long / short;
                ratio.is_finite().then_some(ratio)
            }
            _ => None,
        }
    }

    fn __repr__(&self) -> String {
        format!(
            "PyCalendarSpreadResult(symbol='{}', strike={:.2}, pnl={:.2}, pnl_pct={:.2}%)",
            self.symbol, self.strike, self.pnl, self.pnl_pct
        )
    }
}

fn decimal_to_f64(value: Decimal, field: &str) -> PyResult<f64> {
    value.to_f64().filter(|v| v.is_finite()).ok_or_else(|| {
        PyValueError::new_err(format!("non-finite or unrepresentable {field}: {value}"))
    })
}

fn opt_decimal_to_f64(value: Option<Decimal>, field: &str) -> PyResult<Option<f64>> {
    value.map(|d| decimal_to_f64(d, field)).transpose()
}

impl PyCalendarSpreadResult {
    /// Convert a [`StructuredTradeResult`] into a calendar spread result for Python callers.
    ///
    /// Fails explicitly with `ValueError` for non-calendar structures or missing required fields.
    pub fn try_from_structured(r: &StructuredTradeResult) -> PyResult<Self> {
        if r.structure_kind != StructureKind::Calendar {
            return Err(PyValueError::new_err(format!(
                "expected calendar structure, got {:?}",
                r.structure_kind
            )));
        }
        if r.legs.len() != 2 {
            return Err(PyValueError::new_err(format!(
                "calendar spread requires 2 legs, got {}",
                r.legs.len()
            )));
        }
        let short_leg = r
            .legs
            .iter()
            .find(|l| l.position == LegPosition::Short)
            .ok_or_else(|| PyValueError::new_err("calendar spread missing short leg"))?;
        let long_leg = r
            .legs
            .iter()
            .find(|l| l.position == LegPosition::Long)
            .ok_or_else(|| PyValueError::new_err("calendar spread missing long leg"))?;
        let strike = r
            .center_strike
            .ok_or_else(|| PyValueError::new_err("calendar spread missing center_strike"))?;
        let short_expiry = short_leg.expiration;
        let long_expiry = long_leg.expiration;
        if short_expiry == long_expiry {
            return Err(PyValueError::new_err(format!(
                "calendar spread short and long legs must have different expirations, both are {short_expiry}"
            )));
        }
        if !r.spot_at_entry.is_finite() || !r.spot_at_exit.is_finite() {
            return Err(PyValueError::new_err(
                "calendar spread spot_at_entry and spot_at_exit must be finite",
            ));
        }
        let mult = Decimal::from(CONTRACT_MULTIPLIER);

        Ok(Self {
            symbol: r.symbol.clone(),
            earnings_date: r.earnings_date.map(|d| d.to_string()).unwrap_or_default(),
            earnings_time: r
                .earnings_time
                .map(|t| format!("{t:?}"))
                .unwrap_or_default(),
            strike: decimal_to_f64(strike.value(), "strike")?,
            option_type: if r.option_type == CallPut::Call {
                "Call".into()
            } else {
                "Put".into()
            },
            short_expiry: short_expiry.to_string(),
            long_expiry: long_expiry.to_string(),
            entry_time: r.entry_time.to_rfc3339(),
            short_entry_price: decimal_to_f64(short_leg.entry_price * mult, "short_entry_price")?,
            long_entry_price: decimal_to_f64(long_leg.entry_price * mult, "long_entry_price")?,
            entry_cost: decimal_to_f64(r.entry_net_cost, "entry_net_cost")?,
            exit_time: r.exit_time.to_rfc3339(),
            short_exit_price: decimal_to_f64(short_leg.exit_price * mult, "short_exit_price")?,
            long_exit_price: decimal_to_f64(long_leg.exit_price * mult, "long_exit_price")?,
            exit_value: decimal_to_f64(r.exit_net_cost, "exit_net_cost")?,
            pnl: decimal_to_f64(r.pnl, "pnl")?,
            pnl_per_contract: decimal_to_f64(r.pnl, "pnl_per_contract")?,
            pnl_pct: decimal_to_f64(r.pnl_pct, "pnl_pct")?,
            short_delta: None,
            short_gamma: None,
            short_theta: None,
            short_vega: None,
            long_delta: None,
            long_gamma: None,
            long_theta: None,
            long_vega: None,
            iv_short_entry: short_leg.entry_iv.filter(|v| v.is_finite()),
            iv_long_entry: long_leg.entry_iv.filter(|v| v.is_finite()),
            iv_short_exit: short_leg.exit_iv.filter(|v| v.is_finite()),
            iv_long_exit: long_leg.exit_iv.filter(|v| v.is_finite()),
            delta_pnl: opt_decimal_to_f64(r.delta_pnl, "delta_pnl")?,
            gamma_pnl: opt_decimal_to_f64(r.gamma_pnl, "gamma_pnl")?,
            theta_pnl: opt_decimal_to_f64(r.theta_pnl, "theta_pnl")?,
            vega_pnl: opt_decimal_to_f64(r.vega_pnl, "vega_pnl")?,
            unexplained_pnl: opt_decimal_to_f64(r.unexplained_pnl, "unexplained_pnl")?,
            spot_at_entry: r.spot_at_entry,
            spot_at_exit: r.spot_at_exit,
            success: r.success,
            failure_reason: r.failure_reason.as_ref().map(|f| format!("{f:?}")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone, Utc};
    use cs_domain::entities::LegExecutionRecord;
    use cs_domain::{EarningsTime, LegSources, Strike, SurfaceFeatureSnapshot, TradeDirection};

    fn make_calendar(
        direction: TradeDirection,
        short_exp: NaiveDate,
        long_exp: NaiveDate,
        short_iv: Option<f64>,
        long_iv: Option<f64>,
    ) -> StructuredTradeResult {
        let front = short_exp.min(long_exp);
        let back = short_exp.max(long_exp);
        StructuredTradeResult {
            signal_name: "test".into(),
            vehicle_id: match direction {
                TradeDirection::Long => "calendar-call".into(),
                TradeDirection::Short => "calendar-call-short".into(),
            },
            structure_kind: StructureKind::Calendar,
            direction,
            option_type: CallPut::Call,
            symbol: "AAPL".into(),
            earnings_date: Some(NaiveDate::from_ymd_opt(2025, 2, 12).unwrap()),
            earnings_time: Some(EarningsTime::AfterMarketClose),
            entry_time: Utc.with_ymd_and_hms(2025, 2, 11, 14, 35, 0).unwrap(),
            exit_time: Utc.with_ymd_and_hms(2025, 2, 13, 20, 55, 0).unwrap(),
            n_legs: 2,
            center_strike: Some(Strike::new(Decimal::from(100)).unwrap()),
            lower_strike: None,
            upper_strike: None,
            front_expiry: Some(front),
            back_expiry: (back > front).then_some(back),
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
            entry_net_cost: Decimal::from(200),
            exit_net_cost: Decimal::from(250),
            capital_required_val: Some(Decimal::from(200)),
            theoretical_max_loss: None,
            has_static_arb_violation: false,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            entry_surface_time: None,
            exit_surface_time: None,
            legs: vec![
                LegExecutionRecord {
                    symbol: "AAPL".into(),
                    strike: Strike::new(Decimal::from(100)).unwrap(),
                    expiration: short_exp,
                    option_type: CallPut::Call,
                    position: LegPosition::Short,
                    entry_price: Decimal::new(300, 2),
                    exit_price: Decimal::new(150, 2),
                    entry_iv: short_iv,
                    exit_iv: Some(0.30),
                    entry_source: None,
                    exit_source: None,
                },
                LegExecutionRecord {
                    symbol: "AAPL".into(),
                    strike: Strike::new(Decimal::from(100)).unwrap(),
                    expiration: long_exp,
                    option_type: CallPut::Call,
                    position: LegPosition::Long,
                    entry_price: Decimal::new(500, 2),
                    exit_price: Decimal::new(400, 2),
                    entry_iv: long_iv,
                    exit_iv: Some(0.35),
                    entry_source: None,
                    exit_source: None,
                },
            ],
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
            gross_pnl: Decimal::from(50),
            trading_costs: Decimal::ZERO,
            pnl: Decimal::from(50),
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
            degraded_enrichments: std::collections::BTreeSet::new(),
            success: true,
            failure_reason: None,
        }
    }

    #[test]
    fn try_from_structured_preserves_leg_expiries_for_long_and_short_calendars() {
        let front = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let back = NaiveDate::from_ymd_opt(2025, 3, 21).unwrap();

        let long_cal = make_calendar(TradeDirection::Long, front, back, Some(0.50), Some(0.35));
        let py_long = PyCalendarSpreadResult::try_from_structured(&long_cal).unwrap();
        assert_eq!(py_long.short_expiry, "2025-02-21");
        assert_eq!(py_long.long_expiry, "2025-03-21");
        assert_eq!(py_long.short_entry_price, 300.0);
        assert_eq!(py_long.long_entry_price, 500.0);
        assert_eq!(py_long.iv_short_entry, Some(0.50));
        assert_eq!(py_long.iv_long_entry, Some(0.35));
        assert!((py_long.iv_ratio().unwrap() - 0.70).abs() < 1e-12);

        // Short calendar sells the back expiry and buys the front expiry.
        let short_cal = make_calendar(TradeDirection::Short, back, front, Some(0.35), Some(0.50));
        let py_short = PyCalendarSpreadResult::try_from_structured(&short_cal).unwrap();
        assert_eq!(py_short.short_expiry, "2025-03-21");
        assert_eq!(py_short.long_expiry, "2025-02-21");
        assert_eq!(py_short.short_entry_price, 300.0);
        assert_eq!(py_short.long_entry_price, 500.0);
        assert_eq!(py_short.iv_short_entry, Some(0.35));
        assert_eq!(py_short.iv_long_entry, Some(0.50));
        assert!((py_short.iv_ratio().unwrap() - (0.50 / 0.35)).abs() < 1e-12);

        // Same expiration must be rejected.
        let same_exp = make_calendar(TradeDirection::Long, front, front, Some(0.40), Some(0.40));
        assert!(PyCalendarSpreadResult::try_from_structured(&same_exp).is_err());

        // Non-finite spots must be rejected.
        let mut bad_spot = make_calendar(TradeDirection::Long, front, back, Some(0.40), Some(0.40));
        bad_spot.spot_at_entry = f64::NAN;
        assert!(PyCalendarSpreadResult::try_from_structured(&bad_spot).is_err());

        // Non-finite or non-positive short IV guards iv_ratio().
        for (long_iv, short_iv) in [
            (Some(0.40), Some(0.0)),
            (Some(0.40), Some(-0.20)),
            (Some(0.40), Some(f64::NAN)),
            (Some(f64::INFINITY), Some(0.40)),
            (Some(f64::NAN), Some(0.40)),
        ] {
            let cal = make_calendar(TradeDirection::Long, front, back, short_iv, long_iv);
            let py_cal = PyCalendarSpreadResult::try_from_structured(&cal).unwrap();
            assert_eq!(py_cal.iv_ratio(), None);
        }

        // Guard iv_ratio() directly even if non-finite floats are present on the struct.
        let mut mutated = PyCalendarSpreadResult::try_from_structured(&long_cal).unwrap();
        mutated.iv_long_entry = Some(f64::INFINITY);
        assert_eq!(mutated.iv_ratio(), None);
        mutated.iv_long_entry = Some(f64::NAN);
        assert_eq!(mutated.iv_ratio(), None);
        mutated.iv_long_entry = Some(0.50);
        mutated.iv_short_entry = Some(0.0);
        assert_eq!(mutated.iv_ratio(), None);
        mutated.iv_short_entry = Some(f64::NAN);
        assert_eq!(mutated.iv_ratio(), None);
        mutated.iv_short_entry = Some(1e-320);
        mutated.iv_long_entry = Some(1e308);
        assert_eq!(mutated.iv_ratio(), None);
    }
}
