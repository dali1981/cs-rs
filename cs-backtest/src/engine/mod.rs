//! Core backtest simulation engine and runner.

pub mod backtest_use_case;
pub mod batch;
mod enrichment;
pub mod matrix;
pub(crate) mod portfolio_execution;
pub mod runner;
pub mod trade_simulator;
pub mod trade_view;

pub use portfolio_execution::{
    PortfolioAllocationMode, PortfolioBacktestResult, PortfolioExecutionConfig,
    PortfolioStrategyStream,
};
