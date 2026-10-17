use chrono::{DateTime, NaiveDate, Utc};
use finq_core::OptionType;
use polars::prelude::*;
use rust_decimal::Decimal;
use tracing::{debug, warn};

use crate::execution::TradePricer;
use cs_analytics::{
    bs_greeks, bs_implied_volatility, bs_price, BSConfig, Greeks, IVPoint, IVSurface,
    PricingIVProvider, PricingModel,
};
use cs_domain::{
    CalendarSpread, DensityFill, FillPolicy, MarketTime, PriceSource, Strike, TradingDate,
    TradingTimestamp,
};

/// Error type for pricing operations
#[derive(Debug, thiserror::Error)]
pub enum PricingError {
    #[error("No option data available for {symbol} on {date}")]
    NoData { symbol: String, date: String },
    #[error("Missing column: {0}")]
    MissingColumn(String),
    #[error("Polars error: {0}")]
    Polars(String),
    #[error("No price found for contract {0}")]
    NoPriceFound(String),
    #[error("Invalid IV: {0}")]
    InvalidIV(String),
    #[error("Non-finite price: {0}")]
    InvalidPrice(String),
    #[error("Option expired: expiration {expiration} is before pricing time {pricing_time}. TTM = {ttm:.6} years")]
    OptionExpired {
        expiration: NaiveDate,
        pricing_time: DateTime<Utc>,
        ttm: f64,
    },
}

/// A price as a `Decimal`; NaN or infinity is an error, not a price of 0.00 (RS-0.16)
fn price_to_decimal(price: f64, what: &str) -> Result<Decimal, PricingError> {
    Decimal::try_from(price).map_err(|_| PricingError::InvalidPrice(format!("{what}: {price}")))
}

/// The contract and moment a leg is priced at
struct PricingPoint<'a> {
    symbol: &'a str,
    strike: f64,
    expiration: NaiveDate,
    option_type: OptionType,
    spot: f64,
    ttm: f64,
    time: DateTime<Utc>,
}

/// Pricing result for a single option leg
#[derive(Debug, Clone)]
pub struct LegPricing {
    pub price: Decimal,
    pub iv: Option<f64>,
    pub greeks: Option<Greeks>,
    pub expiration: NaiveDate, // Needed for calendar detection in composite pricing
    pub source: PriceSource,
}

/// Pricing result for a calendar spread
#[derive(Debug, Clone)]
pub struct SpreadPricing {
    pub short_leg: LegPricing,
    pub long_leg: LegPricing,
    pub net_cost: Decimal, // Long - Short (for calendar spread)
}

/// Service for pricing options using Black-Scholes
pub struct SpreadPricer {
    bs_config: BSConfig,
    market_close: MarketTime,
    pricing_model: PricingModel,
    fill_policy: FillPolicy,
}

impl SpreadPricer {
    pub fn new() -> Self {
        Self {
            bs_config: BSConfig::default(),
            market_close: MarketTime::new(16, 0), // Default 4 PM
            pricing_model: PricingModel::default(), // Sticky moneyness
            fill_policy: FillPolicy::default(),
        }
    }

    pub fn with_market_close(mut self, market_close: MarketTime) -> Self {
        self.market_close = market_close;
        self
    }

    /// Set the pricing IV interpolation model
    ///
    /// - `StickyStrike`: IV indexed by absolute strike K (default)
    /// - `StickyMoneyness`: IV indexed by K/S (floats with spot)
    /// - `StickyDelta`: IV indexed by delta (iterative, most accurate floating smile)
    pub fn with_pricing_model(mut self, pricing_model: PricingModel) -> Self {
        self.pricing_model = pricing_model;
        self
    }

    /// How a leg takes its price from the chain (default: the legacy rule)
    pub fn with_fill_policy(mut self, fill_policy: FillPolicy) -> Self {
        self.fill_policy = fill_policy;
        self
    }

    pub fn fill_policy(&self) -> FillPolicy {
        self.fill_policy
    }

    /// Get the current pricing model
    pub fn pricing_model(&self) -> PricingModel {
        self.pricing_model
    }

    /// Get the configured risk-free rate
    pub fn risk_free_rate(&self) -> f64 {
        self.bs_config.risk_free_rate
    }

    /// Price a calendar spread using option chain data
    pub fn price_spread(
        &self,
        spread: &CalendarSpread,
        chain_df: &DataFrame,
        spot_price: f64,
        pricing_time: DateTime<Utc>,
    ) -> Result<SpreadPricing, PricingError> {
        // Build IV surface for fallback interpolation
        let iv_surface = self.build_iv_surface(chain_df, spot_price, pricing_time, spread.symbol());

        self.price_spread_with_surface(
            spread,
            chain_df,
            spot_price,
            pricing_time,
            iv_surface.as_ref(),
        )
    }

