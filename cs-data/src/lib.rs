//! Market data and earnings repository adapters and external-to-domain translation layer (ADR-0001).
//!
//! Isolates Polars, `finq-sdk`, `ib-data-collector`, and `earnings-rs` away from `cs-domain`
//! and `cs-backtest`.

// Translation layer — all external → domain mappings live here (ADR-0001)
pub mod mappers;
// Private DataFrame → domain type converters (not part of public API)
mod option_bar_conversions;
pub use mappers::IntoNormalized;

// Re-export data/earnings source config types
pub mod config {
    pub use cs_domain::config::{DataSourceConfig, EarningsProvider, EarningsSourceConfig};
}
pub use config::{DataSourceConfig, EarningsProvider, EarningsSourceConfig};

// Finq-based repositories (requires finq-sdk)
#[cfg(feature = "full")]
pub mod finq_equity_repo;
#[cfg(feature = "full")]
mod finq_error;
#[cfg(feature = "full")]
pub mod finq_options_repo;
pub mod ib_equity_repo;
pub mod ib_options_repo;

// Earnings repositories
pub mod custom_file_earnings;
#[cfg(feature = "full")]
pub mod earnings_reader_adapter;
pub mod earnings_repo;

// Demo repositories (always available, used when demo feature is on)
pub mod demo_repos;

// Re-exports
pub use custom_file_earnings::CustomFileEarningsReader;
#[cfg(feature = "full")]
pub use earnings_reader_adapter::{provider_to_earnings_rs, EarningsReaderAdapter};
pub use earnings_repo::ParquetEarningsRepository;
#[cfg(feature = "full")]
pub use finq_equity_repo::FinqEquityRepository;
#[cfg(feature = "full")]
pub use finq_options_repo::FinqOptionsRepository;
pub use ib_equity_repo::IbEquityRepository;
pub use ib_options_repo::IbOptionsRepository;

// Demo re-exports
pub use demo_repos::{DemoEarningsRepository, DemoEquityRepository, DemoOptionsRepository};
