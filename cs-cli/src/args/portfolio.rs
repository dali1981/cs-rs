//! CLI arguments for post-matrix portfolio stages (`evaluate`, `risk-sweep`, `allocate`).

use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use clap::{Args, ValueEnum};
use cs_domain::portfolio::{
    AllocationPolicy, RebalanceCadence, RiskTargetPolicy, UnitRiskMeasure,
    DEFAULT_MIN_CAPITAL_FLOOR_F64,
};
use rust_decimal::Decimal;

/// Stage 2 sizing policy selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RiskSweepPolicyArg {
    #[value(name = "target-vol")]
    TargetVol,
    #[value(name = "fixed-fractional")]
    FixedFractional,
    #[value(name = "bpr-capped")]
    BprCapped,
}

/// Stage 2 unit risk measure selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RiskMeasureArg {
    #[value(name = "bs-stress")]
    BsStress,
    #[value(name = "max-loss")]
    MaxLoss,
    #[value(name = "rolling-vol")]
    RollingVol,
}

impl From<RiskMeasureArg> for UnitRiskMeasure {
    fn from(arg: RiskMeasureArg) -> Self {
        match arg {
            RiskMeasureArg::BsStress => Self::BsStressLoss,
            RiskMeasureArg::MaxLoss => Self::MaxLossOrMargin,
            RiskMeasureArg::RollingVol => Self::causal_rolling_vol_default(),
        }
    }
}

impl RiskSweepPolicyArg {
    /// The library preset at `val`; `flag` names the option in errors.
    pub fn preset(self, val: f64, flag: &str) -> Result<RiskTargetPolicy> {
        ensure!(
            val.is_finite() && val > 0.0,
            "{flag} values must be finite and > 0, got {val}"
        );
        let policy = match self {
            Self::TargetVol => RiskTargetPolicy::preset_target_vol(val),
            Self::FixedFractional => {
                ensure!(
                    val <= 1.0,
                    "fixed-fractional {flag} values must be in (0, 1], got {val}"
                );
                RiskTargetPolicy::preset_fixed_fractional(val)
            }
            Self::BprCapped => {
                ensure!(
                    val <= 1.0,
                    "bpr-capped {flag} values must be in (0, 1], got {val}"
                );
                RiskTargetPolicy::preset_bpr_capped(val)
            }
        };
        policy.validate().map_err(anyhow::Error::msg)?;
        Ok(policy)
    }
}

/// Stage 3 portfolio allocation policy selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum AllocationPolicyArg {
    #[value(name = "ew")]
    Ew,
    #[value(name = "ivp")]
    Ivp,
    #[value(name = "erc")]
    Erc,
    #[value(name = "mv")]
    Mv,
    #[value(name = "cvar")]
    Cvar,
}

impl From<AllocationPolicyArg> for AllocationPolicy {
    fn from(arg: AllocationPolicyArg) -> Self {
        match arg {
            AllocationPolicyArg::Ew => Self::EqualWeight,
            AllocationPolicyArg::Ivp => Self::InverseVolatility,
            AllocationPolicyArg::Erc => Self::EqualRiskContribution,
            AllocationPolicyArg::Mv => Self::shrinkage_mean_variance_default(),
            AllocationPolicyArg::Cvar => Self::cvar_constrained_default(),
        }
    }
}

/// Stage 3 rebalance schedule selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RebalanceArg {
    #[value(name = "quarterly")]
    Quarterly,
    #[value(name = "monthly")]
    Monthly,
    #[value(name = "static-diagnostic")]
    StaticDiagnostic,
}

impl From<RebalanceArg> for RebalanceCadence {
    fn from(arg: RebalanceArg) -> Self {
        match arg {
            RebalanceArg::Quarterly => Self::Quarterly,
            RebalanceArg::Monthly => Self::Monthly,
            RebalanceArg::StaticDiagnostic => Self::StaticDiagnostic,
        }
    }
}

/// Arguments for `cs evaluate` (Stage 1 Pure Signal Report).
#[derive(Debug, Clone, Args)]
pub struct EvaluateArgs {
    /// Input `cs matrix` Parquet or JSON path
    #[arg(long)]
    pub matrix: PathBuf,

    /// Optional tidy daily MTM sidecar Parquet or JSON path
    #[arg(long)]
    pub daily_marks: Option<PathBuf>,

    /// Optional `cs matrix --drops-output` JSON or Parquet path for fill-rate reporting
    #[arg(long)]
    pub drops: Option<PathBuf>,

    /// Comma-separated vehicle ID filter
    #[arg(long, value_delimiter = ',')]
    pub vehicles: Option<Vec<String>>,

    /// Print full transaction-cost sensitivity ladder per vehicle
    #[arg(long)]
    pub cost_ladder: bool,

