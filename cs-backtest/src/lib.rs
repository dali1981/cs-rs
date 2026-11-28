// cs-backtest: Backtest execution engine
//
// Organized into 4 internal layers:
// - engine: canonical BacktestUseCase, execution framework, trade_strategy, timing, run_contract
// - hedging: hedging_simulator, hedging_executor, delta_providers
// - post_trade: attribution, bpr, hedging_analytics
// - campaign: multi-session campaign execution

pub mod campaign;
pub mod config;
pub mod engine;
pub mod hedging;
pub mod post_trade;

// Preserve flat module paths for internal and external callers
pub use campaign::{
    campaign_config, campaign_use_case, session_executor, trade_executor, trade_executor_factory,
};
pub(crate) use engine::backtest_use_case_helpers;
pub use engine::{
    backtest_use_case, commands, execution, run_contract, timing_strategy, trade_strategy,
};
pub use hedging::{delta_providers, hedging_executor, hedging_simulator};
pub use post_trade::{attribution, bpr, hedging_analytics};

// Re-export pricing/vol/selection modules from cs-pricing
pub use cs_pricing::{
    composite_pricer, greeks_helpers, historical_volatility, iv_surface_builder, iv_validation,
    market_snapshot, multi_leg_pricer, rules, spread_pricer, strike_selection, trade_factory_impl,
};

// Application commands (clean boundary between CLI/config and use cases)
pub use commands::{
    BacktestPeriod, ExecutionSpec, FilterSet, RiskConfig, RunBacktestCommand, StrategySpec,
};

// Config
pub use campaign_config::CampaignConfig;
pub use config::{
    BacktestConfig, ConfigError, DataSourceConfig, EarningsProvider, EarningsSourceConfig,
    EntryChecks, MinEntryCost, SelectionType, SpreadType,
};

// Use cases
pub use backtest_use_case::{
    BacktestError, BacktestResult, BacktestUseCase, TradeGenerationError, TradeResultMethods,
    UnifiedBacktestResult,
};
pub use campaign_use_case::{CampaignError, CampaignResult, CampaignUseCase};
pub use run_contract::{RunInput, RunOutput, RunSummary, StrategyFamily};

// Execution framework
pub use execution::{
    ExecutableTrade, ExecutionConfig, ExecutionError, SimulationOutput, TradePricer,
};
pub use timing_strategy::TimingStrategy;
pub use trade_executor::TradeExecutor;
pub use trade_executor_factory::TradeExecutorFactory;
pub use trade_strategy::{
    CalendarSpreadStrategy, CalendarStraddleStrategy, IronButterflyStrategy, LongStraddleStrategy,
    PostEarningsStraddleStrategy, StrategyDispatch, TradeExecutionOutcome, TradeStrategy,
};

// Session-based execution
pub use session_executor::{BatchResult, SessionExecutor, SessionPnL, SessionResult};

// Pricers
pub use composite_pricer::{
    CalendarSpreadPricer, CalendarStraddleCompositePricer, CompositePricer, CompositePricing,
    IronButterflyCompositePricer,
};
pub use multi_leg_pricer::{
    ButterflyPricer, ButterflyPricing, CondorPricer, CondorPricing, IronCondorPricer,
    IronCondorPricing, StranglePricer, StranglePricing,
};
pub use spread_pricer::{LegPricing, PricingError, SpreadPricer, SpreadPricing};

// Utilities
pub use greeks_helpers::{
    average_iv, compute_calendar_straddle_net_greeks, compute_iron_butterfly_net_greeks,
    compute_iv_change, compute_spread_net_greeks, compute_straddle_greeks,
};
pub use hedging_analytics::{HedgingComparison, HedgingStats};
pub use hedging_simulator::{
    simulate_with_hedging, simulate_with_hedging_prepriced, EntryPricingContext, HasDelta,
    HasGamma, HasIV, HedgedSimulationOutput,
};
pub use iv_surface_builder::{build_iv_surface, build_iv_surface_minute_aligned};
pub use iv_validation::{
    validate_entry_iv, validate_iv_for_surface, IVValidationError, IVValidator,
};
pub use market_snapshot::PreparedData;
pub use trade_factory_impl::DefaultTradeFactory;

// Rules
pub use rules::RuleEvaluator;

// Re-export pricing model types for convenience
pub use cs_analytics::{InterpolationMode, PricingIVProvider, PricingModel};
