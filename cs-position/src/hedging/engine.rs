//! Hedging Simulator - Trade simulation with integrated hedging
//!
//! This module provides a simulation function that integrates hedging directly
//! into the trade execution loop. Hedging happens DURING the trade lifetime:
//!
//! ```text
//! Timeline:
//! ─────────────────────────────────────────────────────────────────────►
//! │                                                                     │
//! ENTRY                        REHEDGES                              EXIT
//! │                                                                     │
//! ├── Get spot/surface         ├── Get spot                       ├── Get spot/surface
//! ├── Price entry              ├── Compute delta                  ├── Price exit
//! ├── Init hedge (Δ=0)         ├── Adjust hedge if needed         ├── Finalize hedge
//! │                            ├── Track P&L                       │
//! │                            │                                   │
//! t₀                          t₁, t₂, t₃, ...                      tₙ
//! ```
//!
//! # Usage
//!
//! ```ignore
//! // In any strategy's execute_trade:
//! let sim = simulate_with_hedging(
//!     &trade,
//!     &pricer,
//!     options_repo,
//!     equity_repo,
//!     entry_time,
//!     exit_time,
//!     exec_config.hedge_config.as_ref(),
//!     self.timing(),
//! ).await?;
//!
//! // sim.hedge_position contains the hedge P&L
//! ```

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;

use cs_analytics::DEFAULT_RISK_FREE_RATE;
use cs_domain::{
    CompositeTrade, DeltaComputation, EquityDataRepository, GenericHedgeState, HedgeConfig,
    HedgeError, HedgePosition, OptionsDataRepository, ReadFailure, RepositoryError,
};

use super::delta_providers::{
    CurrentHVProvider, CurrentMarketIVProvider, EntryVolatilityProvider,
    GammaApproximationProvider, HistoricalAverageIVProvider,
};
use super::schedule::RehedgeSchedule;
use crate::settlement::ExecutionError;
use cs_pricing::historical_volatility::{historical_volatility, HistoricalVolatilityError};
use cs_pricing::iv_surface_builder::build_iv_surface_minute_aligned;
use cs_pricing::{CompositePricer, CompositePricing};
use std::sync::Arc;

/// Inputs for simulating a pure delta-hedging trajectory over `[entry_time, exit_time]`.
#[derive(Debug, Clone)]
pub struct HedgePathInput<'a> {
    pub symbol: &'a str,
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub entry_spot: f64,
    pub exit_spot: Option<f64>,
    pub entry_delta: Option<f64>,
    pub entry_gamma: Option<f64>,
    pub entry_iv: Option<f64>,
    pub exit_iv: Option<f64>,
    pub attribution_enabled: bool,
}

/// Composable hedging engine for any open `CompositeTrade`.
pub struct HedgingEngine;

