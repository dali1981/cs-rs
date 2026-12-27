//! Shared composition root for `cs-cli` and `cs-python` (ADR-0001, ADR-0013).
//!
//! This crate is the sole workspace member that depends on the per-vendor
//! adapter crates (`cs-data-finq`, `cs-data-ib`, `cs-data-earnings`) and
//! owns `DataSourceConfig`, `EarningsProvider`, and `EarningsSourceConfig`.

pub mod data_source;
pub mod earnings_source;
pub mod repository_factory;
pub mod run_contract;
pub mod use_case_factory;

pub use cs_data::demo_fixtures_dir;
pub use data_source::DataSourceConfig;
pub use earnings_source::{EarningsProvider, EarningsSourceConfig};
pub use repository_factory::RepositoryFactory;
pub use run_contract::{RecordedRunConfig, RunInput, RunOutput};
pub use use_case_factory::UseCaseFactory;
