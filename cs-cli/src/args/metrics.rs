//! Metrics-related CLI arguments

use super::ReturnBasisArg;
use clap::Args;

/// Metrics configuration overrides
#[derive(Debug, Clone, Args, Default)]
pub struct MetricsArgs {
    /// Return denominator
    #[arg(long)]
    pub return_basis: Option<ReturnBasisArg>,
}
