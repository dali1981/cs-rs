use crate::rules::RuleEvaluator;
use crate::strategies::{
    CalendarSpreadStrategy, CalendarStraddleStrategy, LongIronButterflyStrategy,
    LongStraddleStrategy, PostEarningsStraddleStrategy, ShortIronButterflyStrategy,
    ShortStraddleStrategy,
};
use crate::timing::TimingStrategy;

/// Enum dispatch over all 7 pure options strategies.
#[derive(Clone)]
pub enum StrategyCatalog {
    CalendarSpread(CalendarSpreadStrategy),
    ShortIronButterfly(ShortIronButterflyStrategy),
    LongIronButterfly(LongIronButterflyStrategy),
    LongStraddle(LongStraddleStrategy),
    ShortStraddle(ShortStraddleStrategy),
    PostEarningsStraddle(PostEarningsStraddleStrategy),
    CalendarStraddle(CalendarStraddleStrategy),
}

impl StrategyCatalog {
    pub fn timing(&self) -> &TimingStrategy {
        use crate::strategy::OptionsStrategy;
        match self {
            Self::CalendarSpread(s) => s.timing(),
            Self::ShortIronButterfly(s) => s.timing(),
            Self::LongIronButterfly(s) => s.timing(),
            Self::LongStraddle(s) => s.timing(),
            Self::ShortStraddle(s) => s.timing(),
            Self::PostEarningsStraddle(s) => s.timing(),
            Self::CalendarStraddle(s) => s.timing(),
        }
    }

    pub fn rules(&self) -> &RuleEvaluator {
        use crate::strategy::OptionsStrategy;
        match self {
            Self::CalendarSpread(s) => s.rules(),
            Self::ShortIronButterfly(s) => s.rules(),
            Self::LongIronButterfly(s) => s.rules(),
            Self::LongStraddle(s) => s.rules(),
            Self::ShortStraddle(s) => s.rules(),
            Self::PostEarningsStraddle(s) => s.rules(),
            Self::CalendarStraddle(s) => s.rules(),
        }
    }
}
