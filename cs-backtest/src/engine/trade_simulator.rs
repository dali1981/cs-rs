//! Trade Simulator - Market data preparation for trade execution
//!
//! Encapsulates common simulation data setup (entry chain, minute-aligned IV
//! surface, spot price) behind `TradeSimulator::prepare`.

use chrono::{DateTime, Utc};
use cs_domain::*;
use cs_position::ExecutionConfig;
use cs_pricing::iv_surface_builder::build_iv_surface_minute_aligned;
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

/// Encapsulates parameters needed to prepare market data for a trade.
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
}
