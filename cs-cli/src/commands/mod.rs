//! Command handler implementations
//!
//! Individual command handlers for the CLI using async trait pattern.
//! Each command has a dedicated handler module:
//! - backtest: Run backtest simulations
//! - [experimental] atm_iv: Generate IV time series
//! - [experimental] pricing_study: Test pricing models against the next print
//!
//! Non-canonical command handlers are gated behind `experimental-cli`.

#[cfg(feature = "experimental-cli")]
pub mod atm_iv;
pub mod backtest;
pub mod handler;
pub mod investment;
pub mod matrix;
#[cfg(feature = "experimental-cli")]
pub mod pricing_study;

pub use handler::CommandHandler;
