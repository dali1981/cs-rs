use crate::config::{BacktestConfig, ConfigError, MinEntryCostExt, SelectionType, SpreadType};
use cs_analytics::PricingModel;
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::{
    CallPut, ConditionPricingConfig, ExpirySchedule, FillPolicy, FilterCriteria, HedgeCapitalBasis,
    IvRatioBasis, ReturnBasis, TradingPeriodSpec, TradingRange, WingWidthSpec,
};
use cs_position::ExecutionConfig;
use cs_strategy::selection::{ATMStrategy, DeltaStrategy, StrikeSelector};
use cs_strategy::{ComposedStrategy, RuleEvaluator, SignalSpec, TimingStrategy, VehicleSpec};
use rust_decimal::Decimal;

/// Pre-built collaborators and run parameters injected into `BacktestUseCase`.
pub struct BacktestDependencies {
    pub strategy: ComposedStrategy,
    pub selector: Box<dyn StrikeSelector>,
    pub exec_config: ExecutionConfig,
    pub pricing_model: PricingModel,
    pub fill_policy: FillPolicy,
    pub condition_pricing: ConditionPricingConfig,
    pub max_option_bar_age_minutes: u32,
    pub trading_range: TradingRange,
    pub timing_spec: TradingPeriodSpec,
    pub filter_criteria: FilterCriteria,
    pub criteria: ExpirationCriteria,
    pub expiries: ExpirySchedule,
    pub parallel: bool,
    pub return_basis: ReturnBasis,
    pub hedge_capital_basis: HedgeCapitalBasis,
    pub hedge_margin_rate: f64,
    pub earnings_source_label: String,
}

/// Compose pure strategy, strike selector, execution config, and run parameters
/// from a validated `BacktestConfig`.
pub fn compose_backtest_dependencies(
    config: &BacktestConfig,
    earnings_source_label: impl Into<String>,
) -> Result<BacktestDependencies, ConfigError> {
    compose_dependencies_inner(config, true, earnings_source_label.into())
}

/// Compose dependencies for `cs matrix`, permitting daily attribution on
/// unhedged vehicles without forcing `--hedge`.
pub fn compose_matrix_dependencies(
    config: &BacktestConfig,
    earnings_source_label: impl Into<String>,
) -> Result<BacktestDependencies, ConfigError> {
    compose_dependencies_inner(config, false, earnings_source_label.into())
}

fn compose_dependencies_inner(
    config: &BacktestConfig,
    require_hedge_for_attribution: bool,
    earnings_source_label: String,
) -> Result<BacktestDependencies, ConfigError> {
    if require_hedge_for_attribution {
        config.validate()?;
    } else {
        config.validate_for_matrix()?;
    }
    let timing_spec = config
        .timing_spec()
        .map_err(|e| ConfigError::Timing(e.to_string()))?;

    let strategy = build_composed_strategy(config)?;
    let selector = build_strike_selector(config);
    let exec_config = build_execution_config(config);
    let criteria = ExpirationCriteria::from(&config.selection);
    let expiries = config.expiry_schedule();

    Ok(BacktestDependencies {
        strategy,
        selector,
        exec_config,
        pricing_model: config.pricing_model,
        fill_policy: config.fill_policy,
        condition_pricing: config.condition_pricing,
        max_option_bar_age_minutes: config.max_option_bar_age_minutes,
        trading_range: config.trading_range(),
        timing_spec,
        filter_criteria: config.filter_criteria(),
        criteria,
        expiries,
        parallel: config.parallel,
        return_basis: config.return_basis,
        hedge_capital_basis: config.hedge_config.capital_basis,
        hedge_margin_rate: config.hedge_config.margin_rate,
        earnings_source_label,
    })
}

fn validated_wing_width(width: f64) -> Result<Decimal, ConfigError> {
    if !width.is_finite() || width <= 0.0 {
        return Err(ConfigError::InvalidValue {
            field: "wing_width",
            value: width.to_string(),
            reason: "iron butterfly wing width must be finite and strictly positive",
        });
    }
    Decimal::from_f64_retain(width).ok_or_else(|| ConfigError::InvalidValue {
        field: "wing_width",
        value: width.to_string(),
        reason: "iron butterfly wing width is not representable as Decimal",
    })
}

