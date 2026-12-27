//! Traits for generic trade execution

use super::types::ExecutionError;
use super::types::{ExecutionConfig, SimulationOutput};
use cs_domain::{ApplyCosts, EarningsEvent, TradeResult, TradeType};
use cs_pricing::{ToTradingContext, TradePricer};

/// Generic execution interface for trade types
///
/// Trades that implement this trait can be executed using the generic execute_trade() function.
/// This trait ties together trade → pricer → pricing → result with validation.
pub trait ExecutableTrade: Sized + Send + Sync {
    /// The pricer type for this trade
    type Pricer: TradePricer<Trade = Self, Pricing = Self::Pricing>;

    /// Pricing output from the pricer (must match Pricer::Pricing)
    /// Clone is needed for cost calculation (we clone pricing to keep original for costs)
    type Pricing: Clone + ToTradingContext;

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

    /// Construct failure result
    ///
    /// Called when execution fails at any point.
    ///
    /// `event` is optional to support non-earnings scenarios like rolling trades.
    fn to_failed_result(
        &self,
        output: &SimulationOutput,
        event: Option<&EarningsEvent>,
        error: ExecutionError,
    ) -> Self::Result;
}
