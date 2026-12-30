//! Flags shared by `backtest` and `matrix`

use super::{
    AttributionArgs, CalendarArbPolicyArg, DataSourceArg, DeepItmPolicyArg, EarningsSourceArg,
    FillPolicyArg, HedgingArgs, MetricsArgs, MissingQuotePolicyArg, PricingModelArg, RulesArgs,
    SelectionArgs, StrikeMatchModeArg, TimingArgs, VolModelArg,
};
use crate::cli_args::CliPricing;
use clap::Args;
use std::path::PathBuf;

// No doc comment here: clap would use it as the flattening command's description
#[derive(Debug, Clone, Args)]
pub struct CommonRunArgs {
    /// Configuration file(s) - can specify multiple, each merges on top of previous
    #[arg(long, short = 'c')]
    pub conf: Vec<PathBuf>,

    /// Market data source provider
    #[arg(long, value_enum, ignore_case = true, default_value_t)]
    pub data_source: DataSourceArg,

    /// IB data directory (when using --data-source ib)
    #[arg(long, env = "IB_DATA_DIR")]
    pub ib_data_dir: Option<PathBuf>,

    /// Earnings calendar data source (defaults to demo when --data-source demo,
    /// otherwise nasdaq)
    #[arg(long)]
    pub earnings_source: Option<EarningsSourceArg>,

    /// Earnings data directory (for earnings-rs adapter). Falls back to
    /// EARNINGS_DATA_DIR, except when demo mode uses its own earnings
    #[arg(long, conflicts_with = "earnings_file")]
    pub earnings_dir: Option<PathBuf>,

    /// Custom earnings: a .parquet or .json file, or a directory of
    /// earnings_{year}.parquet files - alternative to --earnings-dir
    #[arg(long, conflicts_with = "earnings_dir")]
    pub earnings_file: Option<PathBuf>,

    /// Start date (YYYY-MM-DD)
    #[arg(long)]
    pub start: String,

    /// End date (YYYY-MM-DD)
    #[arg(long)]
    pub end: String,

    /// Filter to specific symbols (comma-separated or repeated)
    #[arg(long, value_delimiter = ',', num_args = 1..)]
    pub symbols: Option<Vec<String>>,

    /// Pricing IV interpolation model
    #[arg(long)]
    pub pricing_model: Option<PricingModelArg>,

    /// How a leg takes its price from the chain (density parameters: `[pricing.fill]` in the config)
    #[arg(long)]
    pub fill_policy: Option<FillPolicyArg>,

    /// Opt-in policy when same-type surface interpolation fails (default: error)
    #[arg(long)]
    pub missing_quote_policy: Option<MissingQuotePolicyArg>,

    /// Opt-in policy for deep-ITM delta-1 contracts outside the core IV surface builder (default: off)
    #[arg(long)]
    pub deep_itm_policy: Option<DeepItmPolicyArg>,

    /// Policy for static calendar no-arbitrage violations on modeled calendars (default: allow)
    #[arg(long)]
    pub calendar_arb_policy: Option<CalendarArbPolicyArg>,

    /// Volatility interpolation mode for delta selection
    #[arg(long)]
    pub vol_model: Option<VolModelArg>,

    /// Strike matching mode for calendar legs
    #[arg(long)]
    pub strike_match_mode: Option<StrikeMatchModeArg>,

    /// Run the trades of a batch one after another instead of concurrently. Concurrent means
    /// the async tasks interleave while they wait on data, on one thread, not on several
    #[arg(long)]
    pub no_parallel: bool,

    #[command(flatten)]
    pub timing: TimingArgs,

    #[command(flatten)]
    pub selection: SelectionArgs,

    #[command(flatten)]
    pub hedging: HedgingArgs,

    #[command(flatten)]
    pub attribution: AttributionArgs,

    #[command(flatten)]
    pub rules: RulesArgs,

    #[command(flatten)]
    pub metrics: MetricsArgs,
}

impl CommonRunArgs {
    pub fn to_cli_pricing(&self) -> CliPricing {
        CliPricing {
            model: self.pricing_model.map(Into::into),
            vol_model: self.vol_model.map(Into::into),
            fill: self.fill_policy.map(Into::into),
            missing_quote_policy: self.missing_quote_policy.map(Into::into),
            deep_itm_policy: self.deep_itm_policy.map(Into::into),
            calendar_arb_policy: self.calendar_arb_policy.map(Into::into),
        }
    }
}
