// cs-backtest: Backtest execution engine
//
// Organized into 4 internal layers:
// - engine: canonical BacktestUseCase, execution framework, trade_simulator, trade_strategy, timing, run_contract
// - hedging: hedging_simulator, delta_providers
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
pub use engine::{
    backtest_use_case, batch, commands, execution, run_contract, timing_strategy, trade_simulator,
    trade_strategy,
};
pub use hedging::{delta_providers, hedging_simulator};
pub use post_trade::{attribution, bpr, hedging_analytics};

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
pub use batch::BatchRunner;
pub use execution::{ExecutableTrade, ExecutionConfig, ExecutionError, SimulationOutput};
pub use timing_strategy::TimingStrategy;
pub use trade_executor::TradeExecutor;
pub use trade_executor_factory::TradeExecutorFactory;
pub use trade_simulator::{PrepareError, RawSimulationOutput, TradeSimulator};
pub use trade_strategy::{
    CalendarSpreadStrategy, CalendarStraddleStrategy, IronButterflyStrategy, LongStraddleStrategy,
    PostEarningsStraddleStrategy, StrategyDispatch, TradeExecutionOutcome, TradeStrategy,
};

// Session-based execution
pub use session_executor::{BatchResult, SessionExecutor, SessionPnL, SessionResult};

// Hedging & post-trade analytics
pub use hedging_analytics::{HedgingComparison, HedgingStats};
pub use hedging_simulator::{
    simulate_with_hedging, simulate_with_hedging_prepriced, EntryPricingContext, HasDelta,
    HasGamma, HasIV, HedgedSimulationOutput,
};
