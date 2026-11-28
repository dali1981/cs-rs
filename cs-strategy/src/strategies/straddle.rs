use chrono::NaiveDate;
use cs_domain::entities::{LongStraddle, ShortStraddle};
use cs_domain::strike_selection::SelectionError;

use crate::rules::RuleEvaluator;
use crate::selection::StrikeSelector;
use crate::strategy::{OptionsStrategy, StrategyContext, StrategyRejection};
use crate::timing::TimingStrategy;

/// First expiration a straddle may use. `min_straddle_dte` (default 7) is a
/// floor on top of `min_short_dte`; it used to be validated and then never
/// read (RS-1.9).
pub fn straddle_min_expiration(
    entry_date: NaiveDate,
    min_short_dte: i32,
    min_straddle_dte: i32,
) -> NaiveDate {
    let min_dte = min_short_dte.max(min_straddle_dte).max(0);
    entry_date + chrono::Duration::days(min_dte as i64)
}

fn ensure_straddle_max_dte(
    entry_date: NaiveDate,
    expiration: NaiveDate,
    max_short_dte: i32,
) -> Result<(), StrategyRejection> {
    let dte = (expiration - entry_date).num_days() as i32;
    if dte <= max_short_dte {
        Ok(())
    } else {
        Err(StrategyRejection {
            reason: "EXPIRATION_OUT_OF_RANGE",
            details: format!("DTE {} > max_short_dte {}", dte, max_short_dte),
            phase: "filter",
        })
    }
}

/// Pure Long Straddle Strategy (pre-earnings).
#[derive(Clone)]
pub struct LongStraddleStrategy {
    timing: TimingStrategy,
    rules: RuleEvaluator,
    min_straddle_dte: i32,
}

impl LongStraddleStrategy {
    pub fn new(timing: TimingStrategy, rules: RuleEvaluator, min_straddle_dte: i32) -> Self {
        Self {
            timing,
            rules,
            min_straddle_dte,
        }
    }

    pub fn min_straddle_dte(&self) -> i32 {
        self.min_straddle_dte
    }
}

impl OptionsStrategy for LongStraddleStrategy {
    type Trade = LongStraddle;

    fn name(&self) -> &'static str {
        "long_straddle"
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
        let min_expiration = straddle_min_expiration(
            ctx.entry_time.date_naive(),
            ctx.criteria.min_short_dte,
            self.min_straddle_dte,
        );
        selector.select_long_straddle(ctx.spot, ctx.surface, min_expiration)
    }

    fn validate_structure(
        &self,
        trade: &Self::Trade,
        ctx: &StrategyContext<'_>,
    ) -> Result<(), StrategyRejection> {
        ensure_straddle_max_dte(
            ctx.entry_time.date_naive(),
            trade.expiration(),
            ctx.criteria.max_short_dte,
        )
    }
}

/// Pure Short Straddle Strategy (pre-earnings).
#[derive(Clone)]
pub struct ShortStraddleStrategy {
    timing: TimingStrategy,
    rules: RuleEvaluator,
    min_straddle_dte: i32,
}

impl ShortStraddleStrategy {
    pub fn new(timing: TimingStrategy, rules: RuleEvaluator, min_straddle_dte: i32) -> Self {
        Self {
            timing,
            rules,
            min_straddle_dte,
        }
    }

    pub fn min_straddle_dte(&self) -> i32 {
        self.min_straddle_dte
    }
}

impl OptionsStrategy for ShortStraddleStrategy {
    type Trade = ShortStraddle;

    fn name(&self) -> &'static str {
        "short_straddle"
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
        let min_expiration = straddle_min_expiration(
            ctx.entry_time.date_naive(),
            ctx.criteria.min_short_dte,
            self.min_straddle_dte,
        );
        selector.select_short_straddle(ctx.spot, ctx.surface, min_expiration)
    }

    fn validate_structure(
        &self,
        trade: &Self::Trade,
        ctx: &StrategyContext<'_>,
    ) -> Result<(), StrategyRejection> {
        ensure_straddle_max_dte(
            ctx.entry_time.date_naive(),
            trade.expiration(),
            ctx.criteria.max_short_dte,
        )
    }
}

/// Pure Post-Earnings Straddle Strategy (long ATM straddle entered after earnings).
#[derive(Clone)]
pub struct PostEarningsStraddleStrategy {
    timing: TimingStrategy,
    rules: RuleEvaluator,
    min_straddle_dte: i32,
}

impl PostEarningsStraddleStrategy {
    pub fn new(timing: TimingStrategy, rules: RuleEvaluator, min_straddle_dte: i32) -> Self {
        Self {
            timing,
            rules,
            min_straddle_dte,
        }
    }

    pub fn min_straddle_dte(&self) -> i32 {
        self.min_straddle_dte
    }
}

impl OptionsStrategy for PostEarningsStraddleStrategy {
    type Trade = LongStraddle;

    fn name(&self) -> &'static str {
        "post_earnings_straddle"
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
        let min_expiration = straddle_min_expiration(
            ctx.entry_time.date_naive(),
            ctx.criteria.min_short_dte,
            self.min_straddle_dte,
        );
        selector.select_long_straddle(ctx.spot, ctx.surface, min_expiration)
    }

    fn validate_structure(
        &self,
        trade: &Self::Trade,
        ctx: &StrategyContext<'_>,
    ) -> Result<(), StrategyRejection> {
        ensure_straddle_max_dte(
            ctx.entry_time.date_naive(),
            trade.expiration(),
            ctx.criteria.max_short_dte,
        )
    }
}
