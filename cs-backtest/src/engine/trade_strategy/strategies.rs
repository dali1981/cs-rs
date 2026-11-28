//! Thin adapters bridging `cs_strategy::strategies::*` to `TradeStrategy<R>` (dissolved in S04).

use super::*;
use cs_strategy::strategies as pure;
use cs_strategy::{OptionsStrategy, StrategyContext};

// ============================================================================
// Concrete Strategy Implementations (wrapping pure cs-strategy definitions)
// ============================================================================

/// Calendar Spread Strategy
pub struct CalendarSpreadStrategy {
    pure: pure::CalendarSpreadStrategy,
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
}

impl CalendarSpreadStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        let min_iv_ratio = match config.selection.min_iv_ratio_basis {
            IvRatioBasis::TradedLegs => config.selection.min_iv_ratio,
            IvRatioBasis::Atm7Over30 => None,
        };
        Ok(Self {
            pure: pure::CalendarSpreadStrategy::new(
                timing,
                rule_evaluator,
                config.option_type.unwrap_or(finq_core::OptionType::Call),
                min_iv_ratio,
            ),
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
        })
    }

    pub fn with_option_type(mut self, option_type: finq_core::OptionType) -> Self {
        self.pure = self.pure.with_option_type(option_type);
        self
    }
}

impl TradeStrategy<CalendarSpreadResult> for CalendarSpreadStrategy {
    type Trade = CalendarSpread;
    type Pricer = CalendarSpreadPricer;

    fn timing(&self) -> &TimingStrategy {
        self.pure.timing()
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        self.pure.rules()
    }

    fn create_pricer(&self) -> Self::Pricer {
        CalendarSpreadPricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let strat_ctx = StrategyContext {
            event: ctx.event,
            entry_time: ctx.entry_time,
            spot: &ctx.data.spot,
            surface: &ctx.data.surface,
            criteria: ctx.criteria,
        };
        self.pure.select_trade(&strat_ctx, ctx.selector)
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
}

/// Iron Butterfly Strategy
pub struct IronButterflyStrategy {
    pure: pure::ShortIronButterflyStrategy,
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
}

impl IronButterflyStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        let wing_width =
            Decimal::from_f64_retain(config.wing_width).unwrap_or_else(|| Decimal::new(5, 0));
        Ok(Self {
            pure: pure::ShortIronButterflyStrategy::new(timing, rule_evaluator, wing_width),
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
        })
    }

    pub fn with_wing_width(mut self, wing_width: Decimal) -> Self {
        self.pure = self.pure.with_wing_width(wing_width);
        self
    }
}

impl TradeStrategy<IronButterflyResult> for IronButterflyStrategy {
    type Trade = IronButterfly;
    type Pricer = IronButterflyCompositePricer;

    fn timing(&self) -> &TimingStrategy {
        self.pure.timing()
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        self.pure.rules()
    }

    fn create_pricer(&self) -> Self::Pricer {
        IronButterflyCompositePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let strat_ctx = StrategyContext {
            event: ctx.event,
            entry_time: ctx.entry_time,
            spot: &ctx.data.spot,
            surface: &ctx.data.surface,
            criteria: ctx.criteria,
        };
        self.pure.select_trade(&strat_ctx, ctx.selector)
    }
}

/// Long Iron Butterfly Strategy (buy ATM straddle, sell wings - profits from volatility)
pub struct LongIronButterflyStrategy {
    pure: pure::LongIronButterflyStrategy,
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
}

impl LongIronButterflyStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        let wing_width =
            Decimal::from_f64_retain(config.wing_width).unwrap_or_else(|| Decimal::new(5, 0));
        Ok(Self {
            pure: pure::LongIronButterflyStrategy::new(timing, rule_evaluator, wing_width),
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
        })
    }

    pub fn with_wing_width(mut self, wing_width: Decimal) -> Self {
        self.pure = self.pure.with_wing_width(wing_width);
        self
    }
}

impl TradeStrategy<IronButterflyResult> for LongIronButterflyStrategy {
    type Trade = LongIronButterfly;
    type Pricer = LongIronButterflyCompositePricer;

    fn timing(&self) -> &TimingStrategy {
        self.pure.timing()
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        self.pure.rules()
    }

    fn create_pricer(&self) -> Self::Pricer {
        LongIronButterflyCompositePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let strat_ctx = StrategyContext {
            event: ctx.event,
            entry_time: ctx.entry_time,
            spot: &ctx.data.spot,
            surface: &ctx.data.surface,
            criteria: ctx.criteria,
        };
        self.pure.select_trade(&strat_ctx, ctx.selector)
    }
}

