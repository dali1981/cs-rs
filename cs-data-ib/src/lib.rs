//! Interactive Brokers market data repository adapters (ADR-0001, ADR-0013).
//!
//! Isolates `ib-data-collector` behind `cs-domain` repository traits.

pub mod ib_equity_repo;
mod ib_error;
pub mod ib_options_repo;

pub use ib_equity_repo::IbEquityRepository;
pub use ib_options_repo::IbOptionsRepository;
