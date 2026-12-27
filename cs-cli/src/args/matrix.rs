//! Decoupled signal × payoff-vehicle matrix command arguments.

use std::collections::HashSet;
use std::path::PathBuf;

use anyhow::{bail, ensure, Result};
use clap::Args;
use cs_domain::WingWidthSpec;
use cs_strategy::VehicleSpec;
use rust_decimal::Decimal;

use super::{
    AttributionArgs, BacktestArgs, CalendarArbPolicyArg, DeepItmPolicyArg, EarningsSourceArg,
    FillPolicyArg, HedgingArgs, MetricsArgs, MissingQuotePolicyArg, PricingModelArg, RulesArgs,
    SelectionArgs, StrategyArgs, StrikeMatchModeArg, TimingArgs, VolModelArg,
};

/// Default organic payoff vehicle set covering volatility, smile curvature,
/// directional/skew, and term-structure hypotheses (11 standalone structures).
pub const DEFAULT_MATRIX_VEHICLES: &str = "straddle-long,straddle-short,strangle-long,strangle-short,butterfly-call-long,iron-butterfly-short,vertical-call-long,vertical-put-long,calendar-call,calendar-put,calendar-straddle";

/// Arguments for the `cs matrix` subcommand (shared-snapshot multi-vehicle runner).
///
/// Reuses [`SelectionArgs`] (including `--min-exit-dte`, defaulting to `1` in matrix mode)
/// without imposing any `min_iv_ratio` or `iv_slope` filter by default.
#[derive(Debug, Clone, Args)]
pub struct MatrixArgs {
    /// Configuration file(s) - can specify multiple, each merges on top of previous
    #[arg(long, short = 'c')]
    pub conf: Vec<PathBuf>,

    /// Market data source provider (finq or ib)
    #[arg(long, default_value = "finq")]
    pub data_source: String,

    /// IB data directory (when using --data-source ib)
    #[arg(long, env = "IB_DATA_DIR")]
    pub ib_data_dir: Option<PathBuf>,

    /// Earnings calendar data source (default: nasdaq)
    #[arg(long, default_value_t = EarningsSourceArg::Nasdaq)]
    pub earnings_source: EarningsSourceArg,

    /// Earnings data directory (for earnings-rs adapter)
    #[arg(long, env = "EARNINGS_DATA_DIR", conflicts_with = "earnings_file")]
    pub earnings_dir: Option<PathBuf>,

    /// Custom earnings file or directory of earnings_{year}.parquet files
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

    /// Tidy matrix results output path (.parquet or .json)
    #[arg(long)]
    pub output: Option<PathBuf>,

    /// Optional dropped-events output path (.json or .parquet)
    #[arg(long)]
    pub drops_output: Option<PathBuf>,

    /// Optional tidy daily MTM sidecar output path (.parquet or .json); enables daily mark capture
    #[arg(long)]
    pub daily_marks_output: Option<PathBuf>,

    /// Pricing IV interpolation model
    #[arg(long)]
    pub pricing_model: Option<PricingModelArg>,

    /// How a leg takes its price from the chain
    #[arg(long)]
    pub fill_policy: Option<FillPolicyArg>,

    /// Opt-in policy when same-type surface interpolation fails (default: error)
    #[arg(long)]
    pub missing_quote_policy: Option<MissingQuotePolicyArg>,

    /// Opt-in policy for deep-ITM delta-1 contracts outside the core IV surface builder
    #[arg(long)]
    pub deep_itm_policy: Option<DeepItmPolicyArg>,

    /// Policy for static calendar no-arbitrage violations on modeled calendars
    #[arg(long)]
    pub calendar_arb_policy: Option<CalendarArbPolicyArg>,

    /// Volatility interpolation mode for delta selection
    #[arg(long)]
    pub vol_model: Option<VolModelArg>,

    /// Strike matching mode for calendar legs
    #[arg(long)]
    pub strike_match_mode: Option<StrikeMatchModeArg>,

    /// Run events sequentially instead of concurrently
    #[arg(long)]
    pub no_parallel: bool,