    /// Minimum capital denominator floor in dollars (default: 50)
    #[arg(long, default_value_t = DEFAULT_MIN_CAPITAL_FLOOR_F64)]
    pub min_capital_floor: f64,

    /// Evaluate option-only P&L and marks (exclude stock-hedge P&L)
    #[arg(long)]
    pub option_only: bool,

    /// Optional output path (.parquet or .json)
    #[arg(long)]
    pub output: Option<PathBuf>,
}

/// Arguments for `cs risk-sweep` (Stage 2 Target-Risk Dependency Curve).
#[derive(Debug, Clone, Args)]
pub struct RiskSweepArgs {
    /// Input `cs matrix` Parquet or JSON path
    #[arg(long)]
    pub matrix: PathBuf,

    /// Optional tidy daily MTM sidecar Parquet or JSON path
    #[arg(long)]
    pub daily_marks: Option<PathBuf>,

    /// Comma-separated vehicle ID filter
    #[arg(long, value_delimiter = ',')]
    pub vehicles: Option<Vec<String>>,

    /// Causal sizing policy
    #[arg(long, value_enum)]
    pub policy: RiskSweepPolicyArg,

    /// Comma-separated target risk levels (e.g. 0.05,0.10,0.15,0.20,0.30)
    #[arg(long)]
    pub target_grid: String,

    /// Comma-separated initial equity levels in dollars (e.g. 25000,100000,500000,2000000)
    #[arg(long)]
    pub equity_grid: String,

    /// Ex-ante 1-contract unit risk estimator
    #[arg(long, value_enum, default_value_t = RiskMeasureArg::BsStress)]
    pub risk_measure: RiskMeasureArg,

    /// Simulate option-only P&L and marks (exclude stock-hedge P&L)
    #[arg(long)]
    pub option_only: bool,

    /// Optional output path (.parquet or .json)
    #[arg(long)]
    pub output: Option<PathBuf>,
}

impl RiskSweepArgs {
    pub fn parse_target_grid(&self) -> Result<Vec<RiskTargetPolicy>> {
        let mut out = Vec::new();
        for raw in self.target_grid.split(',') {
            let tok = raw.trim();
            if tok.is_empty() {
                continue;
            }
            let val: f64 = tok
                .parse()
                .with_context(|| format!("invalid target value '{tok}' in --target-grid"))?;
            let policy = self.policy.preset(val, "--target-grid")?;
            out.push(policy);
        }
        ensure!(
            !out.is_empty(),
            "--target-grid must contain at least one value"
        );
        Ok(out)
    }

    pub fn parse_equity_grid(&self) -> Result<Vec<Decimal>> {
        let mut out = Vec::new();
        for raw in self.equity_grid.split(',') {
            let tok = raw.trim();
            if tok.is_empty() {
                continue;
            }
            let val: Decimal = tok
                .parse()
                .with_context(|| format!("invalid equity value '{tok}' in --equity-grid"))?;
            ensure!(
                val > Decimal::ZERO,
                "all --equity-grid values must be > 0, got {val}"
            );
            out.push(val);
        }
        ensure!(
            !out.is_empty(),
            "--equity-grid must contain at least one value"
        );
        Ok(out)
    }
}

/// Arguments for `cs allocate` (Stage 3 Capital Allocation & Unified Portfolio Ledger).
#[derive(Debug, Clone, Args)]
pub struct AllocateArgs {
    /// Input `cs matrix` Parquet or JSON path
    #[arg(long)]
    pub matrix: PathBuf,

    /// Optional tidy daily MTM sidecar Parquet or JSON path
    #[arg(long)]
    pub daily_marks: Option<PathBuf>,

    /// Comma-separated vehicle ID filter
    #[arg(long, value_delimiter = ',')]
    pub vehicles: Option<Vec<String>>,

    /// Portfolio allocation policy
    #[arg(long, value_enum)]
    pub policy: AllocationPolicyArg,

    /// Portfolio target annualized volatility (e.g. 0.15)
    #[arg(long)]
    pub target_vol: f64,

    /// Initial portfolio equity in dollars (e.g. 500000)
    #[arg(long)]
    pub equity: f64,

    /// Walk-forward rebalance cadence
    #[arg(long, value_enum, default_value_t = RebalanceArg::Quarterly)]
    pub rebalance: RebalanceArg,

    /// Retain all candidate strategies despite failed qualification gates (with warnings)
    #[arg(long)]
    pub diagnostic_all: bool,

    /// Simulate option-only P&L and marks (exclude stock-hedge P&L)
    #[arg(long)]
    pub option_only: bool,

    /// Optional output path (.parquet or .json)
    #[arg(long)]
    pub output: Option<PathBuf>,
}