/// Long Straddle Strategy (pre-earnings)
pub struct LongStraddleStrategy {
    pure: pure::LongStraddleStrategy,
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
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
            pure: pure::LongStraddleStrategy::new(timing, rule_evaluator, config.min_straddle_dte),
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
        })
    }
}

impl TradeStrategy<StraddleResult> for LongStraddleStrategy {
    type Trade = LongStraddle;
    type Pricer = CompositePricer;

    fn timing(&self) -> &TimingStrategy {
        self.pure.timing()
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        self.pure.rules()
    }

    fn create_pricer(&self) -> Self::Pricer {
        CompositePricer::with_pricing_model(self.pricing_model).with_fill_policy(self.fill_policy)
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let strat_ctx = StrategyContext {
            event: ctx.event,
            entry_time: ctx.entry_time,
            spot: &ctx.data.spot,
            surface: &ctx.data.surface,
            criteria: ctx.criteria,
        };
        self.pure.select_trade(&strat_ctx, ctx.selector)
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
}

/// Short Straddle Strategy (pre-earnings)
pub struct ShortStraddleStrategy {
    pure: pure::ShortStraddleStrategy,
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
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
            pure: pure::ShortStraddleStrategy::new(timing, rule_evaluator, config.min_straddle_dte),
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
        })
    }
}

impl TradeStrategy<StraddleResult> for ShortStraddleStrategy {
    type Trade = ShortStraddle;
    type Pricer = ShortStraddlePricer;

    fn timing(&self) -> &TimingStrategy {
        self.pure.timing()
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        self.pure.rules()
    }

    fn create_pricer(&self) -> Self::Pricer {
        ShortStraddlePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let strat_ctx = StrategyContext {
            event: ctx.event,
            entry_time: ctx.entry_time,
            spot: &ctx.data.spot,
            surface: &ctx.data.surface,
            criteria: ctx.criteria,
        };
        self.pure.select_trade(&strat_ctx, ctx.selector)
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
}

/// Post-Earnings Straddle Strategy
pub struct PostEarningsStraddleStrategy {
    pure: pure::PostEarningsStraddleStrategy,
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
}

impl PostEarningsStraddleStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing =
            TimingStrategy::for_post_earnings(config.timing, config.post_earnings_holding_days);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            pure: pure::PostEarningsStraddleStrategy::new(
                timing,
                rule_evaluator,
                config.min_straddle_dte,
            ),
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
        })
    }
}

impl TradeStrategy<StraddleResult> for PostEarningsStraddleStrategy {
    type Trade = LongStraddle;
    type Pricer = CompositePricer;

    fn timing(&self) -> &TimingStrategy {
        self.pure.timing()
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        self.pure.rules()
    }

    fn create_pricer(&self) -> Self::Pricer {
        CompositePricer::with_pricing_model(self.pricing_model).with_fill_policy(self.fill_policy)
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let strat_ctx = StrategyContext {
            event: ctx.event,
            entry_time: ctx.entry_time,
            spot: &ctx.data.spot,
            surface: &ctx.data.surface,
            criteria: ctx.criteria,
        };
        self.pure.select_trade(&strat_ctx, ctx.selector)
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
}

/// Calendar Straddle Strategy
pub struct CalendarStraddleStrategy {
    pure: pure::CalendarStraddleStrategy,
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
}

impl CalendarStraddleStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            pure: pure::CalendarStraddleStrategy::new(timing, rule_evaluator),
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
        })
    }
}

impl TradeStrategy<CalendarStraddleResult> for CalendarStraddleStrategy {
    type Trade = CalendarStraddle;
    type Pricer = CalendarStraddleCompositePricer;

    fn timing(&self) -> &TimingStrategy {
        self.pure.timing()
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        self.pure.rules()
    }

    fn create_pricer(&self) -> Self::Pricer {
        CalendarStraddleCompositePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let strat_ctx = StrategyContext {
            event: ctx.event,
            entry_time: ctx.entry_time,
            spot: &ctx.data.spot,
            surface: &ctx.data.surface,
            criteria: ctx.criteria,
        };
        self.pure.select_trade(&strat_ctx, ctx.selector)
    }
}

// ============================================================================
// Strategy Factory
// ============================================================================

use crate::config::SpreadType;

/// Enum wrapper for type-erased strategy dispatch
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
