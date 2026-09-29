//! CLI wrapper for ReturnBasis with ValueEnum support

use clap::ValueEnum;
use cs_domain::ReturnBasis;

/// Denominator of the capital-weighted return metrics
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ReturnBasisArg {
    /// Premium paid or received
    Premium,
    /// Margin / buying power required
    #[value(alias = "capital_required")]
    CapitalRequired,
    /// Maximum loss (defined-risk structures)
    #[value(alias = "max_loss")]
    MaxLoss,
    /// Peak buying power reduction over the trade
    #[value(alias = "bpr_peak")]
    BprPeak,
    /// Average buying power reduction over the trade
    #[value(alias = "bpr_avg")]
    BprAvg,
}

impl From<ReturnBasisArg> for ReturnBasis {
    fn from(arg: ReturnBasisArg) -> Self {
        match arg {
            ReturnBasisArg::Premium => ReturnBasis::Premium,
            ReturnBasisArg::CapitalRequired => ReturnBasis::CapitalRequired,
            ReturnBasisArg::MaxLoss => ReturnBasis::MaxLoss,
            ReturnBasisArg::BprPeak => ReturnBasis::BprPeak,
            ReturnBasisArg::BprAvg => ReturnBasis::BprAvg,
        }
    }
}
