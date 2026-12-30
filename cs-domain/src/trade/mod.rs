//! Trade types for composite option positions and results

pub mod composite;
pub mod result;

pub use composite::{CompositeIV, CompositeIVChange, CompositeTrade, LegPosition};
pub use result::TradeResult;
