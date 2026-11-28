use cs_domain::entities::{IronButterfly, LongIronButterfly};
use cs_domain::strike_selection::SelectionError;
use rust_decimal::Decimal;

use crate::rules::RuleEvaluator;
use crate::selection::StrikeSelector;
use crate::strategy::{OptionsStrategy, StrategyContext};
use crate::timing::TimingStrategy;

/// Pure Short Iron Butterfly Strategy: short ATM call/put + long OTM wings.
#[derive(Clone)]
pub struct ShortIronButterflyStrategy {
    timing: TimingStrategy,
    rules: RuleEvaluator,
    wing_width: Decimal,
}

impl ShortIronButterflyStrategy {
    pub fn new(timing: TimingStrategy, rules: RuleEvaluator, wing_width: Decimal) -> Self {
        Self {
            timing,
            rules,
            wing_width,
        }
    }

    pub fn wing_width(&self) -> Decimal {
        self.wing_width
    }

    pub fn with_wing_width(mut self, wing_width: Decimal) -> Self {
        self.wing_width = wing_width;
        self
    }
}

impl OptionsStrategy for ShortIronButterflyStrategy {
    type Trade = IronButterfly;

    fn name(&self) -> &'static str {
        "short_iron_butterfly"
    }

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rules(&self) -> &RuleEvaluator {
        &self.rules
    }

    fn select_trade(
        &self,
        ctx: &StrategyContext<'_>,
        selector: &dyn StrikeSelector,
    ) -> Result<Self::Trade, SelectionError> {
        selector.select_iron_butterfly(
            ctx.spot,
            ctx.surface,
            self.wing_width,
            ctx.criteria.min_short_dte,
            ctx.criteria.max_short_dte,
        )
    }
}

/// Pure Long Iron Butterfly Strategy: long ATM call/put + short OTM wings.
#[derive(Clone)]
pub struct LongIronButterflyStrategy {
    timing: TimingStrategy,
    rules: RuleEvaluator,
    wing_width: Decimal,
}

impl LongIronButterflyStrategy {
    pub fn new(timing: TimingStrategy, rules: RuleEvaluator, wing_width: Decimal) -> Self {
        Self {
            timing,
            rules,
            wing_width,
        }
    }

    pub fn wing_width(&self) -> Decimal {
        self.wing_width
    }

    pub fn with_wing_width(mut self, wing_width: Decimal) -> Self {
        self.wing_width = wing_width;
        self
    }
}

impl OptionsStrategy for LongIronButterflyStrategy {
    type Trade = LongIronButterfly;

    fn name(&self) -> &'static str {
        "long_iron_butterfly"
    }

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rules(&self) -> &RuleEvaluator {
        &self.rules
    }

    fn select_trade(
        &self,
        ctx: &StrategyContext<'_>,
        selector: &dyn StrikeSelector,
    ) -> Result<Self::Trade, SelectionError> {
        selector.select_long_iron_butterfly(
            ctx.spot,
            ctx.surface,
            self.wing_width,
            ctx.criteria.min_short_dte,
            ctx.criteria.max_short_dte,
        )
    }
}
