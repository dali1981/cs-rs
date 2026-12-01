use cs_domain::entities::CalendarSpread;
use cs_domain::strike_selection::SelectionError;
use finq_core::OptionType;

use crate::rules::RuleEvaluator;
use crate::selection::StrikeSelector;
use crate::strategy::{EntryMetrics, OptionsStrategy, StrategyContext, StrategyRejection};
use crate::timing::TimingStrategy;

/// Pure Calendar Spread Strategy: short near + long far option at ATM or target delta.
#[derive(Clone)]
pub struct CalendarSpreadStrategy {
    timing: TimingStrategy,
    rules: RuleEvaluator,
    option_type: OptionType,
    min_iv_ratio: Option<f64>,
}

impl CalendarSpreadStrategy {
    pub fn new(
        timing: TimingStrategy,
        rules: RuleEvaluator,
        option_type: OptionType,
        min_iv_ratio: Option<f64>,
    ) -> Self {
        Self {
            timing,
            rules,
            option_type,
            min_iv_ratio,
        }
    }

    pub fn option_type(&self) -> OptionType {
        self.option_type
    }

    pub fn min_iv_ratio(&self) -> Option<f64> {
        self.min_iv_ratio
    }

    pub fn with_option_type(mut self, option_type: OptionType) -> Self {
        self.option_type = option_type;
        self
    }
}

impl OptionsStrategy for CalendarSpreadStrategy {
    type Trade = CalendarSpread;

    fn name(&self) -> &'static str {
        "calendar_spread"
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
        selector.select_calendar_spread(ctx.spot, ctx.surface, self.option_type, &ctx.criteria)
    }

    /// `min_iv_ratio` on the traded-legs basis: the calendar's entry IV ratio,
    /// short leg over long leg (RS-1.7). A failed trade passes so it keeps its
    /// own failure reason; a priced trade without a ratio (a leg IV is missing)
    /// cannot be checked and fails.
    fn check_entry_metrics(&self, metrics: &EntryMetrics) -> Result<(), StrategyRejection> {
        let Some(min_ratio) = self.min_iv_ratio else {
            return Ok(());
        };
        if !metrics.success {
            return Ok(());
        }
        match metrics.iv_ratio_entry {
            Some(ratio) if ratio >= min_ratio => Ok(()),
            Some(ratio) => Err(StrategyRejection {
                reason: "IV_RATIO_BELOW_MIN",
                details: format!("iv_ratio_entry: {:.3}", ratio),
                phase: "filter",
            }),
            None => Err(StrategyRejection {
                reason: "IV_RATIO_UNAVAILABLE",
                details: "iv_ratio_entry: missing leg IV".to_string(),
                phase: "filter",
            }),
        }
    }
}
