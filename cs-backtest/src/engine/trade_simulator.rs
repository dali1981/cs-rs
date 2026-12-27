//! Trade Simulator - Encapsulated trade simulation workflow
//!
//! This module provides a simulation-based approach to trade execution that:
//! - Encapsulates common simulation parameters into a single struct
//! - Extracts common data preparation (chain, surface, spot) into one method
//! - Provides a generic run() method that returns raw simulation data
//!
//! The simulator is agnostic of business context (earnings events, hedging).
//! It returns raw simulation data that the caller enriches as needed.

use chrono::{DateTime, Utc};
use cs_domain::*;
use cs_position::{ExecutableTrade, ExecutionConfig, ExecutionError, SimulationOutput};
use cs_pricing::iv_surface_builder::build_iv_surface_minute_aligned;
use cs_pricing::TradePricer;
use cs_strategy::market_snapshot::PreparedData;

/// Why the market data for a trade could not be prepared
#[derive(Debug, thiserror::Error)]
pub enum PrepareError {
    #[error("{0}")]
    Repository(#[from] ReadFailure),
    #[error("no option chain at {time}: {detail}")]
    NoOptionChain { time: DateTime<Utc>, detail: String },
    #[error("no IV surface could be built from the chain at {time}")]
    NoSurface { time: DateTime<Utc> },
    #[error("no spot price at {time}: {detail}")]
    NoSpot { time: DateTime<Utc>, detail: String },
}

/// Raw simulation output before enrichment
///
/// Contains the pricing data and simulation metadata. The caller can:
/// - Construct a result with `T::to_result()` if they have an earnings event
/// - Use the raw data for rolling/non-earnings scenarios
/// - Apply hedging before or after result construction
pub struct RawSimulationOutput<P> {
    pub entry_pricing: P,
    pub exit_pricing: P,
    pub output: SimulationOutput,
}

/// Encapsulates all parameters needed for trade simulation
///
/// Instead of passing many arguments to every function, create a simulator once
/// and reuse it for the prepare/select/run workflow.
///
/// The simulator only needs the symbol and market data - it doesn't care about
/// business context (earnings events, hedging). The caller handles enrichment.
///
/// Strategy-specific parameters (option_type, wing_width, etc.) should be
/// captured in the selection closure.
pub struct TradeSimulator<'a> {
    pub options_repo: &'a dyn OptionsDataRepository,
    pub equity_repo: &'a dyn EquityDataRepository,
    pub symbol: &'a str,
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub config: &'a ExecutionConfig,
}

impl<'a> TradeSimulator<'a> {
    /// Create a new trade simulator
    pub fn new(
        options_repo: &'a dyn OptionsDataRepository,
        equity_repo: &'a dyn EquityDataRepository,
        symbol: &'a str,
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
        config: &'a ExecutionConfig,
    ) -> Self {
        Self {
            options_repo,
            equity_repo,
            symbol,
            entry_time,
            exit_time,
            config,
        }
    }

    /// Prepare market data for trade selection
    ///
    /// Fetches option chain, builds IV surface, and gets spot price.
    /// This is the common setup needed by all trade types.
    pub async fn prepare(&self) -> Result<PreparedData, PrepareError> {
        let entry_chain = match self
            .options_repo
            .get_option_bars_at_time(self.symbol, self.entry_time)
            .await
        {
            Ok(chain) => chain,
            Err(RepositoryError::NotFound(e)) => {
                return Err(PrepareError::NoOptionChain {
                    time: self.entry_time,
                    detail: e,
                });
            }
            Err(err) => {
                return Err(PrepareError::Repository(ReadFailure::new(
                    self.symbol,
                    self.entry_time,
                    err,
                )));
            }
        };

        let surface = build_iv_surface_minute_aligned(&entry_chain, self.equity_repo, self.symbol)
            .await?
            .ok_or(PrepareError::NoSurface {
                time: self.entry_time,
            })?;

        let spot = match self
            .equity_repo
            .get_spot_price(self.symbol, self.entry_time)
            .await
        {
            Ok(spot) => spot,
            Err(RepositoryError::NotFound(e)) => {
                return Err(PrepareError::NoSpot {
                    time: self.entry_time,
                    detail: e,
                });
            }
            Err(err) => {
                return Err(PrepareError::Repository(ReadFailure::new(
                    self.symbol,
                    self.entry_time,
                    err,
                )));
            }
        };

        Ok(PreparedData {
            spot,
            surface,
            entry_chain,
        })
    }

