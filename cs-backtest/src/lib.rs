// cs-backtest: Backtest execution engine

pub mod campaign;
pub mod config;
pub mod engine;
pub mod investment;

// Preserve flat module paths for internal and external callers
pub use campaign::{
    campaign_config, campaign_use_case, session_executor, trade_executor, trade_executor_factory,
};
pub use engine::{
    backtest_use_case, batch, commands, matrix, run_contract, runner, trade_simulator,
};

// Application commands (clean boundary between CLI/config and use cases)
pub use commands::{
    BacktestPeriod, ExecutionSpec, FilterSet, RiskConfig, RunBacktestCommand, StrategySpec,
};

// Config
pub use campaign_config::CampaignConfig;
pub use config::{
    compose_backtest_dependencies, compose_matrix_dependencies, BacktestConfig,
    BacktestDependencies, ConfigError, DataSourceConfig, EarningsProvider, EarningsSourceConfig,
    EntryChecks, MinEntryCost, SelectionType, SpreadType,
};

// Use cases
pub use backtest_use_case::{
    BacktestError, BacktestResult, BacktestUseCase, TradeGenerationError, TradeResultMethods,
    UnifiedBacktestResult,
};
pub use campaign_use_case::{CampaignError, CampaignResult, CampaignUseCase};
pub use matrix::MatrixBacktestResult;
pub use run_contract::{RunInput, RunOutput, RunSummary, StrategyFamily};

// Execution framework
pub use batch::BatchRunner;
pub use cs_position::{
    simulate_with_hedging, simulate_with_hedging_prepriced, EntryPricingContext, ExecutableTrade,
    ExecutionConfig, ExecutionError, HasDelta, HasGamma, HasIV, HedgedSimulationOutput,
    HedgingComparison, HedgingStats, SimulationOutput,
};
pub use runner::{execute_priced_trade, execute_trade_lifecycle, TradeExecutionOutcome};
pub use trade_executor::TradeExecutor;
pub use trade_executor_factory::TradeExecutorFactory;
pub use trade_simulator::{PrepareError, RawSimulationOutput, TradeSimulator};

// Session-based execution
pub use session_executor::{BatchResult, SessionExecutor, SessionPnL, SessionResult};
