//! Shared composition root for `cs-cli` and `cs-python` (ADR-0001, ADR-0013).
//!
//! This crate is the sole workspace member that depends on the per-vendor
//! adapter crates (`cs-data-finq`, `cs-data-ib`, `cs-data-earnings`) and
//! owns `DataSourceConfig`, `EarningsProvider`, and `EarningsSourceConfig`.

pub mod artifacts;
pub mod data_source;
pub mod earnings_source;
pub mod repository_factory;
pub mod run;
pub mod run_contract;
pub mod use_case_factory;

pub use data_source::{default_data_dir_path, demo_fixtures_dir, DataSourceConfig};
pub use earnings_source::{default_earnings_dir_path, EarningsProvider, EarningsSourceConfig};
pub use repository_factory::RepositoryFactory;
pub use run::{
    resolve_matrix_signal, run_backtest, run_matrix, run_portfolio_backtest, run_pricing_study,
    DEFAULT_MATRIX_MIN_EXIT_DTE,
};
pub use run_contract::RecordedRunConfig;
pub use use_case_factory::UseCaseFactory;