    /// Run simulation and return raw data
    ///
    /// Returns raw simulation output that can be enriched by the caller.
    /// This is the core simulation: price entry, validate, price exit.
    ///
    /// # Returns
    /// - `Ok(RawSimulationOutput)` - Entry/exit pricing and simulation metadata
    /// - `Err(ExecutionError)` - If simulation failed (data missing, validation failed, etc.)
    pub async fn run<T>(
        &self,
        trade: &T,
        pricer: &T::Pricer,
    ) -> Result<RawSimulationOutput<T::Pricing>, ExecutionError>
    where
        T: ExecutableTrade,
    {
        let symbol = trade.symbol().ok_or_else(|| {
            ExecutionError::InvalidSpread("trade has no legs (missing symbol)".into())
        })?;

        // 1. Get spot prices
        let entry_spot = self
            .equity_repo
            .get_spot_price(symbol, self.entry_time)
            .await
            .map_err(|e| ExecutionError::from_spot_error(symbol, self.entry_time, e))?;
        let exit_spot = self
            .equity_repo
            .get_spot_price(symbol, self.exit_time)
            .await
            .map_err(|e| ExecutionError::from_spot_error(symbol, self.exit_time, e))?;

        // 2. Get option chains
        let entry_chain = self
            .options_repo
            .get_option_bars_at_time(symbol, self.entry_time)
            .await
            .map_err(|e| ExecutionError::from_options_error(symbol, self.entry_time, e))?;
        let (exit_chain, exit_surface_time) = self
            .options_repo
            .get_option_bars_at_or_after_time(symbol, self.exit_time, 30)
            .await
            .map_err(|e| ExecutionError::from_options_error(symbol, self.exit_time, e))?;

        // 3. Build IV surfaces with per-option spot prices (minute-aligned)
        let entry_surface =
            build_iv_surface_minute_aligned(&entry_chain, self.equity_repo, symbol).await?;
        let entry_surface_time = entry_surface.as_ref().map(|s| s.as_of_time());

        let exit_surface =
            build_iv_surface_minute_aligned(&exit_chain, self.equity_repo, symbol).await?;

        // 4. Price at entry
        tracing::debug!(
            symbol = self.symbol,
            time = %self.entry_time,
            phase = "entry",
            "Pricing trade at entry"
        );
        let entry_pricing = pricer
            .price_with_surface(
                trade,
                &entry_chain,
                entry_spot.to_f64(),
                self.entry_time,
                entry_surface.as_ref(),
            )
            .map_err(|e| {
                tracing::warn!(
                    symbol = self.symbol,
                    time = %self.entry_time,
                    phase = "entry",
                    error = %e,
                    "Failed to price trade at entry"
                );
                e
            })?;

        // 5. Validate entry
        T::validate_entry(&entry_pricing, self.config)?;

        // 6. Price at exit
        tracing::debug!(
            symbol = self.symbol,
            time = %self.exit_time,
            phase = "exit",
            "Pricing trade at exit"
        );
        let exit_pricing = pricer
            .price_with_surface(
                trade,
                &exit_chain,
                exit_spot.to_f64(),
                self.exit_time,
                exit_surface.as_ref(),
            )
            .map_err(|e| {
                tracing::warn!(
                    symbol = self.symbol,
                    time = %self.exit_time,
                    phase = "exit",
                    error = %e,
                    "Failed to price trade at exit"
                );
                e
            })?;

        // 7. Return raw simulation output
        let output = SimulationOutput::new(
            self.entry_time,
            self.exit_time,
            entry_spot.to_f64(),
            exit_spot.to_f64(),
            entry_surface_time,
            exit_surface_time,
        );

        Ok(RawSimulationOutput {
            entry_pricing,
            exit_pricing,
            output,
        })
    }

    /// Helper to create a failed simulation output
    pub fn failed_output(&self) -> SimulationOutput {
        SimulationOutput::new(
            self.entry_time,
            self.exit_time,
            0.0,
            0.0,
            None,
            self.entry_time, // dummy
        )
    }
}
