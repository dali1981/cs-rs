//! Pure options strategy definitions, strike selection, timing schedules, and entry rules.
//!
//! Depends ONLY on `cs-domain` and `cs-analytics` — completely blind to pricing models,
//! fill policies, hedging, margin, and backtest execution loops.

pub mod market_snapshot;
pub mod rules;
pub mod selection;
pub mod strategies;
pub mod strategy;
pub mod timing;

pub use market_snapshot::{MarketSnapshot, PreparedData};
pub use rules::RuleEvaluator;
pub use selection::{
    ATMStrategy, DeltaScanMode, DeltaStrategy, StrikeSelector, SymmetricMultiLegSelector,
};
pub use strategies::{
    CalendarSpreadStrategy, CalendarStraddleStrategy, LongIronButterflyStrategy,
    LongStraddleStrategy, PostEarningsStraddleStrategy, ShortIronButterflyStrategy,
    ShortStraddleStrategy, StrategyCatalog,
};
pub use strategy::{EntryMetrics, OptionsStrategy, StrategyContext, StrategyRejection};
pub use timing::TimingStrategy;
