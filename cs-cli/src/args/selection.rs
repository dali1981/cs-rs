//! Strike selection and filtering arguments

use super::market_cap::parse_market_cap;
use super::IvRatioBasisArg;
use crate::cli_args::CliSelection;
use clap::Args;

/// Strike selection and filtering arguments
#[derive(Debug, Clone, Args)]
pub struct SelectionArgs {
    /// Minimum short DTE
    #[arg(long)]
    pub min_short_dte: Option<i32>,

    /// Maximum short DTE
    #[arg(long)]
    pub max_short_dte: Option<i32>,

    /// Minimum long DTE
    #[arg(long)]
    pub min_long_dte: Option<i32>,

    /// Maximum long DTE
    #[arg(long)]
    pub max_long_dte: Option<i32>,

    /// Minimum calendar days of remaining maturity required at exit (0 = expiry >= exit_date)
    #[arg(long)]
    pub min_exit_dte: Option<i64>,

    /// Target delta
    #[arg(long)]
    pub target_delta: Option<f64>,

    /// Minimum IV ratio, short-dated IV / long-dated IV; see --min-iv-ratio-basis
    #[arg(long)]
    pub min_iv_ratio: Option<f64>,

    /// What --min-iv-ratio compares [default: atm-7-30]
    #[arg(long)]
    pub min_iv_ratio_basis: Option<IvRatioBasisArg>,

    /// Minimum market cap in dollars: a number, or one with a K, M, B or T
    /// suffix (10K, 4.6M, 2B)
    #[arg(long, value_name = "DOLLARS", value_parser = parse_market_cap)]
    pub min_market_cap: Option<u64>,

    /// Minimum daily option notional
    #[arg(long)]
    pub min_notional: Option<f64>,

    /// Oldest option bar used as a current price, in minutes from the bar's
    /// close to the entry or exit time [default: 15]
    #[arg(long, value_name = "MINUTES", value_parser = clap::value_parser!(u32).range(1..))]
    pub max_option_bar_age: Option<u32>,
}

impl SelectionArgs {
    /// The `[selection]` keys. The other fields here are top-level or `[strategy]`
    /// keys, which the config builder places itself.
    pub fn to_cli_selection(&self) -> CliSelection {
        CliSelection {
            min_short_dte: self.min_short_dte,
            max_short_dte: self.max_short_dte,
            min_long_dte: self.min_long_dte,
            max_long_dte: self.max_long_dte,
            min_exit_dte: self.min_exit_dte,
            min_iv_ratio: self.min_iv_ratio,
            min_iv_ratio_basis: self.min_iv_ratio_basis.map(Into::into),
        }
    }
}
