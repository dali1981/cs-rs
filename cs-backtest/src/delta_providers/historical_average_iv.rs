//! Historical average IV delta provider
//!
//! Computes delta using averaged implied volatility over a lookback period.
//! Smooths out IV noise by averaging recent market IV values.

use super::common::{compute_position_delta_from_leg_vols, leg_key, live_legs};
use crate::iv_surface_builder::build_iv_surface;
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use cs_domain::hedging::DeltaProvider;
use cs_domain::repositories::{EquityDataRepository, OptionsDataRepository};
use cs_domain::trade::CompositeTrade;
use cs_domain::TradingCalendar;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::sync::Arc;

/// Use historical average IV over lookback period
///
/// For each leg, this provider samples IVs from the lookback window,
/// averages them, and uses that to compute delta. This smooths out
/// IV noise compared to using spot IV.
///
/// # Delta Convention
/// Returns per-share delta (e.g., 0.5 for ATM call, NOT 50)
pub struct HistoricalAverageIVProvider<T: CompositeTrade> {
    trade: T,
    options_repo: Arc<dyn OptionsDataRepository>,
    equity_repo: Arc<dyn EquityDataRepository>,
    symbol: String,
    lookback_days: u32,
    risk_free_rate: f64,
}

impl<T: CompositeTrade> HistoricalAverageIVProvider<T> {
    /// Create new provider
    ///
    /// # Arguments
    /// * `trade` - The composite trade to compute delta for
    /// * `options_repo` - Repository for fetching option chain data
    /// * `equity_repo` - Repository for fetching equity price data
    /// * `symbol` - Underlying symbol
    /// * `lookback_days` - Number of days to look back for IV averaging
    /// * `risk_free_rate` - Risk-free rate for Black-Scholes
    pub fn new(
        trade: T,
        options_repo: Arc<dyn OptionsDataRepository>,
        equity_repo: Arc<dyn EquityDataRepository>,
        symbol: String,
        lookback_days: u32,
        risk_free_rate: f64,
    ) -> Self {
        Self {
            trade,
            options_repo,
            equity_repo,
            symbol,
            lookback_days,
            risk_free_rate,
        }
    }

    /// Compute historical average IV for a specific leg over lookback window
    async fn compute_average_iv_for_leg(
        &self,
        strike: Decimal,
        expiration: NaiveDate,
        is_call: bool,
        current_date: NaiveDate,
    ) -> Result<f64, String> {
        // History ends the trading day before the check: the current date's
        // close is still in the future (RS-3.6)
        let end_date = TradingCalendar::previous_trading_day(current_date);
        let start_date = current_date - chrono::Duration::days(self.lookback_days as i64);

        let trading_days: Vec<NaiveDate> =
            TradingCalendar::trading_days_between(start_date, end_date).collect();

        if trading_days.is_empty() {
            return Err("No trading days in lookback window".to_string());
        }

        let mut ivs = Vec::new();

        // Sample IVs from historical days (limit to avoid performance issues)
        let sample_size = trading_days.len().min(10); // Sample at most 10 days
        let step = if trading_days.len() > sample_size {
            trading_days.len() / sample_size
        } else {
            1
        };

        for (idx, date) in trading_days.iter().enumerate() {
            if idx % step != 0 {
                continue; // Skip non-sampled days
            }

            // Get option chain for this historical day
            let chain = match self.options_repo.get_option_bars(&self.symbol, *date).await {
                Ok(bars) => bars,
                Err(_) => continue, // Skip days with missing data
            };

            // The day's option bars are its closes: price them at the
            // session close, against the spot then. The last equity bar of
            // the file was the 19:59 after-hours print, and a missing one
            // became a spot of 100.
            let close = TradingCalendar::trade_time(*date, TradingCalendar::session_close(*date));
            let spot = match self.equity_repo.get_spot_price(&self.symbol, close).await {
                Ok(spot) => spot.to_f64(),
                Err(_) => continue,
            };
            let pricing_time = close;
            let iv_surface = match build_iv_surface(&chain, spot, pricing_time, &self.symbol) {
                Some(surface) => surface,
                None => continue,
            };

            // Get IV for this specific leg
            if let Some(iv) = iv_surface.get_iv(strike, expiration, is_call) {
                ivs.push(iv);
            }
        }

        if ivs.is_empty() {
            return Err("Could not compute historical IV - no valid data points".to_string());
        }

        // Return average IV
        Ok(ivs.iter().sum::<f64>() / ivs.len() as f64)
    }
}

#[async_trait]
impl<T: CompositeTrade + Send + Sync> DeltaProvider for HistoricalAverageIVProvider<T> {
    async fn compute_delta(&mut self, spot: f64, timestamp: DateTime<Utc>) -> Result<f64, String> {
        let current_date = timestamp.date_naive();

        // Average IV per live leg. A leg without one is an error: the 30%
        // stand-in hedged with the wrong delta (RS-5.2), and on IB, whose
        // daily option bars are not implemented, it was every leg.
        let mut leg_ivs = HashMap::new();
        for leg in live_legs(&self.trade, timestamp) {
            let key = leg_key(leg);
            if !leg_ivs.contains_key(&key) {
                let avg_iv = self
                    .compute_average_iv_for_leg(key.0, key.1, key.2, current_date)
                    .await
                    .map_err(|e| format!("{} {} leg: {e}", leg.strike.value(), leg.expiration))?;
                leg_ivs.insert(key, avg_iv);
            }
        }

        Ok(compute_position_delta_from_leg_vols(
            &self.trade,
            spot,
            timestamp,
            &leg_ivs,
            self.risk_free_rate,
        ))
    }

    fn name(&self) -> &'static str {
        "historical_average_iv"
    }
}
