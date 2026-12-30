//! Current historical volatility delta provider
//!
//! Recomputes HV at each rehedge from recent underlying price history,
//! then uses that HV to compute delta via Black-Scholes.

use super::common::compute_position_delta_uniform_vol;
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use cs_domain::datetime::EASTERN;
use cs_domain::hedging::{DeltaProvider, HedgeError};
use cs_domain::repositories::EquityDataRepository;
use cs_domain::trade::CompositeTrade;
use cs_pricing::historical_volatility::{historical_volatility, HistoricalVolatilityError};
use std::sync::Arc;

/// Recompute HV at each rehedge from recent underlying prices
///
/// This provider tracks actual underlying volatility evolution by
/// recomputing HV from the price history at each rehedge point.
///
/// # Delta Convention
/// Returns per-share delta (e.g., 0.5 for ATM call, NOT 50)
pub struct CurrentHVProvider<T: CompositeTrade> {
    trade: T,
    equity_repo: Arc<dyn EquityDataRepository>,
    symbol: String,
    window: u32,
    risk_free_rate: f64,
    /// HV by ET date: it reads closes before the date, so it holds all day
    hv_for_date: Option<(NaiveDate, f64)>,
}

impl<T: CompositeTrade> CurrentHVProvider<T> {
    /// Create new provider
    ///
    /// # Arguments
    /// * `trade` - The composite trade to compute delta for
    /// * `equity_repo` - Repository for fetching equity price data
    /// * `symbol` - Underlying symbol
    /// * `window` - Lookback window in days for HV computation
    /// * `risk_free_rate` - Risk-free rate for Black-Scholes
    pub fn new(
        trade: T,
        equity_repo: Arc<dyn EquityDataRepository>,
        symbol: String,
        window: u32,
        risk_free_rate: f64,
    ) -> Self {
        Self {
            trade,
            equity_repo,
            symbol,
            window,
            risk_free_rate,
            hv_for_date: None,
        }
    }

    /// HV from the daily closes before `at_time`'s ET date
    async fn compute_hv(&mut self, at_time: DateTime<Utc>) -> Result<f64, HedgeError> {
        let date = at_time.with_timezone(&EASTERN).date_naive();
        if let Some((cached_date, hv)) = self.hv_for_date {
            if cached_date == date {
                return Ok(hv);
            }
        }
        let hv = historical_volatility(
            self.equity_repo.as_ref(),
            &self.symbol,
            at_time,
            self.window,
        )
        .await
        .map_err(|err| match err {
            HistoricalVolatilityError::Repository(rf) => HedgeError::Repository(rf),
            HistoricalVolatilityError::InsufficientData { .. } => {
                HedgeError::Unavailable(err.to_string())
            }
        })?;
        self.hv_for_date = Some((date, hv));
        Ok(hv)
    }
}

#[async_trait]
impl<T: CompositeTrade + Send + Sync> DeltaProvider for CurrentHVProvider<T> {
    async fn compute_delta(
        &mut self,
        spot: f64,
        timestamp: DateTime<Utc>,
    ) -> Result<f64, HedgeError> {
        // Compute current HV from recent price history
        let current_hv = self.compute_hv(timestamp).await?;

        // Compute delta using current HV via shared helper
        let position_delta = compute_position_delta_uniform_vol(
            &self.trade,
            spot,
            timestamp,
            current_hv,
            self.risk_free_rate,
        )
        .map_err(HedgeError::Unavailable)?;

        Ok(position_delta)
    }

    fn name(&self) -> &'static str {
        "current_hv"
    }
}
