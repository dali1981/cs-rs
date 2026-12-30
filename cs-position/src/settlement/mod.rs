//! Trade settlement, entry validation, and cost application.

pub mod entry_checks;
mod traits;
mod types;

// Trade implementations (ExecutableTrade impls)
pub(crate) mod structured_trade_impl;

pub use entry_checks::{EntryChecks, MinEntryCost};
pub use structured_trade_impl::validate_structured_entry;
pub use traits::ExecutableTrade;
pub use types::{ExecutionConfig, ExecutionError, SimulationOutput};
