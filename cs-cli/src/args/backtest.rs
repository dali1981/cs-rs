//! Backtest command arguments

use super::{
    AttributionArgs, CalendarArbPolicyArg, DeepItmPolicyArg, EarningsSourceArg, FillPolicyArg,
    HedgingArgs, MetricsArgs, MissingQuotePolicyArg, PricingModelArg, RulesArgs, SelectionArgs,
    StrategyArgs, StrikeMatchModeArg, TimingArgs, VolModelArg,
};
use clap::Args;
use std::path::PathBuf;

/// Arguments for the backtest command
#[derive(Debug, Clone, Args)]
pub struct BacktestArgs {
    /// Configuration file(s) - can specify multiple, each merges on top of previous
    #[arg(long, short = 'c')]
    pub conf: Vec<PathBuf>,

    /// Market data source provider (finq or ib)
    #[arg(long, default_value = "finq")]
    pub data_source: String,

    /// IB data directory (when using --data-source ib)
    #[arg(long, env = "IB_DATA_DIR")]
    pub ib_data_dir: Option<PathBuf>,

    /// Earnings calendar data source. The TradingView snapshot on disk is
    /// thin (295 of Nasdaq's 1,702 July 2025 events), so nasdaq is the
    /// default (RS-6.4)
    #[arg(long, default_value_t = EarningsSourceArg::Nasdaq)]
    pub earnings_source: EarningsSourceArg,

    /// Earnings data directory (for earnings-rs adapter)
    #[arg(long, env = "EARNINGS_DATA_DIR", conflicts_with = "earnings_file")]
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

    /// Output file path
    #[arg(long)]
    pub output: Option<PathBuf>,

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

    /// Flattened argument groups
    #[command(flatten)]
    pub timing: TimingArgs,

    #[command(flatten)]
    pub selection: SelectionArgs,

    #[command(flatten)]
    pub strategy: StrategyArgs,

    #[command(flatten)]
    pub hedging: HedgingArgs,

    #[command(flatten)]
    pub attribution: AttributionArgs,

    #[command(flatten)]
    pub rules: RulesArgs,

    #[command(flatten)]
    pub metrics: MetricsArgs,
}
