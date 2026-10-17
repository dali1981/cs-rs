//! Pricing study command arguments

use clap::Args;
use std::path::PathBuf;

use super::PricingModelArg;

/// Arguments for the pricing-study command
#[derive(Debug, Clone, Args)]
pub struct PricingStudyArgs {
    /// Symbols to sample (comma-separated)
    #[arg(long, value_delimiter = ',', required = true)]
    pub symbols: Vec<String>,

    /// First day (YYYY-MM-DD)
    #[arg(long)]
    pub start: String,

    /// Last day (YYYY-MM-DD)
    #[arg(long)]
    pub end: String,

    /// Sample every n-th trading day
    #[arg(long, default_value_t = 5)]
    pub every_n_days: usize,

    /// Decision times, Eastern (HH:MM, comma-separated)
    #[arg(long, value_delimiter = ',', default_value = "10:00,12:00,15:45")]
    pub times: Vec<String>,

    /// Contracts drawn per symbol, day and time
    #[arg(long, default_value_t = 60)]
    pub contracts: usize,

    /// A print counts toward the surface and parity price if it closed within this many minutes
    #[arg(long, default_value_t = 15)]
    pub window_minutes: i64,

    /// How far ahead the next print is looked for, in minutes
    #[arg(long, default_value_t = 30)]
    pub horizon_minutes: i64,

    /// How a contract without a print is read off the surface
    #[arg(long, value_enum, default_value = "sticky-moneyness")]
    pub pricing_model: PricingModelArg,

    /// Let put and call prints inform one surface (each point entered as both types)
    #[arg(long)]
    pub merge_types: bool,

    /// Output CSV, one row per contract and decision time
    #[arg(long)]
    pub output: PathBuf,
}
