//! Earnings-rs adapter implementing `cs-domain::EarningsRepository` (ADR-0001, ADR-0013).
//!
//! Isolates `earnings-rs` behind `cs-domain` repository traits.

pub mod earnings_reader_adapter;
pub mod mapper;

pub use earnings_reader_adapter::{
    provider_to_earnings_rs, EarningsReaderAdapter, EarningsRsProvider,
};
pub use mapper::{normalize_earnings_event, report_time_to_earnings_time};
