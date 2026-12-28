//! Snapshot volatility and Greeks valuation for daily P&L attribution.
//!
//! Resolves the configured [`VolatilitySource`] once up front into a concrete
//! [`SnapshotValuator`] so snapshot collection never depends on mutable entry
//! volatility state and never silently substitutes a default volatility.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use cs_analytics::PricingModel;
use cs_domain::{CompositeTrade, EquityDataRepository, OptionsDataRepository, VolatilitySource};
use cs_pricing::historical_volatility::historical_volatility;
use cs_pricing::iv_surface_builder::build_iv_surface_minute_aligned;

use super::greeks_computer::{GreeksComputer, SnapshotGreeks};

/// Resolved valuation strategy for daily attribution snapshots.
pub enum SnapshotValuator {
    /// Fixed volatility resolved at entry (`EntryIV` or `EntryHV`).
    FixedVol { volatility: f64 },
    /// Per-snapshot IV surface valuation (`CurrentMarketIV`).
    CurrentMarketIV {
        options_repo: Arc<dyn OptionsDataRepository>,
        equity_repo: Arc<dyn EquityDataRepository>,
        symbol: String,
        pricing_model: PricingModel,
    },
    /// Per-snapshot realized historical volatility (`CurrentHV`).
    CurrentHV {
        equity_repo: Arc<dyn EquityDataRepository>,
        symbol: String,
        window: u32,
    },
}

impl SnapshotValuator {
    /// Resolve `vol_source` once before collecting daily snapshots.
    ///
    /// - `EntryIV` requires a finite, strictly positive `entry_iv`.
    /// - `EntryHV { window }` computes close-to-close HV at `entry_time`.
    /// - `CurrentMarketIV` and `CurrentHV` evaluate per snapshot timestamp.
    /// - `HistoricalAverageIV` is rejected as unsupported.
    pub async fn resolve(
        vol_source: &VolatilitySource,
        entry_iv: Option<f64>,
        entry_time: DateTime<Utc>,
        options_repo: Arc<dyn OptionsDataRepository>,
        equity_repo: Arc<dyn EquityDataRepository>,
        symbol: String,
        pricing_model: PricingModel,
    ) -> Result<Self, String> {
        match vol_source {
            VolatilitySource::EntryIV => {
                let volatility = entry_iv
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .ok_or_else(|| {
                        format!("{symbol}: EntryIV attribution unavailable (missing or invalid entry IV)")
                    })?;
                Ok(Self::FixedVol { volatility })
            }
            VolatilitySource::EntryHV { window } => {
                if *window < 2 {
                    return Err(format!(
                        "{symbol}: EntryHV attribution requires hv_window >= 2 (got {window})"
                    ));
                }
                let volatility =
                    historical_volatility(equity_repo.as_ref(), &symbol, entry_time, *window)
                        .await
                        .map_err(|e| format!("{symbol}: EntryHV attribution unavailable: {e}"))?;
                if !volatility.is_finite() || volatility <= 0.0 {
                    return Err(format!(
                        "{symbol}: EntryHV attribution produced invalid volatility ({volatility})"
                    ));
                }
                Ok(Self::FixedVol { volatility })
            }
            VolatilitySource::CurrentMarketIV => Ok(Self::CurrentMarketIV {
                options_repo,
                equity_repo,
                symbol,
                pricing_model,
            }),
            VolatilitySource::CurrentHV { window } => {
                if *window < 2 {
                    return Err(format!(
                        "{symbol}: CurrentHV attribution requires hv_window >= 2 (got {window})"
                    ));
                }
                Ok(Self::CurrentHV {
                    equity_repo,
                    symbol,
                    window: *window,
                })
            }
            VolatilitySource::HistoricalAverageIV { lookback_days } => Err(format!(
                "{symbol}: HistoricalAverageIV is not supported for attribution (lookback: {lookback_days})"
            )),
        }
    }

    /// Evaluate position IV and Greeks at `timestamp` in a single pass with no
    /// fallback volatility.
    pub async fn evaluate<T: CompositeTrade>(
        &self,
        trade: &T,
        spot: f64,
        timestamp: DateTime<Utc>,
        contract_multiplier: i32,
        risk_free_rate: f64,
    ) -> Result<SnapshotGreeks, String> {
        let computer = GreeksComputer::new(trade, contract_multiplier, risk_free_rate);

        match self {
            Self::FixedVol { volatility } => {
                let greeks = computer
                    .compute_with_flat_vol(spot, *volatility, timestamp)
                    .ok_or_else(|| "Failed to compute Black-Scholes Greeks".to_string())?;
                Ok(SnapshotGreeks {
                    iv: *volatility,
                    greeks,
                })
            }
            Self::CurrentMarketIV {
                options_repo,
                equity_repo,
                symbol,
                pricing_model,
            } => {
                let chain = options_repo
                    .get_option_bars_at_time(symbol, timestamp)
                    .await
                    .map_err(|e| e.to_string())?;
                let surface = build_iv_surface_minute_aligned(&chain, equity_repo.as_ref(), symbol)
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or("Failed to build IV surface")?;
                let provider = pricing_model.to_provider();
                computer
                    .evaluate_with_surface(spot, &surface, provider.as_ref(), timestamp)
                    .ok_or_else(|| {
                        "Missing surface IV or invalid Black-Scholes inputs for one or more live legs"
                            .to_string()
                    })
            }
            Self::CurrentHV {
                equity_repo,
                symbol,
                window,
            } => {
                let hv = historical_volatility(equity_repo.as_ref(), symbol, timestamp, *window)
                    .await
                    .map_err(|e| e.to_string())?;
                let greeks = computer
                    .compute_with_flat_vol(spot, hv, timestamp)
                    .ok_or_else(|| "Failed to compute Black-Scholes Greeks from HV".to_string())?;
                Ok(SnapshotGreeks { iv: hv, greeks })
            }
        }
    }
}
