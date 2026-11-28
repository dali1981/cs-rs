//! Domain configuration types.

mod data_source;
mod earnings_source;
mod filter_criteria;

pub use data_source::DataSourceConfig;
pub use earnings_source::{EarningsProvider, EarningsSourceConfig};
pub use filter_criteria::FilterCriteria;