    /// Price a calendar spread using a pre-built IV surface
    ///
    /// Use this when you have a minute-aligned IV surface built with per-option spot prices.
    pub fn price_spread_with_surface(
        &self,
        spread: &CalendarSpread,
        chain_df: &DataFrame,
        spot_price: f64,
        pricing_time: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<SpreadPricing, PricingError> {
        // Create pricing provider based on configured pricing model
        let pricing_provider = self
            .pricing_model
            .to_provider_with_rate(self.bs_config.risk_free_rate);

        let short_pricing = self.price_leg(
            spread.symbol(),
            &spread.short_leg.strike,
            spread.short_leg.expiration,
            spread.short_leg.option_type,
            chain_df,
            spot_price,
            pricing_time,
            iv_surface,
            pricing_provider.as_ref(),
        )?;

        let long_pricing = self.price_leg(
            spread.symbol(),
            &spread.long_leg.strike,
            spread.long_leg.expiration,
            spread.long_leg.option_type,
            chain_df,
            spot_price,
            pricing_time,
            iv_surface,
            pricing_provider.as_ref(),
        )?;

        // Calendar spread: pay (long - short)
        let net_cost = long_pricing.price - short_pricing.price;

        Ok(SpreadPricing {
            short_leg: short_pricing,
            long_leg: long_pricing,
            net_cost,
        })
    }

    /// Price a single option leg (public for use by iron butterfly pricer)
    pub fn price_leg(
        &self,
        symbol: &str,
        strike: &Strike,
        expiration: NaiveDate,
        option_type: OptionType,
        chain_df: &DataFrame,
        spot_price: f64,
        pricing_time: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        pricing_provider: &dyn PricingIVProvider,
    ) -> Result<LegPricing, PricingError> {
        // CRITICAL: Validate option has not expired BEFORE any pricing
        let ttm = self.validate_not_expired(expiration, pricing_time)?;

        // Filter to matching strike, expiration, and option type
        let expiration_polars = TradingDate::from_naive_date(expiration).to_polars_date();
        let strike_f64: f64 = (*strike).into();

        let opt_type_str = match option_type {
            OptionType::Call => "call",
            OptionType::Put => "put",
        };
        let point = PricingPoint {
            symbol,
            strike: strike_f64,
            expiration,
            option_type,
            spot: spot_price,
            ttm,
            time: pricing_time,
        };

        if let FillPolicy::Density(fill) = self.fill_policy {
            return self.price_leg_by_density(
                &fill,
                &point,
                chain_df,
                iv_surface,
                pricing_provider,
            );
        }

        let filtered = chain_df
            .clone()
            .lazy()
            .filter(
                col("strike")
                    .eq(lit(strike_f64))
                    .and(col("expiration").eq(lit(expiration_polars)))
                    .and(col("option_type").eq(lit(opt_type_str))),
            )
            .collect()
            .map_err(|e| PricingError::Polars(e.to_string()))?;

        if filtered.is_empty() {
            // No market data for this option type
            // First try put-call parity if the opposite type has market data
            if let Some(parity_result) = self.try_put_call_parity(
                strike_f64,
                expiration,
                option_type,
                chain_df,
                spot_price,
                ttm,
            ) {
                return Ok(parity_result);
            }

            // Fall back to IV surface interpolation
            let estimated_iv = iv_surface
                .and_then(|surface| {
                    let result = pricing_provider.get_iv(
                        surface,
                        strike.value(),
                        expiration,
                        option_type == OptionType::Call,
                    );

                    if result.is_none() {
                        // Log surface diagnostics for debugging
                        let opt_type_str = if option_type == OptionType::Call { "call" } else { "put" };
                        let matching_type: Vec<_> = surface.points()
                            .iter()
                            .filter(|p| p.is_call == (option_type == OptionType::Call))
                            .collect();

                        // Log all points in surface for diagnosis
                        let all_points: Vec<String> = surface.points()
                            .iter()
                            .map(|p| format!(
                                "{} K={} exp={} iv={:.2}",
                                if p.is_call { "C" } else { "P" },
                                p.strike,
                                p.expiration,
                                p.iv
                            ))
                            .collect();

                        warn!(
                            symbol = symbol,
                            surface_points = surface.points().len(),
                            matching_type_points = matching_type.len(),
                            option_type = opt_type_str,
                            target_strike = strike_f64,
                            target_expiration = %expiration,
                            pricing_time = %pricing_time,
                            all_points = ?all_points,
                            "IV surface interpolation failed"
                        );

                        if !matching_type.is_empty() {
                            let strikes: Vec<f64> = matching_type.iter()
                                .map(|p| p.strike.try_into().unwrap_or(0.0))
                                .collect();
                            let exps: Vec<String> = matching_type.iter()
                                .map(|p| p.expiration.to_string())
                                .collect();
                            warn!(
                                available_strikes = ?strikes,
                                available_expirations = ?exps,
                                "Available surface data for option type"
                            );
                        }
                    }

                    result
                })
                .ok_or_else(|| PricingError::InvalidIV(format!(
                    "Cannot determine IV for {} strike {}, expiration {} - no market data, put-call parity failed, and interpolation failed",
                    if option_type == OptionType::Call { "call" } else { "put" },
                    strike_f64,
                    expiration
                )))?;

            return Ok(self.leg_from_surface_iv(&point, estimated_iv)?);
        }

        // Use mid price from market data
        let close_col = filtered
            .column("close")
            .map_err(|_| PricingError::MissingColumn("close".to_string()))?
            .f64()
            .map_err(|e| PricingError::Polars(e.to_string()))?;

        let market_price = close_col.get(0).ok_or_else(|| {
            PricingError::NoPriceFound(format!("{} {} {}", strike_f64, expiration, opt_type_str))
        })?;

        self.leg_from_print(&point, market_price, PriceSource::Print)
    }

    /// The density policy: a print that is fresh for the chain's density is the price; else
    /// the surface; else the stale print; else parity; else an error (RS-0.12, pricing study).
    fn price_leg_by_density(
        &self,
        fill: &DensityFill,
        p: &PricingPoint,
        chain_df: &DataFrame,
        iv_surface: Option<&IVSurface>,
        provider: &dyn PricingIVProvider,
    ) -> Result<LegPricing, PricingError> {
        const NANOS_PER_MINUTE: i64 = 60 * 1_000_000_000;
        let now = TradingTimestamp::from_datetime_utc(p.time).to_nanos();
        let closed = chain_df
            .column("closed_ns")
            .map_err(|_| PricingError::MissingColumn("closed_ns".to_string()))?
            .i64()
            .map_err(|e| PricingError::Polars(e.to_string()))?;

        // Chain density: contracts with a print in the last `density_window` minutes
        let density_window = i64::from(fill.density_window_minutes) * NANOS_PER_MINUTE;
        let density = closed
            .into_iter()
            .flatten()
            .filter(|c| *c <= now && now - *c <= density_window)
            .count();

        // The contract's latest print and its age
        let is_call = p.option_type == OptionType::Call;
        let expiration_polars = TradingDate::from_naive_date(p.expiration).to_polars_date();
        let rows = chain_df
            .clone()
            .lazy()
            .filter(
                col("strike")
                    .eq(lit(p.strike))
                    .and(col("expiration").eq(lit(expiration_polars)))
                    .and(col("option_type").eq(lit(if is_call { "call" } else { "put" }))),
            )
            .collect()
            .map_err(|e| PricingError::Polars(e.to_string()))?;
        let print = if rows.is_empty() {
            None
        } else {
            let closes = rows
                .column("close")
                .map_err(|_| PricingError::MissingColumn("close".to_string()))?
                .f64()
                .map_err(|e| PricingError::Polars(e.to_string()))?;
            let times = rows
                .column("closed_ns")
                .map_err(|_| PricingError::MissingColumn("closed_ns".to_string()))?
                .i64()
                .map_err(|e| PricingError::Polars(e.to_string()))?;
            (0..rows.height())
                .filter_map(|i| Some((times.get(i)?, closes.get(i).filter(|c| *c > 0.0)?)))
                .max_by_key(|(t, _)| *t)
                .map(|(t, c)| (c, now - t))
        };

        let max_age = i64::from(fill.max_print_age_minutes(density)) * NANOS_PER_MINUTE;
        if let Some((price, age)) = print {
            if age <= max_age {
                return self.leg_from_print(p, price, PriceSource::Print);
            }
        }

        let strike_dec = Strike::new(
            rust_decimal::Decimal::try_from(p.strike)
                .map_err(|_| PricingError::InvalidIV(format!("strike {}", p.strike)))?,
        )
        .map_err(|_| PricingError::InvalidIV(format!("strike {}", p.strike)))?;
        if let Some(iv) =
            iv_surface.and_then(|s| provider.get_iv(s, strike_dec.value(), p.expiration, is_call))
        {
            return self.leg_from_surface_iv(p, iv);
        }
        if let Some((price, _)) = print {
            return self.leg_from_print(p, price, PriceSource::StalePrint);
        }
        self.try_put_call_parity(
            p.strike,
            p.expiration,
            p.option_type,
            chain_df,
            p.spot,
            p.ttm,
        )
        .ok_or_else(|| {
            PricingError::InvalidIV(format!(
                "Cannot price {} strike {} expiration {}: no print, no surface point, no parity",
                if is_call { "call" } else { "put" },
                p.strike,
                p.expiration
            ))
        })
    }

    /// The leg priced by Black-Scholes at `iv` read off the surface
    fn leg_from_surface_iv(&self, p: &PricingPoint, iv: f64) -> Result<LegPricing, PricingError> {
        let is_call = p.option_type == OptionType::Call;
        let r = self.bs_config.risk_free_rate;
        let price = bs_price(p.spot, p.strike, p.ttm, iv, is_call, r);
        let greeks = bs_greeks(p.spot, p.strike, p.ttm, iv, is_call, r);
        Ok(LegPricing {
            price: price_to_decimal(price, "estimated price")?,
            iv: Some(iv),
            greeks: Some(greeks),
            expiration: p.expiration,
            source: PriceSource::Surface,
        })
    }

    /// The leg priced at a traded `market_price`, with the IV and Greeks it implies
    fn leg_from_print(
        &self,
        p: &PricingPoint,
        market_price: f64,
        source: PriceSource,
    ) -> Result<LegPricing, PricingError> {
        let (spot_price, strike_f64, ttm, expiration) = (p.spot, p.strike, p.ttm, p.expiration);
        let is_call = p.option_type == OptionType::Call;
        let iv = bs_implied_volatility(
            market_price,
            spot_price,
            strike_f64,
            ttm,
            is_call,
            &self.bs_config,
        );

        // Always compute Greeks - use actual IV if available, otherwise estimate
        let vol_for_greeks = iv.unwrap_or_else(|| {
            // Fallback: estimate IV from ATM approximation
            // For ATM options: IV ≈ price / (0.4 × spot × √ttm)
            // Or use a reasonable default of 30% annualized
            let atm_estimate = if ttm > 0.0 && spot_price > 0.0 {
                (market_price / (0.4 * spot_price * ttm.sqrt())).clamp(0.10, 2.0)
            } else {
                0.30 // Default 30% IV
            };
            debug!(
                symbol = p.symbol,
                strike = strike_f64,
                expiration = %expiration,
                option_type = if is_call { "call" } else { "put" },
                market_price = market_price,
                spot = spot_price,
                pricing_time = %p.time,
                ttm = ttm,
                iv_estimate = atm_estimate,
                "Using estimated IV for Greeks (market IV computation failed)"
            );
            atm_estimate
        });

        let greeks = bs_greeks(
            spot_price,
            strike_f64,
            ttm,
            vol_for_greeks,
            is_call,
            self.bs_config.risk_free_rate,
        );

        Ok(LegPricing {
            price: price_to_decimal(market_price, "market price")?,
            iv,                   // Keep original IV (may be None)
            greeks: Some(greeks), // Always provide Greeks
            expiration,
            source,
        })
    }

    /// Try to derive option price using put-call parity when market data is missing.
    ///
    /// Put-call parity: C - P = S - K × e^(-rT)
    /// - If we need call price but have put: C = P + S - K × e^(-rT)
    /// - If we need put price but have call: P = C - S + K × e^(-rT)
    fn try_put_call_parity(
        &self,
        strike: f64,
        expiration: NaiveDate,
        needed_type: OptionType,
        chain_df: &DataFrame,
        spot_price: f64,
        ttm: f64,
    ) -> Option<LegPricing> {
        // Look for the opposite option type at the same strike/expiration
        let opposite_type = match needed_type {
            OptionType::Call => "put",
            OptionType::Put => "call",
        };

        let expiration_polars = TradingDate::from_naive_date(expiration).to_polars_date();

        let filtered = chain_df
            .clone()
            .lazy()
            .filter(
                col("strike")
                    .eq(lit(strike))
                    .and(col("expiration").eq(lit(expiration_polars)))
                    .and(col("option_type").eq(lit(opposite_type))),
            )
            .collect()
            .ok()?;

        if filtered.is_empty() {
            return None;
        }

        // Get the opposite option's market price
        let opposite_price = filtered.column("close").ok()?.f64().ok()?.get(0)?;

        if opposite_price <= 0.0 {
            return None;
        }

        // Calculate discount factor
        let discount = (-self.bs_config.risk_free_rate * ttm).exp();
        let pv_strike = strike * discount;

        // Apply put-call parity
        let derived_price = match needed_type {
            OptionType::Call => {
                // C = P + S - K × e^(-rT)
                opposite_price + spot_price - pv_strike
            }
            OptionType::Put => {
                // P = C - S + K × e^(-rT)
                opposite_price - spot_price + pv_strike
            }
        };

        // Price must be non-negative
        if derived_price <= 0.0 {
            return None;
        }

        // Compute IV from the derived price
        let iv = bs_implied_volatility(
            derived_price,
            spot_price,
            strike,
            ttm,
            needed_type == OptionType::Call,
            &self.bs_config,
        );

        // Compute greeks if we have valid IV
        let greeks = iv.map(|vol| {
            bs_greeks(
                spot_price,
                strike,
                ttm,
                vol,
                needed_type == OptionType::Call,
                self.bs_config.risk_free_rate,
            )
        });

        Some(LegPricing {
            price: price_to_decimal(derived_price, "parity price").ok()?, // None: no parity price
            iv,
            greeks,
            expiration,
            source: PriceSource::Parity,
        })
    }

    /// Validate that an option has not expired
    ///
    /// # Errors
    /// Returns `PricingError::OptionExpired` if the option has expired
    /// (time to expiry is negative or zero)
    fn validate_not_expired(
        &self,
        expiration: NaiveDate,
        pricing_time: DateTime<Utc>,
    ) -> Result<f64, PricingError> {
        let ttm = self.calculate_ttm(pricing_time, expiration);

        if ttm <= 0.0 {
            tracing::error!(
                expiration = %expiration,
                pricing_time = %pricing_time,
                ttm = ttm,
                "FATAL: Attempted to price expired option. This indicates a bug in expiration selection."
            );
            return Err(PricingError::OptionExpired {
                expiration,
                pricing_time,
                ttm,
            });
        }

        Ok(ttm)
    }

    fn calculate_ttm(&self, from: DateTime<Utc>, to_date: NaiveDate) -> f64 {
        let from_ts = TradingTimestamp::from_datetime_utc(from);
        let to_date_trading = TradingDate::from_naive_date(to_date);
        from_ts.time_to_expiry(&to_date_trading, &self.market_close)
    }

    /// Build an IV surface from option chain data for interpolation
    ///
    /// This method is public so callers can pre-build the surface and pass it
    /// to strategies that need delta-space analysis.
    pub fn build_iv_surface(
        &self,
        chain_df: &DataFrame,
        spot_price: f64,
        pricing_time: DateTime<Utc>,
        symbol: &str,
    ) -> Option<IVSurface> {
        // Extract columns we need
        let strikes = chain_df.column("strike").ok()?.f64().ok()?;
        let expirations = chain_df.column("expiration").ok()?.date().ok()?;
        let closes = chain_df.column("close").ok()?.f64().ok()?;
        let option_types = chain_df.column("option_type").ok()?.str().ok()?;

        let spot_decimal = Decimal::try_from(spot_price).ok()?;
        let mut points = Vec::new();

        for i in 0..chain_df.height() {
            // Extract row data, skip if any value is missing
            let (strike_f64, exp_days, close, opt_type) = match (
                strikes.get(i),
                expirations.get(i),
                closes.get(i),
                option_types.get(i),
            ) {
                (Some(s), Some(e), Some(c), Some(t)) => (s, e, c, t),
                _ => continue,
            };

            // Skip invalid data
            if close <= 0.0 || strike_f64 <= 0.0 {
                continue;
            }

            // Convert expiration from Polars date (days since epoch) to NaiveDate
            let expiration = TradingDate::from_polars_date(exp_days).to_naive_date();
            let is_call = opt_type == "call";

            // Calculate time to maturity
            let ttm = self.calculate_ttm(pricing_time, expiration);
            if ttm <= 0.0 {
                continue; // Skip expired options
            }

            // Calculate IV from market price
            let iv = match bs_implied_volatility(
                close,
                spot_price,
                strike_f64,
                ttm,
                is_call,
                &self.bs_config,
            ) {
                Some(v) => v,
                None => continue,
            };

            // Skip unreasonable IVs
            if iv < 0.01 || iv > 5.0 {
                continue;
            }

            let strike_decimal = match Decimal::try_from(strike_f64) {
                Ok(d) => d,
                Err(_) => continue,
            };

            points.push(IVPoint {
                strike: strike_decimal,
                expiration,
                iv,
                timestamp: pricing_time,
                underlying_price: spot_decimal,
                is_call,
                contract_ticker: format!(
                    "{}{}{}{}",
                    symbol,
                    expiration.format("%y%m%d"),
                    if is_call { "C" } else { "P" },
                    strike_f64 as i64
                ),
            });
        }

        if points.is_empty() {
            return None;
        }

        Some(IVSurface::new(
            points,
            symbol.to_string(),
            pricing_time,
            spot_decimal,
        ))
    }
}

impl Default for SpreadPricer {
    fn default() -> Self {
        Self::new()
    }
}

impl TradePricer for SpreadPricer {
    type Trade = CalendarSpread;
    type Pricing = SpreadPricing;

