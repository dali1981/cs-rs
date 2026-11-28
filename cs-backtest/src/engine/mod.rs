//! Core backtest simulation engine, strategy dispatch, timing, and run contracts.

pub mod backtest_use_case;
pub(crate) mod backtest_use_case_helpers;
pub mod commands;
pub mod execution;
pub mod run_contract;
pub mod timing_strategy;
pub mod trade_strategy;
