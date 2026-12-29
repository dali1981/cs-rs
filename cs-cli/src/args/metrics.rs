//! Metrics-related CLI arguments

use super::ReturnBasisArg;
use crate::cli_args::CliMetrics;
use clap::Args;

/// Metrics configuration overrides
#[derive(Debug, Clone, Args, Default)]
pub struct MetricsArgs {
    /// Return denominator
    #[arg(long)]
    pub return_basis: Option<ReturnBasisArg>,
}

impl MetricsArgs {
    pub fn to_cli_metrics(&self) -> CliMetrics {
        CliMetrics {
            return_basis: self.return_basis.map(Into::into),
        }
    }
}