impl HedgingEngine {
    /// Simulate a pure hedging trajectory over `[entry_time, exit_time]`,
    /// completely decoupled from exit option trade pricing.
    pub async fn simulate_hedge_path<T>(
        trade: &T,
        input: &HedgePathInput<'_>,
        hedge_config: &HedgeConfig,
        options: Arc<dyn OptionsDataRepository>,
        equity: Arc<dyn EquityDataRepository>,
    ) -> Result<HedgePosition, HedgeError>
    where
        T: CompositeTrade + Clone + Send + Sync,
    {
        cs_domain::RehedgePolicy::for_config(hedge_config)
            .map_err(|e| HedgeError::Unavailable(e.to_string()))?;
        let equity_repo = equity.as_ref();

        tracing::debug!(
            symbol = %input.symbol,
            entry_delta = ?input.entry_delta,
            entry_gamma = ?input.entry_gamma,
            entry_iv = ?input.entry_iv,
            delta_mode = ?hedge_config.delta_computation,
            "Initializing hedge state"
        );

        match &hedge_config.delta_computation {
            DeltaComputation::GammaApproximation => {
                let entry_delta = input.entry_delta.filter(|v| v.is_finite()).ok_or_else(|| {
                    HedgeError::Unavailable(
                        "entry delta unavailable (missing or partial leg Greeks)".to_string(),
                    )
                })?;
                let entry_gamma = input.entry_gamma.filter(|v| v.is_finite()).ok_or_else(|| {
                    HedgeError::Unavailable(
                        "entry gamma unavailable (missing or partial leg Greeks)".to_string(),
                    )
                })?;
                let provider =
                    GammaApproximationProvider::new(entry_delta, entry_gamma, input.entry_spot);
                run_hedge_loop_with_options(hedge_config, provider, equity_repo, input, None).await
            }
            DeltaComputation::EntryIV { .. } => match input.entry_iv {
                None => Err(HedgeError::Unavailable("entry IV unavailable".to_string())),
                Some(iv) => {
                    let provider = EntryVolatilityProvider::new_entry_iv(
                        trade.clone(),
                        iv,
                        DEFAULT_RISK_FREE_RATE,
                    );
                    run_hedge_loop_with_options(hedge_config, provider, equity_repo, input, None)
                        .await
                }
            },
            DeltaComputation::EntryHV { window } => {
                match historical_volatility(equity_repo, input.symbol, input.entry_time, *window)
                    .await
                {
                    Err(HistoricalVolatilityError::Repository(rf)) => {
                        Err(HedgeError::Repository(rf))
                    }
                    Err(e @ HistoricalVolatilityError::InsufficientData { .. }) => Err(
                        HedgeError::Unavailable(format!("entry HV unavailable: {e}")),
                    ),
                    Ok(entry_hv) => {
                        tracing::debug!(
                            symbol = %input.symbol,
                            entry_hv = entry_hv,
                            window = window,
                            "Using EntryHV delta provider"
                        );
                        let provider = EntryVolatilityProvider::new_entry_hv(
                            trade.clone(),
                            entry_hv,
                            DEFAULT_RISK_FREE_RATE,
                        );
                        run_hedge_loop_with_options(
                            hedge_config,
                            provider,
                            equity_repo,
                            input,
                            Some(entry_hv),
                        )
                        .await
                    }
                }
            }
            DeltaComputation::CurrentHV { window } => {
                let provider = CurrentHVProvider::new(
                    trade.clone(),
                    Arc::clone(&equity),
                    input.symbol.to_string(),
                    *window,
                    DEFAULT_RISK_FREE_RATE,
                );
                run_hedge_loop_with_options(hedge_config, provider, equity_repo, input, None).await
            }
            DeltaComputation::CurrentMarketIV { .. } => {
                let provider = CurrentMarketIVProvider::new(
                    trade.clone(),
                    Arc::clone(&options),
                    Arc::clone(&equity),
                    input.symbol.to_string(),
                    DEFAULT_RISK_FREE_RATE,
                );
                run_hedge_loop_with_options(hedge_config, provider, equity_repo, input, None).await
            }
            DeltaComputation::HistoricalAverageIV { lookback_days, .. } => {
                let provider = HistoricalAverageIVProvider::new(
                    trade.clone(),
                    Arc::clone(&options),
                    Arc::clone(&equity),
                    input.symbol.to_string(),
                    *lookback_days,
                    DEFAULT_RISK_FREE_RATE,
                );
                run_hedge_loop_with_options(hedge_config, provider, equity_repo, input, None).await
            }
        }
    }
}

/// Output from simulation with integrated hedging
#[derive(Debug)]
pub struct HedgedSimulationOutput<P> {
    /// Pricing at entry
    pub entry_pricing: P,
    /// Pricing at exit
    pub exit_pricing: P,
    /// Spot price at entry
    pub entry_spot: f64,
    /// Spot price at exit
    pub exit_spot: f64,
    /// Entry timestamp
    pub entry_time: DateTime<Utc>,
    /// Exit timestamp
    pub exit_time: DateTime<Utc>,
    /// Entry surface timestamp (may differ from entry_time if data not available)
    pub entry_surface_time: Option<DateTime<Utc>>,
    /// Exit surface timestamp
    pub exit_surface_time: DateTime<Utc>,
    /// Hedge position with P&L (None if hedging disabled)
    pub hedge_position: Option<HedgePosition>,
    /// Why a configured hedge did not run, e.g. no entry IV or HV. The caller
    /// drops the trade rather than report it hedged (RS-5.2).
    pub hedge_error: Option<String>,
}

/// Precomputed entry pricing inputs for hedged simulation
#[derive(Debug)]
pub struct EntryPricingContext<P> {
    pub pricing: P,
    pub spot: f64,
    pub surface_time: Option<DateTime<Utc>>,
}

impl<P> HedgedSimulationOutput<P> {
    /// Get hedge P&L (0 if no hedging)
    pub fn hedge_pnl(&self) -> Decimal {
        self.hedge_position
            .as_ref()
            .and_then(|pos| pos.try_calculate_pnl(self.exit_spot).ok())
            .unwrap_or(Decimal::ZERO)
    }

    /// Get total hedge transaction costs
    pub fn hedge_costs(&self) -> Decimal {
        self.hedge_position
            .as_ref()
            .map(|pos| pos.total_cost)
            .unwrap_or(Decimal::ZERO)
    }

