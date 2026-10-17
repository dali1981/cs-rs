//! Campaign-based backtest command arguments

use chrono::Weekday;
use clap::{Args, ValueEnum};
use std::fmt;
use std::path::PathBuf;

/// Arguments for the campaign command
///
/// Every flag here reaches the session schedule or stops the build with an
/// error. The hedging group, --attribution, --vol-strategy and --wing-mode
/// were accepted and never read, so they are gone and clap rejects them
/// (RS-3.5).
#[derive(Debug, Clone, Args)]
pub struct CampaignArgs {
    /// Symbols to trade
    #[arg(long, num_args = 1.., required = true)]
    pub symbols: Vec<String>,

    /// Strategy (calendar-spread, straddle, iron-butterfly)
    #[arg(long)]
    pub strategy: String,

    /// When to trade [default: pre-earnings]
    #[arg(long)]
    pub period_policy: Option<PeriodPolicyArg>,

    /// How inter-earnings and continuous sessions roll [default: weekly]
    #[arg(long)]
    pub roll_policy: Option<RollPolicyArg>,

    /// Start date (YYYY-MM-DD)
    #[arg(long)]
    pub start: String,

    /// End date (YYYY-MM-DD)
    #[arg(long)]
    pub end: String,

    /// Custom earnings file (parquet or JSON)
    #[arg(long)]
    pub earnings_file: Option<PathBuf>,

    /// Entry time in HH:MM format, Eastern [default: 10:00]
    #[arg(long)]
    pub entry_time: Option<String>,

    /// Exit time in HH:MM format, Eastern [default: 15:45]
    #[arg(long)]
    pub exit_time: Option<String>,

    /// Trading days before earnings to enter (pre- and cross-earnings)
    /// [default: 14 pre-earnings, 1 cross-earnings]
    #[arg(long)]
    pub entry_days_before: Option<u16>,

    /// Trading days after earnings to exit (cross-earnings) [default: 1]
    #[arg(long)]
    pub exit_days_after: Option<u16>,

    /// Days after earnings to start inter-period trading [default: 2]
    #[arg(long)]
    pub inter_entry_days_after: Option<u16>,

    /// Days before next earnings to stop inter-period trading [default: 3]
    #[arg(long)]
    pub inter_exit_days_before: Option<u16>,

    /// Roll day for the weekly roll policy [default: fri]
    #[arg(long)]
    pub roll_day: Option<RollDayArg>,

    /// Trade direction (short or long) - applies to all strategies
    #[arg(long)]
    pub direction: Option<String>,

    /// Output file path (JSON summary)
    #[arg(long)]
    pub output: Option<PathBuf>,

    /// Output directory for detailed JSON files (one per symbol)
    #[arg(long)]
    pub output_dir: Option<PathBuf>,
}

/// When a campaign trades
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PeriodPolicyArg {
    /// Enter N trading days before earnings, exit the day before
    PreEarnings,
    /// Enter before earnings, exit after them
    #[value(alias = "earnings-only")]
    CrossEarnings,
    /// Roll between earnings, none held through them
    InterEarnings,
    /// Cross-earnings sessions, and rolling ones between them
    Continuous,
}

impl fmt::Display for PeriodPolicyArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PreEarnings => write!(f, "pre-earnings"),
            Self::CrossEarnings => write!(f, "cross-earnings"),
            Self::InterEarnings => write!(f, "inter-earnings"),
            Self::Continuous => write!(f, "continuous"),
        }
    }
}

/// How rolling sessions roll
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RollPolicyArg {
    /// One session from entry to exit
    None,
    /// Every week, on --roll-day
    Weekly,
    /// On the monthly expiration (third Friday)
    Monthly,
}

impl fmt::Display for RollPolicyArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => write!(f, "none"),
            Self::Weekly => write!(f, "weekly"),
            Self::Monthly => write!(f, "monthly"),
        }
    }
}

/// Weekday of a weekly roll
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RollDayArg {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
}

impl From<RollDayArg> for Weekday {
    fn from(arg: RollDayArg) -> Self {
        match arg {
            RollDayArg::Mon => Weekday::Mon,
            RollDayArg::Tue => Weekday::Tue,
            RollDayArg::Wed => Weekday::Wed,
            RollDayArg::Thu => Weekday::Thu,
            RollDayArg::Fri => Weekday::Fri,
        }
    }
}

impl fmt::Display for RollDayArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mon => write!(f, "mon"),
            Self::Tue => write!(f, "tue"),
            Self::Wed => write!(f, "wed"),
            Self::Thu => write!(f, "thu"),
            Self::Fri => write!(f, "fri"),
        }
    }
}
