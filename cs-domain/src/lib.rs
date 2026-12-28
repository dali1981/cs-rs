// cs-domain: Core business logic and domain models
//
// Calendar spreads, trading strategies, repositories, domain services.

/// Standard options contract multiplier (100 shares per contract)
pub const CONTRACT_MULTIPLIER: i32 = 100;

pub mod accounting;
pub mod artifacts;
pub mod config;
pub mod datetime;
pub mod entities;
pub mod hedging;
pub mod investment;
pub mod payoff;
pub mod pnl;
pub mod position;
pub mod repositories;
pub mod rules;
pub mod strike_selection;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod timing;
pub mod trade;
pub mod trading_costs;
pub mod trading_period;
pub mod value_objects;

// Re-exports for convenience
pub use datetime::{eastern_to_utc, MarketTime, TradingDate, TradingTimestamp, YEAR_DAYS};
pub use entities::*;
pub use strike_selection::{
    ExpiryRule, ExpirySchedule, IvRatioBasis, StrategyError, StrikeMatchMode,
    TradeSelectionCriteria,
};
pub use value_objects::*;

pub use accounting::{
    margin_engine_for_config, BprInputs, BprSnapshot, BprSummary, BprTimeline, CapitalBreakdown,
    CapitalCalculationMethod, CapitalRequirement, HasAccounting, HedgeInput, MarginCalculator,
    MarginConfig, MarginMode, OptionLegInput, OptionRight, OptionsMarginConfig, ReturnBasis,
    StockMarginConfig, StockMarginMode, TradeAccounting, TradeStatistics,
};
pub use config::FilterCriteria;
pub use hedging::*;
pub use payoff::{
    has_entry_static_arb_violation, theoretical_max_loss_per_share,
    unclamped_max_terminal_pnl_per_share, unclamped_min_terminal_pnl_per_share, wider_wing_width,
};
pub use pnl::{per_trade_sharpe, sample_std, PnlStatistics, ToPnlRecord, TradePnlRecord};
pub use position::{
    DailyAttribution, DailyMarkSnapshot, PositionAttribution, PositionGreeks, PositionSnapshot,
};
pub use repositories::*;
pub use rules::{
    EventRule, FileRulesConfig, MarketRule, RuleError, RuleLevel, RulesConfig, TradeRule,
};
pub use timing::*;
pub use trade::{CompositeTrade, LegPosition, TradeResult};
pub use trading_costs::{
    ApplyCosts, CostPreset, HasTradingCost, LegContext, TradeSide, TradingContext, TradingCost,
    TradingCostBreakdown, TradingCostCalculator, TradingCostConfig,
};
pub use trading_period::{
    TimingError, TradableEvent, TradingPeriod, TradingPeriodSpec, TradingRange,
};
