// cs-backtest: Backtest execution engine

pub mod artifacts;
pub mod config;
pub mod engine;
pub mod evaluation;
pub mod portfolio;
pub mod reporting;

// Preserve flat module paths for internal and external callers
pub use engine::{backtest_use_case, batch, matrix, runner, trade_simulator, trade_view};

// Config
pub use config::{
    compose_backtest_dependencies, compose_matrix_dependencies, BacktestConfig,
    BacktestDependencies, ConfigError, EntryChecks, MinEntryCost, SelectionType, SpreadType,
};

// Use cases
pub use backtest_use_case::{
    BacktestError, BacktestResult, BacktestUseCase, TradeGenerationError, TradeResultMethods,
};
pub use engine::{
    PortfolioAllocationMode, PortfolioBacktestResult, PortfolioExecutionConfig,
    PortfolioStrategyStream,
};
pub use matrix::MatrixBacktestResult;
pub use reporting::{BprMetricsSummary, MatrixSummary, VehicleMatrixSummary};
pub use trade_view::{LegExecutionView, TradeResultView};

// Execution framework
pub use batch::BatchRunner;
pub use cs_position::{
    simulate_with_hedging_prepriced, EntryPricingContext, ExecutableTrade, ExecutionConfig,
    ExecutionError, HasDelta, HasGamma, HasIV, HedgedSimulationOutput, HedgingComparison,
    HedgingStats, SimulationOutput,
};
pub use runner::TradeExecutionOutcome;
pub use trade_simulator::{PrepareError, TradeSimulator};
