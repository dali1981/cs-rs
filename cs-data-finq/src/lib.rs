//! Finq market data repository adapters (ADR-0001, ADR-0013).
//!
//! Isolates `finq-sdk` behind `cs-domain` repository traits.

pub mod finq_equity_repo;
mod finq_error;
pub mod finq_options_repo;

pub use finq_equity_repo::FinqEquityRepository;
pub use finq_options_repo::FinqOptionsRepository;
