//! Traits for generic trade execution

use super::types::ExecutionError;
use super::types::{ExecutionConfig, SimulationOutput};
use cs_domain::{ApplyCosts, EarningsEvent, TradeResult, TradeType};

/// Generic execution interface for trade types
///
/// This trait ties together trade → pricing → result with validation.
pub trait ExecutableTrade: Sized + Send + Sync {
    /// Pricing output from the pricer
    type Pricing: Clone;

    /// Final execution result type
    /// ApplyCosts is needed for post-processing cost application
    type Result: TradeResult + ApplyCosts;

    /// Get symbol (for data fetching); `None` when a composite trade has no legs.
    fn symbol(&self) -> Option<&str>;

    /// Get the trade type (for cost calculations)
    fn trade_type() -> TradeType;

    /// Instance-level trade type (overridden by structure-agnostic trades such as `StructuredTrade`).
    fn instance_trade_type(&self) -> TradeType {
        Self::trade_type()
    }

    /// Validate entry pricing against config
    ///
    /// Returns Ok(()) if valid, Err with reason if invalid.
    /// Called after entry pricing, before exit pricing.
    fn validate_entry(
        pricing: &Self::Pricing,
        config: &ExecutionConfig,
    ) -> Result<(), ExecutionError>;

    /// Construct success result from entry/exit pricing
    ///
    /// Called when both entry and exit pricing succeed.
    /// The `output` contains simulation data (spots, times), while `event` provides
    /// the business context (earnings date/time) - keeping them separate.
    ///
    /// `event` is optional to support non-earnings scenarios like rolling trades.
    ///
    /// NOTE: Results contain GROSS P&L. Trading costs are applied separately via
    /// the `ApplyCosts` trait at the executor level (post-processing pattern).
    fn to_result(
        &self,
        entry_pricing: Self::Pricing,
        exit_pricing: Self::Pricing,
        output: &SimulationOutput,
        event: Option<&EarningsEvent>,
    ) -> Self::Result;
}
