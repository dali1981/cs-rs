//! Backtest command arguments

use super::portfolio::{RiskMeasureArg, RiskSweepPolicyArg};
use super::{CommonRunArgs, StrategyArgs};
use anyhow::{bail, ensure, Result};
use clap::Args;
use cs_backtest::portfolio::RiskTargetConfig;
use cs_backtest::{BacktestConfig, PortfolioExecutionConfig};
use cs_domain::ReturnBasis;
use rust_decimal::Decimal;
use std::path::PathBuf;

/// Arguments for the backtest command
#[derive(Debug, Clone, Args)]
pub struct BacktestArgs {
    #[command(flatten)]
    pub common: CommonRunArgs,

    /// Output file path
    #[arg(long)]
    pub output: Option<PathBuf>,

    #[command(flatten)]
    pub strategy: StrategyArgs,

    #[command(flatten)]
    pub portfolio: PortfolioBacktestArgs,
}

/// Opt-in sizing: `--account-equity` turns the run into a chronological portfolio.
#[derive(Debug, Clone, Default, Args)]
pub struct PortfolioBacktestArgs {
    /// Account equity in dollars; sizes trades through one portfolio, in time order
    #[arg(long, value_name = "DOLLARS")]
    pub account_equity: Option<Decimal>,

    /// Sizing policy (needs --target-risk; default: fixed-fractional)
    #[arg(long, value_enum)]
    pub sizing_policy: Option<RiskSweepPolicyArg>,

    /// Policy target as a fraction: annual vol, risk per trade or max BPR use
    #[arg(long)]
    pub target_risk: Option<f64>,

    /// 1-contract unit risk estimator (default follows the policy)
    #[arg(long, value_enum)]
    pub risk_measure: Option<RiskMeasureArg>,

    /// Mark open positions daily in portfolio mode
    #[arg(long)]
    pub daily_marks: bool,

    /// Exclude stock-hedge P&L and marks in portfolio mode
    #[arg(long)]
    pub option_only: bool,
}

impl PortfolioBacktestArgs {
    /// `None` without `--account-equity`; every other portfolio flag then fails.
    /// With it, run options the portfolio cannot report are rejected.
    pub fn to_execution_config(
        &self,
        config: &BacktestConfig,
        return_basis_given: bool,
    ) -> Result<Option<PortfolioExecutionConfig>> {
        let Some(equity) = self.account_equity else {
            let given = [
                ("--sizing-policy", self.sizing_policy.is_some()),
                ("--target-risk", self.target_risk.is_some()),
                ("--risk-measure", self.risk_measure.is_some()),
                ("--daily-marks", self.daily_marks),
                ("--option-only", self.option_only),
            ];
            if let Some((flag, _)) = given.iter().find(|(_, set)| *set) {
                bail!("{flag} needs --account-equity");
            }
            return Ok(None);
        };
        ensure!(
            equity > Decimal::ZERO,
            "--account-equity must be > 0, got {equity}"
        );
        ensure!(
            !return_basis_given && config.return_basis == ReturnBasis::default(),
            "--return-basis / [metrics] return_basis does not apply with --account-equity: \
             portfolio mode measures returns on account equity"
        );
        // attribution first: it also switches realized-vol tracking on
        ensure!(
            config.attribution_config.is_none(),
            "portfolio-level Greek attribution is not yet supported with --account-equity"
        );
        ensure!(
            !config.hedge_config.track_realized_vol,
            "portfolio-level realized-vol reporting is not yet supported with --account-equity"
        );
        let mut risk = match (self.sizing_policy, self.target_risk) {
            (None, None) => RiskTargetConfig::default(),
            (Some(policy), Some(value)) => {
                RiskTargetConfig::default_for_policy(policy.preset(value, "--target-risk")?)
            }
            (Some(_), None) => bail!("--sizing-policy needs --target-risk"),
            (None, Some(_)) => bail!("--target-risk needs --sizing-policy"),
        };
        if let Some(measure) = self.risk_measure {
            risk.unit_risk_measure = measure.into();
        }
        risk.include_hedge_pnl = !self.option_only;
        risk.hedge_capital_basis = config.hedge_config.capital_basis;
        risk.hedge_margin_rate = config.hedge_config.margin_rate;
        risk.validate()?;
        Ok(Some(PortfolioExecutionConfig::from_risk_target(
            equity, &risk,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cs_domain::portfolio::{RiskTargetPolicy, UnitRiskMeasure};

    #[test]
    fn every_portfolio_flag_reaches_the_execution_config() {
        let mut config = BacktestConfig::default();
        config.hedge_config.margin_rate = 0.3;
        let args = PortfolioBacktestArgs {
            account_equity: Some(Decimal::from(1000)),
            sizing_policy: Some(RiskSweepPolicyArg::BprCapped),
            target_risk: Some(0.4),
            risk_measure: Some(RiskMeasureArg::MaxLoss),
            daily_marks: true,
            option_only: true,
        };
        let built = args.to_execution_config(&config, false).unwrap().unwrap();
        assert_eq!(built.initial_equity, Decimal::from(1000));
        assert_eq!(built.unit_risk_measure, UnitRiskMeasure::MaxLossOrMargin);
        assert!(!built.include_hedge_pnl);
        assert_eq!(built.hedge_margin_rate, 0.3);
        assert!(matches!(
            built.mode,
            cs_backtest::PortfolioAllocationMode::SingleStrategy {
                policy: RiskTargetPolicy::BprCapped { .. }
            }
        ));
        assert!(PortfolioBacktestArgs::default()
            .to_execution_config(&config, false)
            .unwrap()
            .is_none());
    }

    #[test]
    fn a_non_finite_or_out_of_range_target_is_rejected() {
        for value in [f64::NAN, f64::INFINITY, -0.1, 1.5] {
            let args = PortfolioBacktestArgs {
                account_equity: Some(Decimal::from(1000)),
                sizing_policy: Some(RiskSweepPolicyArg::FixedFractional),
                target_risk: Some(value),
                ..PortfolioBacktestArgs::default()
            };
            assert!(args
                .to_execution_config(&BacktestConfig::default(), false)
                .is_err());
        }
    }
}