    /// Number of rehedges performed
    pub fn rehedge_count(&self) -> usize {
        self.hedge_position
            .as_ref()
            .map(|pos| pos.rehedge_count())
            .unwrap_or(0)
    }
}

/// Simulate a trade with integrated hedging
///
/// This is THE simulation function - hedging happens during execution,
/// not as post-processing. The flow is:
///
/// 1. ENTRY: Get spot, build surface, price entry, initialize hedge
/// 2. HEDGING LOOP: For each rehedge time, get spot, update hedge state
/// 3. EXIT: Get spot, build surface, price exit, finalize hedge
///
/// # Type Parameters
/// * `T` - Trade type implementing CompositeTrade
///
/// # Arguments
/// * `trade` - The trade to simulate
/// * `pricer` - Composite pricer for the trade
/// * `options_repo` - Options data repository
/// * `equity_repo` - Equity data repository
/// * `entry_time` - Entry timestamp
/// * `exit_time` - Exit timestamp
/// * `hedge_config` - Hedging configuration (None = no hedging)
/// * `timing` - Timing strategy (provides rehedge schedule)
///
/// # Returns
/// `HedgedSimulationOutput` with pricing and hedge position
pub async fn simulate_with_hedging<T>(
    trade: &T,
    pricer: &CompositePricer,
    options: Arc<dyn OptionsDataRepository>,
    equity: Arc<dyn EquityDataRepository>,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
    hedge_config: Option<&HedgeConfig>,
) -> Result<HedgedSimulationOutput<CompositePricing>, ExecutionError>
where
    T: CompositeTrade + Clone + Send + Sync,
{
    let symbol = trade.symbol().ok_or_else(|| {
        ExecutionError::InvalidSpread("trade has no legs (missing symbol)".into())
    })?;
    let options_repo = options.as_ref();
    let equity_repo = equity.as_ref();

    let entry_spot = equity_repo
        .get_spot_price(symbol, entry_time)
        .await
        .map_err(|e| ExecutionError::from_spot_error(symbol, entry_time, e))?;
    let entry_spot_f64 = entry_spot.to_f64();
    let entry_chain = options_repo
        .get_option_bars_at_time(symbol, entry_time)
        .await
        .map_err(|e| ExecutionError::from_options_error(symbol, entry_time, e))?;
    let entry_surface = build_iv_surface_minute_aligned(&entry_chain, equity_repo, symbol).await?;
    let entry_surface_time = entry_surface.as_ref().map(|s| s.as_of_time());

    let entry_pricing = pricer.price(
        trade,
        &entry_chain,
        entry_spot_f64,
        entry_time,
        entry_surface.as_ref(),
    )?;
    let entry_context = EntryPricingContext {
        pricing: entry_pricing,
        spot: entry_spot_f64,
        surface_time: entry_surface_time,
    };

    simulate_with_hedging_prepriced(
        trade,
        pricer,
        Arc::clone(&options),
        Arc::clone(&equity),
        entry_time,
        exit_time,
        hedge_config,
        entry_context,
    )
    .await
}

