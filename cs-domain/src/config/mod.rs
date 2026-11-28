//! Domain configuration types
//!
//! This module contains configuration types for trading strategies,
//! filters, and position specifications.

mod data_source;
mod earnings_source;
mod filter_criteria;
mod position_spec;

pub use data_source::DataSourceConfig;
pub use earnings_source::{EarningsProvider, EarningsSourceConfig};
pub use filter_criteria::FilterCriteria;
pub use position_spec::{PositionSpec, PositionStructure, StrikeSelection};
