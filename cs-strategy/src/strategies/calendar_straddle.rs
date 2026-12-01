use cs_domain::entities::CalendarStraddle;
use cs_domain::strike_selection::SelectionError;

use crate::rules::RuleEvaluator;
use crate::selection::StrikeSelector;
use crate::strategy::{OptionsStrategy, StrategyContext};
use crate::timing::TimingStrategy;

/// Pure Calendar Straddle Strategy: short near ATM straddle + long far ATM straddle (4 legs).
#[derive(Clone)]
pub struct CalendarStraddleStrategy {
    timing: TimingStrategy,
    rules: RuleEvaluator,
}

impl CalendarStraddleStrategy {
    pub fn new(timing: TimingStrategy, rules: RuleEvaluator) -> Self {
        Self { timing, rules }
    }
}

impl OptionsStrategy for CalendarStraddleStrategy {
    type Trade = CalendarStraddle;

    fn name(&self) -> &'static str {
        "calendar_straddle"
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
        selector.select_calendar_straddle(ctx.spot, ctx.surface, &ctx.criteria)
    }
}
