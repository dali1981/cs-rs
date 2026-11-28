use crate::config::{BacktestConfig, ConfigError, MinEntryCostExt, SelectionType, SpreadType};
use cs_analytics::PricingModel;
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::{
    FillPolicy, FilterCriteria, HedgeCapitalBasis, IvRatioBasis, ReturnBasis, TradingPeriodSpec,
    TradingRange,
};
use cs_position::ExecutionConfig;
use cs_strategy::selection::{ATMStrategy, DeltaStrategy, StrikeSelector};
use cs_strategy::strategies::{
    CalendarSpreadStrategy, CalendarStraddleStrategy, LongIronButterflyStrategy,
    LongStraddleStrategy, PostEarningsStraddleStrategy, ShortIronButterflyStrategy,
    ShortStraddleStrategy, StrategyCatalog,
};
use cs_strategy::{RuleEvaluator, TimingStrategy};
use rust_decimal::Decimal;

/// Pre-built collaborators and run parameters injected into `BacktestUseCase`.
pub struct BacktestDependencies {
    pub strategy: StrategyCatalog,
    pub selector: Box<dyn StrikeSelector>,
    pub exec_config: ExecutionConfig,
    pub pricing_model: PricingModel,
    pub fill_policy: FillPolicy,
    pub trading_range: TradingRange,
    pub timing_spec: TradingPeriodSpec,
    pub filter_criteria: FilterCriteria,
    pub criteria: ExpirationCriteria,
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
) -> Result<BacktestDependencies, ConfigError> {
    config.validate()?;
    let timing_spec = config
        .timing_spec()
        .map_err(|e| ConfigError::Timing(e.to_string()))?;

    let strategy = build_strategy_catalog(config)?;
    let selector = build_strike_selector(config);
    let exec_config = build_execution_config(config);
    let criteria = ExpirationCriteria::new(
        config.selection.min_short_dte,
        config.selection.max_short_dte,
        config.selection.min_long_dte,
        config.selection.max_long_dte,
    );

    Ok(BacktestDependencies {
        strategy,
        selector,
        exec_config,
        pricing_model: config.pricing_model,
        fill_policy: config.fill_policy,
        trading_range: config.trading_range(),
        timing_spec,
        filter_criteria: config.filter_criteria(),
        criteria,
        parallel: config.parallel,
        return_basis: config.return_basis,
        hedge_capital_basis: config.hedge_config.capital_basis,
        hedge_margin_rate: config.hedge_config.margin_rate,
        earnings_source_label: config.earnings_source.to_string(),
    })
}

/// Build the pure `StrategyCatalog` from `BacktestConfig`.
pub fn build_strategy_catalog(config: &BacktestConfig) -> Result<StrategyCatalog, ConfigError> {
    let rules = RuleEvaluator::new(config.build_rules_config()?);
    let wing_width = Decimal::from_f64_retain(config.wing_width).unwrap_or(Decimal::new(5, 0));
    let min_iv_ratio = match config.selection.min_iv_ratio_basis {
        IvRatioBasis::TradedLegs => config.selection.min_iv_ratio,
        IvRatioBasis::Atm7Over30 => None,
    };

    Ok(match config.spread {
        SpreadType::Calendar => StrategyCatalog::CalendarSpread(CalendarSpreadStrategy::new(
            TimingStrategy::for_earnings(config.timing),
            rules,
            config.option_type.unwrap_or(finq_core::OptionType::Call),
            min_iv_ratio,
        )),
        SpreadType::IronButterfly => {
            StrategyCatalog::ShortIronButterfly(ShortIronButterflyStrategy::new(
                TimingStrategy::for_earnings(config.timing),
                rules,
                wing_width,
            ))
        }
        SpreadType::LongIronButterfly => {
            StrategyCatalog::LongIronButterfly(LongIronButterflyStrategy::new(
                TimingStrategy::for_earnings(config.timing),
                rules,
                wing_width,
            ))
        }
        SpreadType::Straddle => StrategyCatalog::LongStraddle(LongStraddleStrategy::new(
            TimingStrategy::for_straddle(
                config.timing,
                config.straddle_entry_days,
                config.straddle_exit_days,
            ),
            rules,
            config.min_straddle_dte,
        )),
        SpreadType::ShortStraddle => StrategyCatalog::ShortStraddle(ShortStraddleStrategy::new(
            TimingStrategy::for_straddle(
                config.timing,
                config.straddle_entry_days,
                config.straddle_exit_days,
            ),
            rules,
            config.min_straddle_dte,
        )),
        SpreadType::PostEarningsStraddle => {
            StrategyCatalog::PostEarningsStraddle(PostEarningsStraddleStrategy::new(
                TimingStrategy::for_post_earnings(config.timing, config.post_earnings_holding_days),
                rules,
                config.min_straddle_dte,
            ))
        }
        SpreadType::CalendarStraddle => StrategyCatalog::CalendarStraddle(
            CalendarStraddleStrategy::new(TimingStrategy::for_earnings(config.timing), rules),
        ),
    })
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
        .with_margin_config(config.margin.clone());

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
