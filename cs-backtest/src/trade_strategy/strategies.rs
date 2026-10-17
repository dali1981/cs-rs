//! The concrete trade strategies and the dispatch enum that picks one from a `SpreadType`

use super::*;

// ============================================================================
// Concrete Strategy Implementations
// ============================================================================

/// Calendar Spread Strategy
pub struct CalendarSpreadStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    option_type: finq_core::OptionType,
    rule_evaluator: RuleEvaluator,
}

impl CalendarSpreadStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            option_type: config.option_type.unwrap_or(finq_core::OptionType::Call),
            rule_evaluator,
        })
    }

    pub fn with_option_type(mut self, option_type: finq_core::OptionType) -> Self {
        self.option_type = option_type;
        self
    }
}

impl TradeStrategy<CalendarSpreadResult> for CalendarSpreadStrategy {
    type Trade = CalendarSpread;
    type Pricer = CalendarSpreadPricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        CalendarSpreadPricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        ctx.selector.select_calendar_spread(
            &ctx.data.spot,
            &ctx.data.surface,
            self.option_type,
            ctx.criteria,
        )
    }

    /// Receives `min_iv_ratio` only on the traded-legs basis
    fn apply_filter(&self, result: &CalendarSpreadResult, min_iv_ratio: Option<f64>) -> bool {
        passes_min_iv_ratio(result.success, result.iv_ratio_entry, min_iv_ratio)
    }

    fn create_filter_error(
        &self,
        result: &CalendarSpreadResult,
        event: &EarningsEvent,
    ) -> Option<TradeGenerationError> {
        Some(iv_ratio_drop_error(event, result.iv_ratio_entry))
    }
    // Uses default execute_trade implementation
}

/// Iron Butterfly Strategy
pub struct IronButterflyStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    wing_width: Decimal,
    rule_evaluator: RuleEvaluator,
}

impl IronButterflyStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            wing_width: Decimal::from_f64_retain(config.wing_width)
                .unwrap_or_else(|| Decimal::new(5, 0)),
            rule_evaluator,
        })
    }

    pub fn with_wing_width(mut self, wing_width: Decimal) -> Self {
        self.wing_width = wing_width;
        self
    }
}

impl TradeStrategy<IronButterflyResult> for IronButterflyStrategy {
    type Trade = IronButterfly;
    type Pricer = IronButterflyCompositePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        IronButterflyCompositePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        ctx.selector.select_iron_butterfly(
            &ctx.data.spot,
            &ctx.data.surface,
            self.wing_width,
            ctx.criteria.min_short_dte,
            ctx.criteria.max_short_dte,
        )
    }
    // Uses default execute_trade implementation
}

/// Long Iron Butterfly Strategy (buy ATM straddle, sell wings - profits from volatility)
pub struct LongIronButterflyStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    wing_width: Decimal,
    rule_evaluator: RuleEvaluator,
}

impl LongIronButterflyStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            wing_width: Decimal::from_f64_retain(config.wing_width)
                .unwrap_or_else(|| Decimal::new(5, 0)),
            rule_evaluator,
        })
    }

    pub fn with_wing_width(mut self, wing_width: Decimal) -> Self {
        self.wing_width = wing_width;
        self
    }
}

impl TradeStrategy<IronButterflyResult> for LongIronButterflyStrategy {
    type Trade = LongIronButterfly;
    type Pricer = LongIronButterflyCompositePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        LongIronButterflyCompositePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        ctx.selector.select_long_iron_butterfly(
            &ctx.data.spot,
            &ctx.data.surface,
            self.wing_width,
            ctx.criteria.min_short_dte,
            ctx.criteria.max_short_dte,
        )
    }
    // Uses default execute_trade implementation
}

/// Long Straddle Strategy (pre-earnings)
pub struct LongStraddleStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    /// Entry rules evaluator (checks IV slope, etc.)
    rule_evaluator: RuleEvaluator,
    /// Minimum days from entry to expiration
    min_straddle_dte: i32,
}

impl LongStraddleStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_straddle(
            config.timing,
            config.straddle_entry_days,
            config.straddle_exit_days,
        );
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);

        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            rule_evaluator,
            min_straddle_dte: config.min_straddle_dte,
        })
    }
}

impl TradeStrategy<StraddleResult> for LongStraddleStrategy {
    type Trade = LongStraddle;
    type Pricer = CompositePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        CompositePricer::with_pricing_model(self.pricing_model).with_fill_policy(self.fill_policy)
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let min_expiration = straddle_min_expiration(
            ctx.entry_time.date_naive(),
            ctx.criteria.min_short_dte,
            self.min_straddle_dte,
        );
        ctx.selector
            .select_long_straddle(&ctx.data.spot, &ctx.data.surface, min_expiration)
    }

    fn validate_selection(
        &self,
        trade: &Self::Trade,
        ctx: &SelectionContext<'_>,
    ) -> Result<(), TradeGenerationError> {
        let entry_date = ctx.entry_time.date_naive();
        ensure_straddle_max_dte(
            ctx.event,
            entry_date,
            trade.expiration(),
            ctx.criteria.max_short_dte,
        )
    }
    // Uses default execute_trade implementation
}