/// Simulate with precomputed entry pricing (skips entry pricing pass).
pub async fn simulate_with_hedging_prepriced<T>(
    trade: &T,
    pricer: &CompositePricer,
    options: Arc<dyn OptionsDataRepository>,
    equity: Arc<dyn EquityDataRepository>,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
    hedge_config: Option<&HedgeConfig>,
    entry: EntryPricingContext<CompositePricing>,
) -> Result<HedgedSimulationOutput<CompositePricing>, ExecutionError>
where
    T: CompositeTrade + Clone + Send + Sync,
{
    let symbol = trade.symbol().ok_or_else(|| {
        ExecutionError::InvalidSpread("trade has no legs (missing symbol)".into())
    })?;
    let options_repo = options.as_ref();
    let equity_repo = equity.as_ref();
    let EntryPricingContext {
        pricing: entry_pricing,
        spot: entry_spot_f64,
        surface_time: entry_surface_time,
    } = entry;

    // PHASE 2: HEDGING LOOP (if configured)
    let (hedge_position, hedge_error) = if let Some(config) = hedge_config {
        if config.is_enabled() {
            let input = HedgePathInput {
                symbol,
                entry_time,
                exit_time,
                entry_spot: entry_spot_f64,
                exit_spot: None,
                entry_delta: entry_pricing.net_delta(),
                entry_gamma: entry_pricing.net_gamma(),
                entry_iv: entry_pricing.primary_iv(),
                exit_iv: None,
                attribution_enabled: false,
            };
            match HedgingEngine::simulate_hedge_path(
                trade,
                &input,
                config,
                Arc::clone(&options),
                Arc::clone(&equity),
            )
            .await
            {
                Ok(pos) => (Some(pos), None),
                Err(HedgeError::Unavailable(e)) => (None, Some(e)),
                Err(HedgeError::Repository(rf)) => return Err(ExecutionError::Repository(rf)),
            }
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    // =========================================================================
    // PHASE 3: EXIT
    // =========================================================================

    if exit_time == entry_time {
        let entry_pricing_clone = entry_pricing.clone();
        return Ok(HedgedSimulationOutput {
            entry_pricing: entry_pricing_clone,
            exit_pricing: entry_pricing,
            entry_spot: entry_spot_f64,
            exit_spot: entry_spot_f64,
            entry_time,
            exit_time,
            entry_surface_time,
            exit_surface_time: entry_surface_time.unwrap_or(entry_time),
            hedge_position,
            hedge_error,
        });
    }

    // Get spot at exit
    let exit_spot = equity_repo
        .get_spot_price(symbol, exit_time)
        .await
        .map_err(|e| ExecutionError::from_spot_error(symbol, exit_time, e))?;
    let exit_spot_f64 = exit_spot.to_f64();

    // Get option chain at exit (with tolerance for timing)
    let (exit_chain, exit_surface_time) = match pricer.inner().fill_policy() {
        cs_domain::FillPolicy::FixedWindow => options_repo
            .get_option_bars_at_or_after_time(symbol, exit_time, 30)
            .await
            .map_err(|e| ExecutionError::from_options_error(symbol, exit_time, e))?,
        // No look-ahead: the chain is the prints up to the exit time, over the surface window
        cs_domain::FillPolicy::Density(fill) => {
            let chain = options_repo
                .get_option_bars_at_time_within(
                    symbol,
                    exit_time,
                    chrono::Duration::minutes(fill.surface_window_minutes.into()),
                )
                .await
                .map_err(|e| ExecutionError::from_options_error(symbol, exit_time, e))?;
            let time = cs_domain::repositories::snapshot_time(&chain, exit_time);
            (chain, time)
        }
    };

    // Build exit IV surface
    let exit_surface = build_iv_surface_minute_aligned(&exit_chain, equity_repo, symbol).await?;

    // Price at exit (on-demand same-day fallback ONLY if MissingQuotePolicy::SameDaySameTypePrint)
    let exit_pricing = cs_pricing::price_trade_with_same_day_fallback(
        pricer,
        trade,
        cs_pricing::SameDayPricingInput {
            symbol,
            chain: &exit_chain,
            spot: exit_spot_f64,
            timestamp: exit_time,
            iv_surface: exit_surface.as_ref(),
        },
        options_repo,
        equity_repo,
    )
    .await?;

    // Log summary
    if let Some(ref pos) = hedge_position {
        let hedge_pnl = pos
            .try_calculate_pnl(exit_spot_f64)
            .map_err(ExecutionError::HedgeFailed)?;
        tracing::info!(
            symbol = %symbol,
            rehedges = pos.rehedge_count(),
            hedge_pnl = %hedge_pnl,
            total_cost = %pos.total_cost,
            "Simulation with hedging complete"
        );
    }

    Ok(HedgedSimulationOutput {
        entry_pricing,
        exit_pricing,
        entry_spot: entry_spot_f64,
        exit_spot: exit_spot_f64,
        entry_time,
        exit_time,
        entry_surface_time,
        exit_surface_time,
        hedge_position,
        hedge_error,
    })
}

/// Run the hedging loop with a specific delta provider
async fn run_hedge_loop_with_options<P: cs_domain::DeltaProvider>(
    config: &HedgeConfig,
    provider: P,
    equity_repo: &dyn EquityDataRepository,
    input: &HedgePathInput<'_>,
    entry_hv: Option<f64>,
) -> Result<HedgePosition, HedgeError> {
    let mut state = GenericHedgeState::new(config.clone(), provider, input.attribution_enabled);
    if let Some(hv) = entry_hv {
        state.set_entry_hv(hv);
    }

    let rehedge_times = RehedgeSchedule::times(input.entry_time, input.exit_time, &config.strategy);

    tracing::debug!(
        symbol = %input.symbol,
        rehedge_count = rehedge_times.len(),
        "Running hedge loop"
    );

    for rehedge_time in rehedge_times {
        if state.at_max_rehedges() {
            tracing::debug!(symbol = %input.symbol, "Max rehedges reached");
            break;
        }

        // A skipped rehedge would leave the position unhedged over that
        // interval while the trade still counts as hedged, so any NotFound
        // fails the hedge (HEDGE_FAILED) and any other RepositoryError stops
        // the run (R6).
        let spot = match equity_repo.get_spot_price(input.symbol, rehedge_time).await {
            Ok(sp) => sp.to_f64(),
            Err(RepositoryError::NotFound(e)) => {
                return Err(HedgeError::Unavailable(format!(
                    "rehedge spot at {rehedge_time}: {e}"
                )));
            }
            Err(err) => {
                return Err(HedgeError::Repository(ReadFailure::new(
                    input.symbol,
                    rehedge_time,
                    err,
                )));
            }
        };

        if let Err(err) = state.update(rehedge_time, spot).await {
            return Err(match err {
                HedgeError::Repository(rf) => HedgeError::Repository(rf),
                HedgeError::Unavailable(msg) => {
                    HedgeError::Unavailable(format!("hedge update at {rehedge_time}: {msg}"))
                }
            });
        }
    }

    // Finalize with exit spot; the entry spot is not a stand-in for it
    let exit_spot = match input.exit_spot {
        Some(s) => s,
        None => match equity_repo
            .get_spot_price(input.symbol, input.exit_time)
            .await
        {
            Ok(sp) => sp.to_f64(),
            Err(RepositoryError::NotFound(e)) => {
                return Err(HedgeError::Unavailable(format!(
                    "exit spot at {}: {e}",
                    input.exit_time
                )));
            }
            Err(err) => {
                return Err(HedgeError::Repository(ReadFailure::new(
                    input.symbol,
                    input.exit_time,
                    err,
                )));
            }
        },
    };

    state
        .finalize(exit_spot, input.entry_iv, input.exit_iv)
        .map_err(HedgeError::Unavailable)
}

#[cfg(test)]
async fn run_hedge_loop<P: cs_domain::DeltaProvider>(
    config: &HedgeConfig,
    provider: P,
    equity_repo: &dyn EquityDataRepository,
    symbol: &str,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
    entry_iv: Option<f64>,
) -> Result<HedgePosition, HedgeError> {
    let input = HedgePathInput {
        symbol,
        entry_time,
        exit_time,
        entry_spot: 0.0,
        exit_spot: None,
        entry_delta: None,
        entry_gamma: None,
        entry_iv,
        exit_iv: None,
        attribution_enabled: false,
    };
    run_hedge_loop_with_options(config, provider, equity_repo, &input, None).await
}

// =============================================================================
// Helper functions to extract Greeks from pricing
// =============================================================================

/// Trait for types that have delta
pub trait HasDelta {
    fn net_delta(&self) -> Option<f64>;
}

/// Trait for types that have gamma
pub trait HasGamma {
    fn net_gamma(&self) -> Option<f64>;
}

/// Trait for types that have IV
pub trait HasIV {
    fn primary_iv(&self) -> Option<f64>;
}

// Implement for common pricing types

impl HasDelta for CompositePricing {
    fn net_delta(&self) -> Option<f64> {
        self.net_delta
    }
}

impl HasGamma for CompositePricing {
    fn net_gamma(&self) -> Option<f64> {
        self.net_gamma
    }
}

impl HasIV for CompositePricing {
    fn primary_iv(&self) -> Option<f64> {
        // Average IV across all legs
        // LegPricing.iv is Option<f64>
        let ivs: Vec<f64> = self
            .legs
            .iter()
            .filter_map(|(pricing, _)| pricing.iv)
            .filter(|iv| *iv > 0.0)
            .collect();

        if ivs.is_empty() {
            None
        } else {
            Some(ivs.iter().sum::<f64>() / ivs.len() as f64)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hedged_output_defaults() {
        let output: HedgedSimulationOutput<()> = HedgedSimulationOutput {
            entry_pricing: (),
            exit_pricing: (),
            entry_spot: 100.0,
            exit_spot: 105.0,
            entry_time: Utc::now(),
            exit_time: Utc::now(),
            entry_surface_time: None,
            exit_surface_time: Utc::now(),
            hedge_position: None,
            hedge_error: None,
        };

        assert_eq!(output.hedge_pnl(), Decimal::ZERO);
        assert_eq!(output.hedge_costs(), Decimal::ZERO);
        assert_eq!(output.rehedge_count(), 0);
    }

    use async_trait::async_trait;
    use chrono::{Duration, NaiveDate};
    use cs_domain::datetime::eastern_to_utc;
    use cs_domain::{EquityBar, HedgeStrategy, RepositoryError, SpotPrice};

    use super::super::delta_providers::GammaApproximationProvider;

    /// Spot of 100 everywhere except at `fail_at`
    struct Spot {
        fail_at: DateTime<Utc>,
    }

    #[async_trait]
    impl EquityDataRepository for Spot {
        async fn get_spot_price(
            &self,
            _: &str,
            at: DateTime<Utc>,
        ) -> Result<SpotPrice, RepositoryError> {
            if at == self.fail_at {
                return Err(RepositoryError::NotFound("no bar".into()));
            }
            Ok(SpotPrice::new(Decimal::new(100, 0), at))
        }
        async fn get_bars(&self, _: &str, _: NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> {
            Ok(vec![])
        }
    }

    async fn hedge_with_spot_failing_at(
        fail_at: DateTime<Utc>,
    ) -> Result<HedgePosition, HedgeError> {
        let day = NaiveDate::from_ymd_opt(2025, 1, 27).unwrap();
        let t = |h, m| eastern_to_utc(day, chrono::NaiveTime::from_hms_opt(h, m, 0).unwrap());
        let config = HedgeConfig {
            strategy: HedgeStrategy::TimeBased {
                interval: Duration::hours(1),
            },
            ..HedgeConfig::default()
        };
        run_hedge_loop(
            &config,
            GammaApproximationProvider::new(0.5, 0.01, 100.0),
            &Spot { fail_at },
            "TEST",
            t(10, 0),
            t(15, 45),
            None,
        )
        .await
    }

    /// A rehedge whose spot cannot be read fails the hedge, it is not skipped (RS-0.3)
    #[tokio::test]
    async fn failed_rehedge_spot_fails_the_hedge() {
        let day = NaiveDate::from_ymd_opt(2025, 1, 27).unwrap();
        let at = eastern_to_utc(day, chrono::NaiveTime::from_hms_opt(11, 0, 0).unwrap());
        let err = hedge_with_spot_failing_at(at)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("rehedge spot"), "{err}");
    }

    /// A missing exit spot fails the hedge, it does not fall back to the entry spot (RS-0.3)
    #[tokio::test]
    async fn missing_exit_spot_fails_the_hedge() {
        let day = NaiveDate::from_ymd_opt(2025, 1, 27).unwrap();
        let at = eastern_to_utc(day, chrono::NaiveTime::from_hms_opt(15, 45, 0).unwrap());
        let err = hedge_with_spot_failing_at(at)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("exit spot"), "{err}");
    }

    #[tokio::test]
    async fn gamma_approximation_hedging_fails_on_partial_greeks() {
        use cs_analytics::Greeks;
        use cs_domain::{
            CallPut, DeltaComputation, LegPosition, OptionBar, OptionLeg, Strike, StructureKind,
            StructuredTrade, TradeDirection,
        };
        use cs_pricing::LegPricing;

        struct DummyOptions;
        #[async_trait]
        impl OptionsDataRepository for DummyOptions {
            async fn get_option_bars(
                &self,
                _: &str,
                _: NaiveDate,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                Ok(vec![])
            }
            async fn get_option_minute_bars(
                &self,
                _: &str,
                _: NaiveDate,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                Ok(vec![])
            }
            async fn get_option_bars_at_time(
                &self,
                _: &str,
                _: DateTime<Utc>,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                Ok(vec![])
            }
            async fn get_option_bars_at_time_within(
                &self,
                _: &str,
                _: DateTime<Utc>,
                _: Duration,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                Ok(vec![])
            }
            async fn get_option_bars_at_or_after_time(
                &self,
                _: &str,
                at: DateTime<Utc>,
                _: u32,
            ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
                Ok((vec![], at))
            }
            async fn get_available_expirations(
                &self,
                _: &str,
                _: NaiveDate,
            ) -> Result<Vec<NaiveDate>, RepositoryError> {
                Ok(vec![])
            }
            async fn get_available_strikes(
                &self,
                _: &str,
                _: NaiveDate,
                _: NaiveDate,
            ) -> Result<Vec<Strike>, RepositoryError> {
                Ok(vec![])
            }
        }

        let day = NaiveDate::from_ymd_opt(2025, 1, 27).unwrap();
        let at = eastern_to_utc(day, chrono::NaiveTime::from_hms_opt(10, 0, 0).unwrap());
        let leg = |expiration| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::new(100, 0)).unwrap(),
                expiration,
                CallPut::Call,
            )
        };
        let short_exp = NaiveDate::from_ymd_opt(2025, 1, 31).unwrap();
        let long_exp = NaiveDate::from_ymd_opt(2025, 2, 14).unwrap();
        let trade = StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(short_exp), LegPosition::Short),
                (leg(long_exp), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let pricing = CompositePricing::from_legs(vec![
            (
                LegPricing {
                    price: Decimal::new(200, 2),
                    iv: Some(0.30),
                    greeks: Some(Greeks {
                        delta: 0.5,
                        gamma: 0.02,
                        theta: -0.05,
                        vega: 0.1,
                        rho: 0.0,
                    }),
                    expiration: short_exp,
                    source: cs_domain::PriceSource::Print,
                    conditions: Vec::new(),
                },
                LegPosition::Short,
            ),
            (
                LegPricing {
                    price: Decimal::new(300, 2),
                    iv: None,
                    greeks: None,
                    expiration: long_exp,
                    source: cs_domain::PriceSource::Print,
                    conditions: Vec::new(),
                },
                LegPosition::Long,
            ),
        ]);
        let config = HedgeConfig {
            strategy: HedgeStrategy::DeltaThreshold { threshold: 0.10 },
            delta_computation: DeltaComputation::GammaApproximation,
            ..HedgeConfig::default()
        };
        let equity: Arc<dyn EquityDataRepository> = Arc::new(Spot {
            fail_at: at + Duration::days(365),
        });
        let options: Arc<dyn OptionsDataRepository> = Arc::new(DummyOptions);

        let sim = simulate_with_hedging_prepriced(
            &trade,
            &CompositePricer::default(),
            options,
            equity,
            at,
            at,
            Some(&config),
            EntryPricingContext {
                pricing,
                spot: 100.0,
                surface_time: None,
            },
        )
        .await
        .unwrap();

        assert!(sim.hedge_position.is_none());
        let err = sim
            .hedge_error
            .expect("expected hedge_error on partial Greeks");
        assert!(err.contains("Greeks") || err.contains("delta"), "{err}");
    }

    #[tokio::test]
    async fn gamma_trigger_rejects_delta_modes_without_gamma() {
        use cs_domain::{CallPut, DeltaComputation, LegPosition, OptionBar, OptionLeg, Strike};

        struct EmptyOptions;
        #[async_trait]
        impl OptionsDataRepository for EmptyOptions {
            async fn get_option_bars(
                &self,
                _: &str,
                _: NaiveDate,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                Ok(vec![])
            }
            async fn get_option_minute_bars(
                &self,
                _: &str,
                _: NaiveDate,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                Ok(vec![])
            }
            async fn get_option_bars_at_time(
                &self,
                _: &str,
                _: DateTime<Utc>,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                Ok(vec![])
            }
            async fn get_option_bars_at_time_within(
                &self,
                _: &str,
                _: DateTime<Utc>,
                _: Duration,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                Ok(vec![])
            }
            async fn get_option_bars_at_or_after_time(
                &self,
                _: &str,
                at: DateTime<Utc>,
                _: u32,
            ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
                Ok((vec![], at))
            }
            async fn get_available_expirations(
                &self,
                _: &str,
                _: NaiveDate,
            ) -> Result<Vec<NaiveDate>, RepositoryError> {
                Ok(vec![])
            }
            async fn get_available_strikes(
                &self,
                _: &str,
                _: NaiveDate,
                _: NaiveDate,
            ) -> Result<Vec<Strike>, RepositoryError> {
                Ok(vec![])
            }
        }

        #[derive(Clone)]
        struct OneLegTrade(OptionLeg);
        impl CompositeTrade for OneLegTrade {
            fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
                vec![(&self.0, LegPosition::Long)]
            }
        }

        let day = NaiveDate::from_ymd_opt(2025, 1, 27).unwrap();
        let entry = eastern_to_utc(day, chrono::NaiveTime::from_hms_opt(10, 0, 0).unwrap());
        let exit = eastern_to_utc(day, chrono::NaiveTime::from_hms_opt(11, 0, 0).unwrap());
        let trade = OneLegTrade(OptionLeg::new(
            "TEST".into(),
            Strike::new(Decimal::new(100, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 2, 21).unwrap(),
            CallPut::Call,
        ));
        let input = HedgePathInput {
            symbol: "TEST",
            entry_time: entry,
            exit_time: exit,
            entry_spot: 100.0,
            exit_spot: Some(100.0),
            entry_delta: Some(0.5),
            entry_gamma: Some(0.02),
            entry_iv: Some(0.30),
            exit_iv: Some(0.30),
            attribution_enabled: false,
        };
        let equity: Arc<dyn EquityDataRepository> = Arc::new(Spot {
            fail_at: entry + Duration::days(365),
        });
        let options: Arc<dyn OptionsDataRepository> = Arc::new(EmptyOptions);

        for (strategy, delta_computation) in [
            (
                HedgeStrategy::GammaDrift { threshold: 0.10 },
                DeltaComputation::EntryIV { _marker: () },
            ),
            (
                HedgeStrategy::GammaDollar { threshold: 10.0 },
                DeltaComputation::CurrentHV { window: 20 },
            ),
        ] {
            let config = HedgeConfig {
                strategy: strategy.clone(),
                delta_computation: delta_computation.clone(),
                ..HedgeConfig::default()
            };
            let err = HedgingEngine::simulate_hedge_path(
                &trade,
                &input,
                &config,
                Arc::clone(&options),
                Arc::clone(&equity),
            )
            .await
            .expect_err("gamma trigger must reject delta mode without gamma");
            assert!(
                err.to_string().to_lowercase().contains("gamma"),
                "{strategy:?} / {delta_computation:?}: {err}"
            );
        }
    }

    #[tokio::test]
    async fn rehedge_spot_storage_error_aborts_simulation() {
        use cs_domain::testing::{FaultInjectingEquityRepo, StubOptionsRepo};
        use cs_domain::{
            CallPut, DeltaComputation, LegPosition, OptionLeg, Strike, StructureKind,
            StructuredTrade, TradeDirection,
        };

        let day = NaiveDate::from_ymd_opt(2025, 1, 27).unwrap();
        let entry = eastern_to_utc(day, chrono::NaiveTime::from_hms_opt(10, 0, 0).unwrap());
        let bad_ts = eastern_to_utc(day, chrono::NaiveTime::from_hms_opt(11, 0, 0).unwrap());
        let exit = eastern_to_utc(day, chrono::NaiveTime::from_hms_opt(12, 0, 0).unwrap());
        let leg = |expiration| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::new(100, 0)).unwrap(),
                expiration,
                CallPut::Call,
            )
        };
        let short_exp = NaiveDate::from_ymd_opt(2025, 1, 31).unwrap();
        let long_exp = NaiveDate::from_ymd_opt(2025, 2, 14).unwrap();
        let trade = StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(short_exp), LegPosition::Short),
                (leg(long_exp), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let pricing = CompositePricing::from_legs(vec![
            (
                cs_pricing::LegPricing {
                    price: Decimal::new(200, 2),
                    iv: Some(0.30),
                    greeks: Some(cs_analytics::Greeks {
                        delta: 0.5,
                        gamma: 0.02,
                        theta: -0.05,
                        vega: 0.1,
                        rho: 0.0,
                    }),
                    expiration: short_exp,
                    source: cs_domain::PriceSource::Print,
                    conditions: Vec::new(),
                },
                LegPosition::Short,
            ),
            (
                cs_pricing::LegPricing {
                    price: Decimal::new(300, 2),
                    iv: Some(0.30),
                    greeks: Some(cs_analytics::Greeks {
                        delta: 0.5,
                        gamma: 0.01,
                        theta: -0.03,
                        vega: 0.2,
                        rho: 0.0,
                    }),
                    expiration: long_exp,
                    source: cs_domain::PriceSource::Print,
                    conditions: Vec::new(),
                },
                LegPosition::Long,
            ),
        ]);
        let config = HedgeConfig {
            strategy: HedgeStrategy::TimeBased {
                interval: Duration::hours(1),
            },
            delta_computation: DeltaComputation::GammaApproximation,
            ..HedgeConfig::default()
        };
        let equity: Arc<dyn EquityDataRepository> = Arc::new(
            FaultInjectingEquityRepo::new(Spot {
                fail_at: entry + Duration::days(365),
            })
            .fail_spot(move |_, t| {
                (t == bad_ts).then(|| RepositoryError::Storage("corrupt rehedge spot".into()))
            }),
        );
        let options: Arc<dyn OptionsDataRepository> =
            Arc::new(StubOptionsRepo::empty().with_at_or_after(|_, t, _| Ok((vec![], t))));

        let err = simulate_with_hedging_prepriced(
            &trade,
            &CompositePricer::default(),
            options,
            equity,
            entry,
            exit,
            Some(&config),
            EntryPricingContext {
                pricing,
                spot: 100.0,
                surface_time: None,
            },
        )
        .await
        .expect_err("Storage error on rehedge spot must return Err, not hedge_error");
        let msg = err.to_string();
        assert!(msg.contains("TEST"), "{msg}");
        assert!(msg.contains(&bad_ts.to_string()), "{msg}");
        assert!(msg.contains("corrupt rehedge spot"), "{msg}");
    }
}