    fn price_with_surface(
        &self,
        trade: &CalendarSpread,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<SpreadPricing, PricingError> {
        let chain_df = crate::option_bar_adapter::to_dataframe(chain);
        self.price_spread_with_surface(trade, &chain_df, spot, timestamp, iv_surface)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn non_finite_price_is_an_error() {
        assert!(price_to_decimal(f64::NAN, "x").is_err());
        assert!(price_to_decimal(f64::INFINITY, "x").is_err());
        assert_eq!(price_to_decimal(1.5, "x").unwrap(), Decimal::new(15, 1));
    }

    #[test]
    fn test_spread_pricer_default_pricing_model() {
        let pricer = SpreadPricer::new();
        assert_eq!(pricer.pricing_model(), PricingModel::StickyMoneyness);
    }

    #[test]
    fn test_spread_pricer_with_pricing_model() {
        let pricer = SpreadPricer::new().with_pricing_model(PricingModel::StickyDelta);
        assert_eq!(pricer.pricing_model(), PricingModel::StickyDelta);

        let pricer = SpreadPricer::new().with_pricing_model(PricingModel::StickyMoneyness);
        assert_eq!(pricer.pricing_model(), PricingModel::StickyMoneyness);
    }

    #[test]
    fn test_spread_pricer_builder_chain() {
        let pricer = SpreadPricer::new()
            .with_market_close(MarketTime::new(15, 45))
            .with_pricing_model(PricingModel::StickyDelta);

        assert_eq!(pricer.pricing_model(), PricingModel::StickyDelta);
    }

    #[test]
    fn test_spread_pricer_calculate_ttm() {
        let pricer = SpreadPricer::new();

        let from = NaiveDate::from_ymd_opt(2025, 1, 1)
            .unwrap()
            .and_hms_opt(9, 30, 0)
            .unwrap()
            .and_utc();
        let to = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();

        let ttm = pricer.calculate_ttm(from, to);

        // Should be approximately 14 days / 365.25 ≈ 0.038
        assert!(ttm > 0.03 && ttm < 0.05);
    }

    #[test]
    fn test_spread_pricer_ttm_at_expiration() {
        let pricer = SpreadPricer::new();

        let date = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        let from = date.and_hms_opt(16, 0, 0).unwrap().and_utc();

        let ttm = pricer.calculate_ttm(from, date);

        // At market close (16:00), there's still a small positive TTM
        // This represents the time until end of trading day
        assert!(ttm > 0.0, "TTM should be positive at market close");
        assert!(
            ttm < 0.001,
            "TTM should be very small at market close (< 0.001 years ≈ 8.76 hours)"
        );
    }

    #[test]
    fn test_validate_not_expired_errors_on_expired_option() {
        let pricer = SpreadPricer::new();
        let expiration = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        let pricing_time = NaiveDate::from_ymd_opt(2025, 1, 20)
            .unwrap()
            .and_hms_opt(14, 30, 0)
            .unwrap()
            .and_utc();

        // Expiration is 5 days BEFORE pricing time
        let result = pricer.validate_not_expired(expiration, pricing_time);

        assert!(result.is_err());
        match result.unwrap_err() {
            PricingError::OptionExpired { ttm, .. } => {
                assert!(ttm < 0.0, "TTM should be negative for expired option");
            }
            _ => panic!("Expected OptionExpired error"),
        }
    }

    #[test]
    fn test_validate_not_expired_passes_for_valid_option() {
        let pricer = SpreadPricer::new();
        let expiration = NaiveDate::from_ymd_opt(2025, 1, 20).unwrap();
        let pricing_time = NaiveDate::from_ymd_opt(2025, 1, 15)
            .unwrap()
            .and_hms_opt(14, 30, 0)
            .unwrap()
            .and_utc();

        // Expiration is 5 days AFTER pricing time
        let result = pricer.validate_not_expired(expiration, pricing_time);

        assert!(
            result.is_ok(),
            "Expected validation to pass for valid option"
        );
        let ttm = result.unwrap();
        assert!(ttm > 0.0, "TTM should be positive for valid option");
    }

    #[test]
    fn test_validate_not_expired_errors_after_expiration() {
        let pricer = SpreadPricer::new();
        let expiration = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        // Price the day after expiration
        let pricing_time = NaiveDate::from_ymd_opt(2025, 1, 16)
            .unwrap()
            .and_hms_opt(9, 30, 0)
            .unwrap()
            .and_utc();

        // Pricing after expiration should error
        let result = pricer.validate_not_expired(expiration, pricing_time);

        assert!(
            result.is_err(),
            "Expected validation to fail after expiration"
        );
        match result.unwrap_err() {
            PricingError::OptionExpired { ttm, .. } => {
                assert!(ttm < 0.0, "TTM should be negative for expired option");
            }
            _ => panic!("Expected OptionExpired error"),
        }
    }

    #[test]
    fn test_validate_not_expired_passes_at_market_close() {
        let pricer = SpreadPricer::new();
        let date = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        let pricing_time = date.and_hms_opt(16, 0, 0).unwrap().and_utc();

        // Pricing at market close should still be valid (TTM is still slightly positive)
        let result = pricer.validate_not_expired(date, pricing_time);

        assert!(
            result.is_ok(),
            "Expected validation to pass at market close"
        );
        let ttm = result.unwrap();
        assert!(ttm > 0.0, "TTM should be positive at market close");
    }

    // ---- fill policy: density ------------------------------------------------

    use crate::iv_surface_builder::build_iv_surface_with_spots;
    use crate::option_bar_adapter::to_dataframe;
    use cs_domain::{CallPut, OptionBar};

    fn pricing_time() -> DateTime<Utc> {
        use chrono::TimeZone;
        Utc.with_ymd_and_hms(2025, 3, 3, 17, 0, 0).unwrap() // 12:00 ET
    }

    fn call_bar(strike: f64, minutes_before_close: i64) -> OptionBar {
        let exp = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
        let closed = pricing_time() - chrono::Duration::minutes(minutes_before_close);
        let ttm = crate::iv_surface_builder::calculate_ttm(closed, exp, &MarketTime::new(16, 0));
        OptionBar {
            strike,
            expiration: exp,
            option_type: CallPut::Call,
            close: Some(bs_price(100.0, strike, ttm, 0.40, true, 0.05)),
            timestamp: Some(closed - chrono::Duration::minutes(1)),
        }
    }

    /// Classes by density: >=100 dense (3 min), >=50 active (15), >=3 mid (20), else thin (60)
    fn fill() -> FillPolicy {
        FillPolicy::Density(DensityFill {
            dense_from: 100,
            active_from: 50,
            mid_from: 3,
            ..DensityFill::default()
        })
    }

    fn leg(
        chain: &[OptionBar],
        strike: f64,
        with_surface: bool,
    ) -> Result<LegPricing, PricingError> {
        let pricer = SpreadPricer::new().with_fill_policy(fill());
        let surface = with_surface
            .then(|| build_iv_surface_with_spots(chain, &|_| Some(100.0), "T"))
            .flatten();
        let provider = PricingModel::StickyStrike.to_provider();
        pricer.price_leg(
            "T",
            &Strike::new(rust_decimal::Decimal::try_from(strike).unwrap()).unwrap(),
            NaiveDate::from_ymd_opt(2025, 4, 18).unwrap(),
            OptionType::Call,
            &to_dataframe(chain),
            100.0,
            pricing_time(),
            surface.as_ref(),
            provider.as_ref(),
        )
    }

    /// Four fresh strikes (density 4: a "mid" chain, prints accepted up to 20 minutes)
    fn fresh_chain() -> Vec<OptionBar> {
        [90.0, 95.0, 105.0, 110.0]
            .into_iter()
            .map(|k| call_bar(k, 2))
            .collect()
    }

    #[test]
    fn density_policy_takes_a_fresh_print() {
        let mut chain = fresh_chain();
        chain.push(call_bar(100.0, 10)); // 10 minutes old, inside the mid class's 20
        let priced = leg(&chain, 100.0, true).unwrap();
        assert_eq!(priced.source, PriceSource::Print);
    }

    #[test]
    fn density_policy_prices_an_old_print_off_the_surface() {
        let mut chain = fresh_chain();
        chain.push(call_bar(100.0, 40)); // older than the mid class accepts
        let priced = leg(&chain, 100.0, true).unwrap();
        assert_eq!(priced.source, PriceSource::Surface);
        // a flat 40 % surface prices the strike at about the Black-Scholes value
        assert!(priced.price > rust_decimal::Decimal::ZERO);
    }

    #[test]
    fn density_policy_falls_back_to_the_stale_print_without_a_surface() {
        let mut chain = fresh_chain();
        chain.push(call_bar(100.0, 40));
        assert_eq!(
            leg(&chain, 100.0, false).unwrap().source,
            PriceSource::StalePrint
        );
    }

    #[test]
    fn density_policy_without_print_surface_or_twin_is_an_error() {
        assert!(leg(&fresh_chain(), 100.0, false).is_err());
    }

    #[test]
    fn density_policy_needs_the_close_time_column() {
        let pricer = SpreadPricer::new().with_fill_policy(fill());
        let mut df = to_dataframe(&fresh_chain());
        let _ = df.drop_in_place("closed_ns");
        let provider = PricingModel::StickyStrike.to_provider();
        let err = pricer
            .price_leg(
                "T",
                &Strike::new(rust_decimal::Decimal::from(100)).unwrap(),
                NaiveDate::from_ymd_opt(2025, 4, 18).unwrap(),
                OptionType::Call,
                &df,
                100.0,
                pricing_time(),
                None,
                provider.as_ref(),
            )
            .unwrap_err();
        assert!(matches!(err, PricingError::MissingColumn(_)), "{err}");
    }

    /// `others` fresh strikes (printed 2 minutes ago) around 100, plus the target call at 100
    /// printed `age` minutes ago. Fresh prints inside the 15-minute density window set the density.
    fn chain_of_density(others: usize, age: i64) -> Vec<OptionBar> {
        let mut chain: Vec<OptionBar> = (1..)
            .map(|i| 50.0 + i as f64)
            .filter(|k| *k != 100.0)
            .take(others)
            .map(|k| call_bar(k, 2))
            .collect();
        chain.push(call_bar(100.0, age));
        chain
    }

    fn source_at(others: usize, age: i64, with_surface: bool) -> PriceSource {
        leg(&chain_of_density(others, age), 100.0, with_surface)
            .unwrap()
            .source
    }

    /// dense (>= 100 fresh contracts) accepts a print up to 3 minutes old
    #[test]
    fn density_policy_dense_chain_accepts_three_minutes() {
        assert_eq!(source_at(100, 3, true), PriceSource::Print);
        assert_eq!(source_at(100, 4, true), PriceSource::Surface);
    }

    /// active (>= 50) accepts 15 minutes; just under the dense line it is active, not dense
    #[test]
    fn density_policy_active_chain_accepts_fifteen_minutes() {
        assert_eq!(source_at(60, 15, true), PriceSource::Print);
        assert_eq!(source_at(60, 16, true), PriceSource::Surface);
        // 98 others + the target = 99 fresh contracts: active, so an 8-minute print stands
        assert_eq!(source_at(98, 8, true), PriceSource::Print);
        // 99 others + the target = 100: dense, so the same print is too old
        assert_eq!(source_at(99, 8, true), PriceSource::Surface);
    }

    /// mid (>= 3) accepts 20 minutes
    #[test]
    fn density_policy_mid_chain_accepts_twenty_minutes() {
        assert_eq!(source_at(4, 20, true), PriceSource::Print);
        assert_eq!(source_at(4, 21, true), PriceSource::Surface);
    }

    /// thin (< 3 fresh contracts) accepts 60 minutes; past it, with no surface, the stale print
    #[test]
    fn density_policy_thin_chain_accepts_sixty_minutes() {
        // the target's own print is outside the density window at these ages, so the chain has
        // one fresh contract: thin
        assert_eq!(source_at(1, 60, false), PriceSource::Print);
        assert_eq!(source_at(1, 61, false), PriceSource::StalePrint);
    }

    /// No call print at all, a fresh put at the strike: the call is parity from the put
    #[test]
    fn density_policy_uses_parity_when_the_contract_never_printed() {
        let exp = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
        let closed = pricing_time() - chrono::Duration::minutes(2);
        let ttm = crate::iv_surface_builder::calculate_ttm(closed, exp, &MarketTime::new(16, 0));
        let mut chain = fresh_chain();
        chain.push(OptionBar {
            strike: 100.0,
            expiration: exp,
            option_type: CallPut::Put,
            close: Some(bs_price(100.0, 100.0, ttm, 0.40, false, 0.05)),
            timestamp: Some(closed - chrono::Duration::minutes(1)),
        });
        let priced = leg(&chain, 100.0, false).unwrap();
        assert_eq!(priced.source, PriceSource::Parity);
        let call = bs_price(100.0, 100.0, ttm, 0.40, true, 0.05);
        let price: f64 = priced.price.try_into().unwrap();
        assert!((price - call).abs() < 0.10, "{price} vs {call}");
    }

    /// A NaN close is not a print: it is skipped, so the leg is priced off the surface, and
    /// without one it is an error, never a price of 0.00 (RS-0.16)
    #[test]
    fn density_policy_ignores_a_nan_close() {
        let mut chain = fresh_chain();
        let mut bad = call_bar(100.0, 2);
        bad.close = Some(f64::NAN);
        chain.push(bad);
        assert_eq!(
            leg(&chain, 100.0, true).unwrap().source,
            PriceSource::Surface
        );
        assert!(leg(&chain, 100.0, false).is_err());
    }

    /// Legacy takes the chain's print whatever its age (the repository bounds the age); the
    /// price is the close, and a NaN close is an error, not 0.00
    #[test]
    fn legacy_policy_prices_a_print_and_rejects_a_nan_close() {
        let pricer = SpreadPricer::new();
        let provider = PricingModel::StickyStrike.to_provider();
        let price = |chain: &[OptionBar]| {
            pricer.price_leg(
                "T",
                &Strike::new(rust_decimal::Decimal::from(100)).unwrap(),
                NaiveDate::from_ymd_opt(2025, 4, 18).unwrap(),
                OptionType::Call,
                &to_dataframe(chain),
                100.0,
                pricing_time(),
                None,
                provider.as_ref(),
            )
        };
        let old = call_bar(100.0, 40);
        let priced = price(&[old.clone()]).unwrap();
        assert_eq!(priced.source, PriceSource::Print);
        let close: f64 = priced.price.try_into().unwrap();
        assert!((close - old.close.unwrap()).abs() < 1e-9);

        let mut nan = old;
        nan.close = Some(f64::NAN);
        assert!(price(&[nan]).is_err());
    }
}
