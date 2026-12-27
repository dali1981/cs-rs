//! Authoritative hedging trigger and capability policy.
//!
//! Centralizes which [`HedgeStrategy`] triggers require position gamma, which
//! [`DeltaComputation`] modes supply gamma, and trigger evaluation without
//! silently substituting `0.0` for missing gamma.

use super::{DeltaComputation, HedgeConfig, HedgeStrategy};
use thiserror::Error;

/// Errors raised when a hedging configuration or runtime trigger check cannot
/// satisfy its strategy's required inputs.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum HedgePolicyError {
    #[error(
        "hedge strategy `{strategy}` requires gamma, but delta mode `{delta_mode}` does not provide gamma; \
         use delta_mode = \"gamma\" or switch strategy to \"delta\" or \"time\""
    )]
    UnsupportedGammaTrigger {
        strategy: String,
        delta_mode: String,
    },
    #[error(
        "hedge strategy `{strategy}` requires finite position gamma, but none was provided by the delta provider"
    )]
    GammaUnavailable { strategy: String },
}

/// Validated rehedge trigger policy derived from [`HedgeConfig`] or a
/// [`HedgeStrategy`].
#[derive(Debug, Clone)]
pub struct RehedgePolicy {
    strategy: HedgeStrategy,
}

impl RehedgePolicy {
    /// Returns `true` when the trigger condition depends on option gamma.
    pub fn strategy_requires_gamma(strategy: &HedgeStrategy) -> bool {
        matches!(
            strategy,
            HedgeStrategy::GammaDrift { .. } | HedgeStrategy::GammaDollar { .. }
        )
    }

    /// Returns `true` when the configured delta provider computes gamma.
    pub fn delta_mode_provides_gamma(mode: &DeltaComputation) -> bool {
        matches!(mode, DeltaComputation::GammaApproximation)
    }

    /// Build a validated policy for `config`, rejecting gamma-triggered
    /// strategies paired with delta modes that provide no gamma.
    pub fn for_config(config: &HedgeConfig) -> Result<Self, HedgePolicyError> {
        if Self::strategy_requires_gamma(&config.strategy)
            && !Self::delta_mode_provides_gamma(&config.delta_computation)
        {
            return Err(HedgePolicyError::UnsupportedGammaTrigger {
                strategy: strategy_label(&config.strategy).to_string(),
                delta_mode: delta_mode_label(&config.delta_computation).to_string(),
            });
        }
        Ok(Self {
            strategy: config.strategy.clone(),
        })
    }

    /// Build a policy directly from a strategy (for runtime evaluation).
    pub fn from_strategy(strategy: HedgeStrategy) -> Self {
        Self { strategy }
    }

    /// Evaluate whether a rehedge should fire.
    ///
    /// Returns [`HedgePolicyError::GammaUnavailable`] when a gamma-triggered
    /// strategy receives `None` or a non-finite gamma.
    pub fn should_rehedge(
        &self,
        position_delta: f64,
        spot: f64,
        gamma: Option<f64>,
    ) -> Result<bool, HedgePolicyError> {
        match &self.strategy {
            HedgeStrategy::None => Ok(false),
            HedgeStrategy::TimeBased { .. } => Ok(true),
            HedgeStrategy::DeltaThreshold { threshold } => Ok(position_delta.abs() > *threshold),
            HedgeStrategy::GammaDrift { threshold } => {
                let g = gamma.filter(|v| v.is_finite()).ok_or_else(|| {
                    HedgePolicyError::GammaUnavailable {
                        strategy: strategy_label(&self.strategy).to_string(),
                    }
                })?;
                Ok(g.abs() * spot * 0.01 > *threshold)
            }
            HedgeStrategy::GammaDollar { threshold } => {
                let g = gamma.filter(|v| v.is_finite()).ok_or_else(|| {
                    HedgePolicyError::GammaUnavailable {
                        strategy: strategy_label(&self.strategy).to_string(),
                    }
                })?;
                Ok(g.abs() * spot * spot * 0.01 > *threshold)
            }
        }
    }
}

fn strategy_label(strategy: &HedgeStrategy) -> &'static str {
    match strategy {
        HedgeStrategy::None => "none",
        HedgeStrategy::TimeBased { .. } => "time",
        HedgeStrategy::DeltaThreshold { .. } => "delta",
        HedgeStrategy::GammaDrift { .. } => "gamma (delta_drift)",
        HedgeStrategy::GammaDollar { .. } => "gamma (dollar_gamma)",
    }
}

fn delta_mode_label(mode: &DeltaComputation) -> &'static str {
    match mode {
        DeltaComputation::GammaApproximation => "gamma",
        DeltaComputation::EntryIV { .. } => "entry-iv",
        DeltaComputation::EntryHV { .. } => "entry-hv",
        DeltaComputation::CurrentHV { .. } => "current-hv",
        DeltaComputation::CurrentMarketIV { .. } => "current-iv",
        DeltaComputation::HistoricalAverageIV { .. } => "historical-iv",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_accepts_gamma_trigger_only_with_gamma_approximation() {
        for strategy in [
            HedgeStrategy::GammaDrift { threshold: 0.10 },
            HedgeStrategy::GammaDollar { threshold: 10.0 },
        ] {
            let ok_cfg = HedgeConfig {
                strategy: strategy.clone(),
                delta_computation: DeltaComputation::GammaApproximation,
                ..HedgeConfig::default()
            };
            assert!(RehedgePolicy::for_config(&ok_cfg).is_ok());

            for mode in [
                DeltaComputation::EntryIV { _marker: () },
                DeltaComputation::EntryHV { window: 20 },
                DeltaComputation::CurrentHV { window: 20 },
                DeltaComputation::CurrentMarketIV { _marker: () },
                DeltaComputation::HistoricalAverageIV {
                    lookback_days: 20,
                    _marker: (),
                },
            ] {
                let bad_cfg = HedgeConfig {
                    strategy: strategy.clone(),
                    delta_computation: mode,
                    ..HedgeConfig::default()
                };
                assert!(matches!(
                    RehedgePolicy::for_config(&bad_cfg),
                    Err(HedgePolicyError::UnsupportedGammaTrigger { .. })
                ));
            }
        }
    }

    #[test]
    fn policy_errors_on_missing_or_non_finite_gamma() {
        for strategy in [
            HedgeStrategy::GammaDrift { threshold: 0.10 },
            HedgeStrategy::GammaDollar { threshold: 10.0 },
        ] {
            let policy = RehedgePolicy::from_strategy(strategy);
            assert!(matches!(
                policy.should_rehedge(0.0, 100.0, None),
                Err(HedgePolicyError::GammaUnavailable { .. })
            ));
            assert!(matches!(
                policy.should_rehedge(0.0, 100.0, Some(f64::NAN)),
                Err(HedgePolicyError::GammaUnavailable { .. })
            ));
            assert!(matches!(
                policy.should_rehedge(0.0, 100.0, Some(f64::INFINITY)),
                Err(HedgePolicyError::GammaUnavailable { .. })
            ));
        }

        let delta_policy =
            RehedgePolicy::from_strategy(HedgeStrategy::DeltaThreshold { threshold: 0.10 });
        assert_eq!(delta_policy.should_rehedge(0.20, 100.0, None), Ok(true));
        assert_eq!(delta_policy.should_rehedge(0.05, 100.0, None), Ok(false));
    }
}