    /// Comma-separated canonical payoff vehicle IDs
    #[arg(long, default_value = DEFAULT_MATRIX_VEHICLES)]
    pub vehicles: String,

    /// Relative OTM wing/spread width as a fraction of spot (default: 0.05 = 5%)
    #[arg(long, conflicts_with_all = ["wing_delta", "wing_width"])]
    pub wing_pct: Option<f64>,

    /// Target absolute OTM option delta for wings/verticals, in (0, 0.5)
    #[arg(long, conflicts_with_all = ["wing_pct", "wing_width"])]
    pub wing_delta: Option<f64>,

    /// Explicit absolute dollar wing/spread width (conflicts with --wing-pct / --wing-delta)
    #[arg(long, conflicts_with_all = ["wing_pct", "wing_delta"])]
    pub wing_width: Option<f64>,

    /// Minimum entry-to-expiry DTE for single-expiry straddle/strangle vehicles
    #[arg(long, default_value_t = 7)]
    pub min_straddle_dte: i32,

    /// Optional signal label recorded on every row (inferred from timing if omitted)
    #[arg(long)]
    pub signal_name: Option<String>,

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

impl MatrixArgs {
    /// Resolve wing/spread sizing into a validated [`WingWidthSpec`].
    pub fn parse_wing_width(&self) -> Result<WingWidthSpec> {
        if let Some(delta) = self.wing_delta {
            WingWidthSpec::target_delta(delta).map_err(anyhow::Error::msg)
        } else if let Some(width) = self.wing_width {
            ensure!(
                width.is_finite() && width > 0.0,
                "--wing-width must be finite and > 0, got {width}"
            );
            let decimal = Decimal::from_f64_retain(width).ok_or_else(|| {
                anyhow::anyhow!("cannot represent --wing-width {width} as Decimal")
            })?;
            WingWidthSpec::absolute(decimal).map_err(anyhow::Error::msg)
        } else {
            let pct = self.wing_pct.unwrap_or(0.05);
            WingWidthSpec::pct_of_spot(pct).map_err(anyhow::Error::msg)
        }
    }

    /// Parse comma-separated canonical vehicle IDs into unique [`VehicleSpec`] entries.
    pub fn parse_vehicles(&self) -> Result<Vec<VehicleSpec>> {
        ensure!(
            self.min_straddle_dte >= 0,
            "--min-straddle-dte must be >= 0, got {}",
            self.min_straddle_dte
        );
        let wing_width = self.parse_wing_width()?;
        let mut seen = HashSet::new();
        let mut vehicles = Vec::new();
        for raw in self.vehicles.split(',') {
            let token = raw.trim();
            if token.is_empty() {
                continue;
            }
            let spec = VehicleSpec::parse(token, wing_width, self.min_straddle_dte)
                .map_err(anyhow::Error::msg)?;
            if !seen.insert(spec.id.clone()) {
                bail!("duplicate vehicle ID '{}' in --vehicles", spec.id);
            }
            vehicles.push(spec);
        }
        ensure!(
            !vehicles.is_empty(),
            "--vehicles must contain at least one canonical vehicle ID"
        );
        Ok(vehicles)
    }