/// Build the pure `ComposedStrategy` (`SignalSpec × VehicleSpec`) from `BacktestConfig`.
pub fn build_composed_strategy(config: &BacktestConfig) -> Result<ComposedStrategy, ConfigError> {
    let rules = RuleEvaluator::new(config.build_rules_config()?);
    let min_iv_ratio = match config.selection.min_iv_ratio_basis {
        IvRatioBasis::TradedLegs => config.selection.min_iv_ratio,
        IvRatioBasis::Atm7Over30 => None,
    };
    let unit_wing = WingWidthSpec::Absolute(Decimal::ONE);

    let (signal_name, timing, vehicle_id, wing_width, strategy_min_iv_ratio) = match config.spread {
        SpreadType::Calendar => {
            let vehicle_id = match config.option_type.unwrap_or(CallPut::Call) {
                CallPut::Call => "calendar-call",
                CallPut::Put => "calendar-put",
            };
            (
                "calendar_spread",
                TimingStrategy::for_earnings(config.timing),
                vehicle_id,
                unit_wing,
                min_iv_ratio,
            )
        }
        SpreadType::IronButterfly => (
            "short_iron_butterfly",
            TimingStrategy::for_earnings(config.timing),
            "iron-butterfly-short",
            WingWidthSpec::Absolute(validated_wing_width(config.wing_width)?),
            None,
        ),
        SpreadType::LongIronButterfly => (
            "long_iron_butterfly",
            TimingStrategy::for_earnings(config.timing),
            "iron-butterfly-long",
            WingWidthSpec::Absolute(validated_wing_width(config.wing_width)?),
            None,
        ),
        SpreadType::Straddle => (
            "long_straddle",
            TimingStrategy::for_straddle(
                config.timing,
                config.straddle_entry_days,
                config.straddle_exit_days,
            ),
            "straddle-long",
            unit_wing,
            None,
        ),
        SpreadType::ShortStraddle => (
            "short_straddle",
            TimingStrategy::for_straddle(
                config.timing,
                config.straddle_entry_days,
                config.straddle_exit_days,
            ),
            "straddle-short",
            unit_wing,
            None,
        ),
        SpreadType::PostEarningsStraddle => (
            "post_earnings_straddle",
            TimingStrategy::for_post_earnings(config.timing, config.post_earnings_holding_days),
            "straddle-long",
            unit_wing,
            None,
        ),
        SpreadType::CalendarStraddle => (
            "calendar_straddle",
            TimingStrategy::for_earnings(config.timing),
            "calendar-straddle",
            unit_wing,
            None,
        ),
    };

    let expiries = config.expiry_schedule();
    let vehicle =
        VehicleSpec::parse_for_schedule(vehicle_id, wing_width, &expiries).map_err(|reason| {
            ConfigError::InvalidVehicle {
                vehicle: vehicle_id.to_string(),
                reason,
            }
        })?;
    let signal = SignalSpec::new(signal_name, timing, rules);
    Ok(ComposedStrategy::new(signal, vehicle).with_min_iv_ratio(strategy_min_iv_ratio))
}

/// Build the `StrikeSelector` from `BacktestConfig`.
pub fn build_strike_selector(config: &BacktestConfig) -> Box<dyn StrikeSelector> {
    match config.selection_strategy {
        SelectionType::ATM => Box::new(
            ATMStrategy::new(config.selection.clone())
                .with_strike_match_mode(config.strike_match_mode),
        ),
        SelectionType::Delta => Box::new(
            DeltaStrategy::fixed(config.target_delta, config.selection.clone())
                .with_strike_match_mode(config.strike_match_mode)
                .with_vol_model(config.vol_model),
        ),
        SelectionType::DeltaScan => Box::new(
            DeltaStrategy::scanning(
                config.delta_range,
                config.delta_scan_steps,
                config.selection.clone(),
            )
            .with_strike_match_mode(config.strike_match_mode)
            .with_vol_model(config.vol_model),
        ),
    }
}

/// Build `ExecutionConfig` from `BacktestConfig`.
pub fn build_execution_config(config: &BacktestConfig) -> ExecutionConfig {
    let max_leg_iv = config.max_leg_iv.or(config.max_entry_iv);
    let base_config = match config.spread {
        SpreadType::Calendar => ExecutionConfig::for_calendar_spread(max_leg_iv),
        SpreadType::IronButterfly | SpreadType::LongIronButterfly => {
            ExecutionConfig::for_iron_butterfly(max_leg_iv)
        }
        SpreadType::Straddle | SpreadType::ShortStraddle | SpreadType::PostEarningsStraddle => {
            ExecutionConfig::for_straddle(max_leg_iv)
        }
        SpreadType::CalendarStraddle => ExecutionConfig::for_calendar_straddle(max_leg_iv),
    };

    let exec_config = base_config
        .with_min_entry_cost(config.entry_checks.min_entry_cost.for_spread(config.spread))
        .with_trading_costs(config.trading_costs.clone())
        .with_margin_config(config.margin.clone())
        .with_capture_daily_marks(config.capture_daily_marks);

    let exec_config = if config.hedge_config.is_enabled() {
        exec_config.with_hedging(config.hedge_config.clone())
    } else {
        exec_config
    };

    match &config.attribution_config {
        Some(attribution) if attribution.enabled => {
            exec_config.with_attribution(attribution.clone())
        }
        _ => exec_config,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_composed_strategy_rejects_invalid_iron_butterfly_wing_width() {
        for spread in [SpreadType::IronButterfly, SpreadType::LongIronButterfly] {
            for bad in [0.0, -5.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                let cfg = BacktestConfig {
                    spread,
                    wing_width: bad,
                    ..BacktestConfig::default()
                };
                let err = match build_composed_strategy(&cfg) {
                    Ok(_) => panic!("expected error for {spread:?} wing_width={bad}"),
                    Err(e) => e,
                };
                assert!(
                    matches!(
                        err,
                        ConfigError::InvalidValue {
                            field: "wing_width",
                            ..
                        }
                    ),
                    "unexpected error for {spread:?} wing_width={bad}: {err:?}"
                );
            }
            let ok_cfg = BacktestConfig {
                spread,
                wing_width: 10.0,
                ..BacktestConfig::default()
            };
            assert!(build_composed_strategy(&ok_cfg).is_ok());
        }

        // Non-iron-butterfly configs do not fail on wing_width.
        let cal_cfg = BacktestConfig {
            spread: SpreadType::Calendar,
            wing_width: 0.0,
            ..BacktestConfig::default()
        };
        assert!(build_composed_strategy(&cal_cfg).is_ok());
    }
}