/// Short Straddle Strategy (pre-earnings)
pub struct ShortStraddleStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    /// Entry rules evaluator (checks IV slope, etc.)
    rule_evaluator: RuleEvaluator,
    /// Minimum days from entry to expiration
    min_straddle_dte: i32,
}

impl ShortStraddleStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_straddle(
            config.timing,
            config.straddle_entry_days,
            config.straddle_exit_days,
        );
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);

        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            rule_evaluator,
            min_straddle_dte: config.min_straddle_dte,
        })
    }
}

impl TradeStrategy<StraddleResult> for ShortStraddleStrategy {
    type Trade = ShortStraddle;
    type Pricer = ShortStraddlePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        ShortStraddlePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let min_expiration = straddle_min_expiration(
            ctx.entry_time.date_naive(),
            ctx.criteria.min_short_dte,
            self.min_straddle_dte,
        );
        ctx.selector
            .select_short_straddle(&ctx.data.spot, &ctx.data.surface, min_expiration)
    }

    fn validate_selection(
        &self,
        trade: &Self::Trade,
        ctx: &SelectionContext<'_>,
    ) -> Result<(), TradeGenerationError> {
        let entry_date = ctx.entry_time.date_naive();
        ensure_straddle_max_dte(
            ctx.event,
            entry_date,
            trade.expiration(),
            ctx.criteria.max_short_dte,
        )
    }
    // Uses default execute_trade implementation
}

/// Post-Earnings Straddle Strategy
pub struct PostEarningsStraddleStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    rule_evaluator: RuleEvaluator,
    /// Minimum days from entry to expiration
    min_straddle_dte: i32,
}

impl PostEarningsStraddleStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing =
            TimingStrategy::for_post_earnings(config.timing, config.post_earnings_holding_days);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            rule_evaluator,
            min_straddle_dte: config.min_straddle_dte,
        })
    }
}

impl TradeStrategy<StraddleResult> for PostEarningsStraddleStrategy {
    type Trade = LongStraddle;
    type Pricer = CompositePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        CompositePricer::with_pricing_model(self.pricing_model).with_fill_policy(self.fill_policy)
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let min_expiration = straddle_min_expiration(
            ctx.entry_time.date_naive(),
            ctx.criteria.min_short_dte,
            self.min_straddle_dte,
        );
        ctx.selector
            .select_long_straddle(&ctx.data.spot, &ctx.data.surface, min_expiration)
    }

    fn validate_selection(
        &self,
        trade: &Self::Trade,
        ctx: &SelectionContext<'_>,
    ) -> Result<(), TradeGenerationError> {
        let entry_date = ctx.entry_time.date_naive();
        ensure_straddle_max_dte(
            ctx.event,
            entry_date,
            trade.expiration(),
            ctx.criteria.max_short_dte,
        )
    }
    // Uses default execute_trade implementation
}

/// Calendar Straddle Strategy
pub struct CalendarStraddleStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    rule_evaluator: RuleEvaluator,
}

impl CalendarStraddleStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            rule_evaluator,
        })
    }
}

impl TradeStrategy<CalendarStraddleResult> for CalendarStraddleStrategy {
    type Trade = CalendarStraddle;
    type Pricer = CalendarStraddleCompositePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        CalendarStraddleCompositePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        ctx.selector
            .select_calendar_straddle(&ctx.data.spot, &ctx.data.surface, ctx.criteria)
    }
    // Uses default execute_trade implementation
}

// ============================================================================
// Strategy Factory
// ============================================================================

use crate::config::SpreadType;

/// Enum wrapper for type-erased strategy dispatch
///
/// This allows `execute()` to work with different result types through
/// the `UnifiedBacktestResult` enum.
pub enum StrategyDispatch {
    CalendarSpread(CalendarSpreadStrategy),
    IronButterfly(IronButterflyStrategy),
    LongIronButterfly(LongIronButterflyStrategy),
    LongStraddle(LongStraddleStrategy),
    ShortStraddle(ShortStraddleStrategy),
    PostEarningsStraddle(PostEarningsStraddleStrategy),
    CalendarStraddle(CalendarStraddleStrategy),
}

impl StrategyDispatch {
    /// Create a strategy from SpreadType and config
    pub fn from_config(
        spread_type: SpreadType,
        config: &BacktestConfig,
    ) -> Result<Self, ConfigError> {
        Ok(match spread_type {
            SpreadType::Calendar => {
                StrategyDispatch::CalendarSpread(CalendarSpreadStrategy::new(config)?)
            }
            SpreadType::IronButterfly => {
                StrategyDispatch::IronButterfly(IronButterflyStrategy::new(config)?)
            }
            SpreadType::LongIronButterfly => {
                StrategyDispatch::LongIronButterfly(LongIronButterflyStrategy::new(config)?)
            }
            SpreadType::Straddle => {
                StrategyDispatch::LongStraddle(LongStraddleStrategy::new(config)?)
            }
            SpreadType::ShortStraddle => {
                StrategyDispatch::ShortStraddle(ShortStraddleStrategy::new(config)?)
            }
            SpreadType::PostEarningsStraddle => {
                StrategyDispatch::PostEarningsStraddle(PostEarningsStraddleStrategy::new(config)?)
            }
            SpreadType::CalendarStraddle => {
                StrategyDispatch::CalendarStraddle(CalendarStraddleStrategy::new(config)?)
            }
        })
    }
}