    /// Map shared configuration flags into [`BacktestArgs`] for `BacktestConfigBuilder`.
    ///
    /// Passes `self.selection.min_exit_dte` verbatim so TOML config values are never
    /// overwritten; `MatrixCommand::execute` applies the base default `1` below TOML/CLI layers.
    /// Leaves `StrategyArgs` unset so matrix runs never inherit single-structure legacy overrides.
    pub fn to_backtest_args(&self) -> BacktestArgs {
        BacktestArgs {
            conf: self.conf.clone(),
            data_source: self.data_source.clone(),
            ib_data_dir: self.ib_data_dir.clone(),
            earnings_source: self.earnings_source,
            earnings_dir: self.earnings_dir.clone(),
            earnings_file: self.earnings_file.clone(),
            start: self.start.clone(),
            end: self.end.clone(),
            symbols: self.symbols.clone(),
            output: self.output.clone(),
            pricing_model: self.pricing_model,
            fill_policy: self.fill_policy,
            missing_quote_policy: self.missing_quote_policy,
            deep_itm_policy: self.deep_itm_policy,
            calendar_arb_policy: self.calendar_arb_policy,
            vol_model: self.vol_model,
            strike_match_mode: self.strike_match_mode,
            no_parallel: self.no_parallel,
            timing: self.timing.clone(),
            selection: self.selection.clone(),
            strategy: StrategyArgs {
                spread: None,
                selection: None,
                option_type: None,
                delta_range: None,
                delta_scan_steps: None,
                wing_width: None,
                straddle_entry_days: None,
                straddle_exit_days: None,
                min_straddle_dte: None,
                min_entry_price: None,
                max_entry_price: None,
                post_earnings_holding_days: None,
            },
            hedging: self.hedging.clone(),
            attribution: self.attribution.clone(),
            rules: self.rules.clone(),
            metrics: self.metrics.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Cli, Commands};
    use clap::Parser;

    #[test]
    fn matrix_args_defaults_parse_eleven_organic_vehicles_and_leave_min_exit_dte_unset_for_toml() {
        let cli = Cli::try_parse_from([
            "cs",
            "matrix",
            "--start",
            "2025-07-01",
            "--end",
            "2025-09-30",
        ])
        .expect("parse matrix defaults");
        let Commands::Matrix(args) = cli.command else {
            panic!("expected Matrix command");
        };
        let vehicles = args.parse_vehicles().expect("default vehicles valid");
        assert_eq!(vehicles.len(), 11);
        assert_eq!(vehicles[0].id, "straddle-long");
        assert_eq!(vehicles[2].id, "strangle-long");
        assert_eq!(vehicles[3].id, "strangle-short");
        assert_eq!(vehicles[10].id, "calendar-straddle");
        assert_eq!(vehicles[0].wing_width, WingWidthSpec::PctOfSpot(0.05));
        assert!(args.selection.min_iv_ratio.is_none());
        assert!(!args.rules.has_rules());
        assert_eq!(args.to_backtest_args().selection.min_exit_dte, None);
    }

    #[test]
    fn matrix_min_exit_dte_layers_base_default_below_toml_and_cli() {
        use crate::config::BacktestConfigBuilder;

        let dir = std::env::temp_dir().join(format!("cs_matrix_dte_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let toml_zero = dir.join("zero.toml");
        std::fs::write(&toml_zero, "[selection]\nmin_exit_dte = 0\n").unwrap();
        let toml_three = dir.join("three.toml");
        std::fs::write(&toml_three, "[selection]\nmin_exit_dte = 3\n").unwrap();

        let build_with = |argv: &[&str]| {
            let cli = Cli::try_parse_from(argv).expect("parse cli");
            let Commands::Matrix(args) = cli.command else {
                panic!("expected Matrix");
            };
            BacktestConfigBuilder::from_args(&args.to_backtest_args())
                .without_system_config()
                .with_default_min_exit_dte(1)
                .with_config_files(&args.conf)
                .unwrap()
                .build_raw_config()
                .unwrap()
                .0
                .selection
                .min_exit_dte
        };

        assert_eq!(
            build_with(&[
                "cs",
                "matrix",
                "--start",
                "2025-07-01",
                "--end",
                "2025-09-30"
            ]),
            1
        );
        assert_eq!(
            build_with(&[
                "cs",
                "matrix",
                "--start",
                "2025-07-01",
                "--end",
                "2025-09-30",
                "--conf",
                toml_zero.to_str().unwrap(),
            ]),
            0
        );
        assert_eq!(
            build_with(&[
                "cs",
                "matrix",
                "--start",
                "2025-07-01",
                "--end",
                "2025-09-30",
                "--conf",
                toml_three.to_str().unwrap(),
            ]),
            3
        );
        assert_eq!(
            build_with(&[
                "cs",
                "matrix",
                "--start",
                "2025-07-01",
                "--end",
                "2025-09-30",
                "--conf",
                toml_three.to_str().unwrap(),
                "--min-exit-dte",
                "0",
            ]),
            0
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn matrix_args_validates_min_straddle_dte_non_negative() {
        let cli_zero = Cli::try_parse_from([
            "cs",
            "matrix",
            "--start",
            "2025-07-01",
            "--end",
            "2025-09-30",
            "--min-straddle-dte",
            "0",
        ])
        .unwrap();
        let Commands::Matrix(args_zero) = cli_zero.command else {
            panic!("expected Matrix");
        };
        assert!(args_zero.parse_vehicles().is_ok());

        let cli_neg = Cli::try_parse_from([
            "cs",
            "matrix",
            "--start",
            "2025-07-01",
            "--end",
            "2025-09-30",
            "--min-straddle-dte=-1",
        ])
        .unwrap();
        let Commands::Matrix(args_neg) = cli_neg.command else {
            panic!("expected Matrix");
        };
        assert!(args_neg.parse_vehicles().is_err());
    }

    #[test]
    fn matrix_args_supports_wing_modes_and_min_exit_dte_override() {
        let cli_delta = Cli::try_parse_from([
            "cs",
            "matrix",
            "--start",
            "2025-07-01",
            "--end",
            "2025-09-30",
            "--wing-delta",
            "0.25",
            "--min-exit-dte",
            "0",
        ])
        .expect("parse delta wing");
        let Commands::Matrix(args_delta) = cli_delta.command else {
            panic!("expected Matrix");
        };
        assert_eq!(
            args_delta.parse_wing_width().unwrap(),
            WingWidthSpec::TargetDelta(0.25)
        );
        assert_eq!(
            args_delta.to_backtest_args().selection.min_exit_dte,
            Some(0)
        );

        let cli_abs = Cli::try_parse_from([
            "cs",
            "matrix",
            "--start",
            "2025-07-01",
            "--end",
            "2025-09-30",
            "--wing-width",
            "10",
        ])
        .expect("parse abs wing");
        let Commands::Matrix(args_abs) = cli_abs.command else {
            panic!("expected Matrix");
        };
        assert_eq!(
            args_abs.parse_wing_width().unwrap(),
            WingWidthSpec::Absolute(Decimal::from(10))
        );
    }

    #[test]
    fn matrix_args_rejects_conflicting_wings_and_bad_vehicle_lists() {
        assert!(Cli::try_parse_from([
            "cs",
            "matrix",
            "--start",
            "2025-07-01",
            "--end",
            "2025-09-30",
            "--wing-pct",
            "0.05",
            "--wing-width",
            "10",
        ])
        .is_err());

        assert!(Cli::try_parse_from([
            "cs",
            "matrix",
            "--start",
            "2025-07-01",
            "--end",
            "2025-09-30",
            "--wing-pct",
            "0.05",
            "--wing-delta",
            "0.25",
        ])
        .is_err());

        let cli_dup = Cli::try_parse_from([
            "cs",
            "matrix",
            "--start",
            "2025-07-01",
            "--end",
            "2025-09-30",
            "--vehicles",
            "straddle-long,straddle-long",
        ])
        .unwrap();
        let Commands::Matrix(args_dup) = cli_dup.command else {
            panic!("expected Matrix");
        };
        assert!(args_dup.parse_vehicles().is_err());

        let cli_bad_pct = Cli::try_parse_from([
            "cs",
            "matrix",
            "--start",
            "2025-07-01",
            "--end",
            "2025-09-30",
            "--wing-pct",
            "1.5",
        ])
        .unwrap();
        let Commands::Matrix(args_bad_pct) = cli_bad_pct.command else {
            panic!("expected Matrix");
        };
        assert!(args_bad_pct.parse_wing_width().is_err());

        let cli_unknown = Cli::try_parse_from([
            "cs",
            "matrix",
            "--start",
            "2025-07-01",
            "--end",
            "2025-09-30",
            "--vehicles",
            "nonexistent-spread",
        ])
        .unwrap();
        let Commands::Matrix(args_unknown) = cli_unknown.command else {
            panic!("expected Matrix");
        };
        assert!(args_unknown.parse_vehicles().is_err());
    }
}
