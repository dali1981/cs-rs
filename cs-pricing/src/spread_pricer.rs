use chrono::{DateTime, Duration, NaiveDate, Utc};
use finq_core::OptionType;
use rust_decimal::Decimal;
use tracing::{debug, warn};

use cs_analytics::{
    bs_greeks, bs_implied_volatility, bs_price, BSConfig, Greeks, IVPoint, IVSurface,
    PricingIVProvider, PricingModel,
};
use cs_domain::{
    CalendarSpread, CallPut, ConditionPricingConfig, DensityFill, FillPolicy, MarketTime,
    MissingQuotePolicy, OptionBar, PriceSource, PricingConditionTag, Strike, TradeType,
    TradingContext, TradingDate, TradingTimestamp,
};

use crate::condition_pricer::{
    apply_calendar_arb_pair, normalize_conditions, try_opposite_type_iv_fallback,
    try_price_deep_itm, CalendarArbPair, DeepItmContract,
};

/// Trait for pricing outputs that can produce a `TradingContext` for cost calculation.
pub trait ToTradingContext {
    fn to_trading_context(
        &self,
        symbol: &str,
        spot: f64,
        time: DateTime<Utc>,
        trade_type: TradeType,
    ) -> TradingContext;
}

/// Generic pricing interface for trade pricers
///
/// All trade-specific pricers (SpreadPricer, CompositePricer, etc.) implement this trait
/// to enable generic execution.
pub trait TradePricer: Send + Sync {
    /// The trade type this pricer handles
    type Trade;

    /// The pricing result type (contains leg prices, IVs, greeks)
    type Pricing;

    /// Price a trade using pre-built IV surface
    ///
    /// # Arguments
    /// * `trade` - The trade to price
    /// * `chain` - Option chain data at pricing time
    /// * `spot` - Underlying spot price
    /// * `timestamp` - Pricing timestamp
    /// * `iv_surface` - Pre-built IV surface for interpolation
    fn price_with_surface(
        &self,
        trade: &Self::Trade,
        chain: &[OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<Self::Pricing, PricingError>;

    /// How this pricer takes a leg's price from the chain. Callers that choose the chain
    /// to price from read it: the density policy prices from a longer window.
    fn fill_policy(&self) -> FillPolicy {
        FillPolicy::FixedWindow
    }

    /// Condition-pricing policies configured on this pricer (default: all OFF / `Allow`).
    fn condition_pricing(&self) -> ConditionPricingConfig {
        ConditionPricingConfig::default()
    }

    /// Re-price using a same-day fallback chain/surface ONLY for legs that fail primary IV lookup
    /// under `MissingQuotePolicy::SameDaySameTypePrint`.
    fn price_with_same_day_fallback(
        &self,
        trade: &Self::Trade,
        chain: &[OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        _same_day_chain: &[OptionBar],
        _same_day_surface: Option<&IVSurface>,
    ) -> Result<Self::Pricing, PricingError> {
        self.price_with_surface(trade, chain, spot, timestamp, iv_surface)
    }
}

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
    #[error("Calendar static arbitrage on {symbol} K={strike} ({short_expiry} vs {long_expiry}): short_price={short_price}, long_price={long_price}, short_iv={short_iv:?}, long_iv={long_iv:?}")]
    CalendarStaticArbitrage {
        symbol: String,
        strike: f64,
        short_expiry: NaiveDate,
        long_expiry: NaiveDate,
        short_iv: Option<f64>,
        long_iv: Option<f64>,
        short_price: Decimal,
        long_price: Decimal,
    },
}

/// A price as a `Decimal`; NaN or infinity is an error, not a price of 0.00 (RS-0.16)
fn price_to_decimal(price: f64, what: &str) -> Result<Decimal, PricingError> {
    Decimal::try_from(price).map_err(|_| PricingError::InvalidPrice(format!("{what}: {price}")))
}

fn matches_option_type(bar_type: CallPut, target: OptionType) -> bool {
    matches!(
        (bar_type, target),
        (CallPut::Call, OptionType::Call) | (CallPut::Put, OptionType::Put)
    )
}

fn closed_ns(bar: &OptionBar) -> Option<i64> {
    bar.timestamp
        .map(|t| TradingTimestamp::from_datetime_utc(t + Duration::minutes(1)).to_nanos())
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
    pub conditions: Vec<PricingConditionTag>,
}

/// Pricing result for a calendar spread
#[derive(Debug, Clone)]
pub struct SpreadPricing {
    pub short_leg: LegPricing,
    pub long_leg: LegPricing,
    pub net_cost: Decimal, // Long - Short (for calendar spread)
    pub conditions: Vec<PricingConditionTag>,
}

/// Service for pricing options using Black-Scholes
pub struct SpreadPricer {
    bs_config: BSConfig,
    market_close: MarketTime,
    pricing_model: PricingModel,
    fill_policy: FillPolicy,
    condition_pricing: ConditionPricingConfig,
}

impl SpreadPricer {
    pub fn new() -> Self {
        Self {
            bs_config: BSConfig::default(),
            market_close: MarketTime::new(16, 0), // Default 4 PM
            pricing_model: PricingModel::default(), // Sticky moneyness
            fill_policy: FillPolicy::default(),
            condition_pricing: ConditionPricingConfig::default(),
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

    /// How a leg takes its price from the chain (default: `FixedWindow`)
    pub fn with_fill_policy(mut self, fill_policy: FillPolicy) -> Self {
        self.fill_policy = fill_policy;
        self
    }

    pub fn fill_policy(&self) -> FillPolicy {
        self.fill_policy
    }

    /// Opt-in condition pricing policies (default: Error / Off / Allow).
    pub fn with_condition_pricing(mut self, condition_pricing: ConditionPricingConfig) -> Self {
        self.condition_pricing = condition_pricing;
        self
    }

    pub fn condition_pricing(&self) -> ConditionPricingConfig {
        self.condition_pricing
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
        chain: &[OptionBar],
        spot_price: f64,
        pricing_time: DateTime<Utc>,
    ) -> Result<SpreadPricing, PricingError> {
        // Build IV surface for fallback interpolation
        let iv_surface = self.build_iv_surface(chain, spot_price, pricing_time, spread.symbol());

        self.price_spread_with_surface(spread, chain, spot_price, pricing_time, iv_surface.as_ref())
    }

    /// Price a calendar spread using a pre-built IV surface
    ///
    /// Use this when you have a minute-aligned IV surface built with per-option spot prices.
    pub fn price_spread_with_surface(
        &self,
        spread: &CalendarSpread,
        chain: &[OptionBar],
        spot_price: f64,
        pricing_time: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<SpreadPricing, PricingError> {
        self.price_spread_internal(spread, chain, spot_price, pricing_time, iv_surface, None)
    }

    pub(crate) fn price_spread_internal(
        &self,
        spread: &CalendarSpread,
        chain: &[OptionBar],
        spot_price: f64,
        pricing_time: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        same_day_surface: Option<&IVSurface>,
    ) -> Result<SpreadPricing, PricingError> {
        // Create pricing provider based on configured pricing model
        let pricing_provider = self
            .pricing_model
            .to_provider_with_rate(self.bs_config.risk_free_rate);

        let mut short_pricing = self.price_leg_with_same_day(
            spread.symbol(),
            &spread.short_leg.strike,
            spread.short_leg.expiration,
            spread.short_leg.option_type,
            chain,
            spot_price,
            pricing_time,
            iv_surface,
            same_day_surface,
            pricing_provider.as_ref(),
        )?;

        let long_pricing = self.price_leg_with_same_day(
            spread.symbol(),
            &spread.long_leg.strike,
            spread.long_leg.expiration,
            spread.long_leg.option_type,
            chain,
            spot_price,
            pricing_time,
            iv_surface,
            same_day_surface,
            pricing_provider.as_ref(),
        )?;

        let mut conditions = Vec::new();
        conditions.extend_from_slice(&short_pricing.conditions);
        conditions.extend_from_slice(&long_pricing.conditions);

        // Apply calendar static no-arbitrage policy for same-strike, same-type calendars
        if spread.short_leg.strike == spread.long_leg.strike
            && spread.short_leg.option_type == spread.long_leg.option_type
        {
            let pair = CalendarArbPair {
                symbol: spread.symbol(),
                strike: spread.short_leg.strike.into(),
                option_type: spread.short_leg.option_type,
                spot: spot_price,
                short_ttm: self.calculate_ttm(pricing_time, spread.short_leg.expiration),
                long_ttm: self.calculate_ttm(pricing_time, spread.long_leg.expiration),
                risk_free_rate: self.bs_config.risk_free_rate,
            };
            apply_calendar_arb_pair(
                self.condition_pricing.calendar_arb_policy,
                &pair,
                &mut short_pricing,
                &long_pricing,
                &mut conditions,
            )?;
        }

        normalize_conditions(&mut conditions);

        // Calendar spread: pay (long - short)
        let net_cost = long_pricing.price - short_pricing.price;

        Ok(SpreadPricing {
            short_leg: short_pricing,
            long_leg: long_pricing,
            net_cost,
            conditions,
        })
    }

    /// Price a single option leg (public for use by composite & multi-leg pricers)
    pub fn price_leg(
        &self,
        symbol: &str,
        strike: &Strike,
        expiration: NaiveDate,
        option_type: OptionType,
        chain: &[OptionBar],
        spot_price: f64,
        pricing_time: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        pricing_provider: &dyn PricingIVProvider,
    ) -> Result<LegPricing, PricingError> {
        self.price_leg_with_same_day(
            symbol,
            strike,
            expiration,
            option_type,
            chain,
            spot_price,
            pricing_time,
            iv_surface,
            None,
            pricing_provider,
        )
    }

    /// Price a single option leg with an optional earlier same-day surface for opt-in
    /// [`MissingQuotePolicy::SameDaySameTypePrint`] fallback.
    pub(crate) fn price_leg_with_same_day(
        &self,
        symbol: &str,
        strike: &Strike,
        expiration: NaiveDate,
        option_type: OptionType,
        chain: &[OptionBar],
        spot_price: f64,
        pricing_time: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        same_day_surface: Option<&IVSurface>,
        pricing_provider: &dyn PricingIVProvider,
    ) -> Result<LegPricing, PricingError> {
        // CRITICAL: Validate option has not expired BEFORE any pricing
        let ttm = self.validate_not_expired(expiration, pricing_time)?;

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
                strike,
                &point,
                chain,
                iv_surface,
                same_day_surface,
                pricing_provider,
            );
        }

        let first_match = chain.iter().find(|b| {
            b.strike == strike_f64
                && b.expiration == expiration
                && matches_option_type(b.option_type, option_type)
        });

        let Some(matched_bar) = first_match else {
            // No market data for this option type
            // First try put-call parity if the opposite type has market data
            if let Some(parity_result) = self.try_put_call_parity(
                strike_f64,
                expiration,
                option_type,
                chain,
                spot_price,
                ttm,
            ) {
                return Ok(parity_result);
            }

            // Opt-in deep-ITM delta-1 pricing outside iv_surface_builder (default: Off)
            let deep_itm_contract = DeepItmContract {
                strike: strike_f64,
                expiration,
                option_type,
                spot: spot_price,
                ttm,
                risk_free_rate: self.bs_config.risk_free_rate,
            };
            if let Some(deep_itm_result) = try_price_deep_itm(
                self.condition_pricing.deep_itm_policy,
                &deep_itm_contract,
                iv_surface,
            ) {
                return deep_itm_result;
            }

            // Fall back to standard same-type IV surface interpolation
            let is_call = option_type == OptionType::Call;
            if let Some(estimated_iv) = iv_surface.and_then(|surface| {
                let result = pricing_provider.get_iv(surface, strike.value(), expiration, is_call);

                if result.is_none() {
                    // Log surface diagnostics for debugging
                    let opt_type_str = if is_call { "call" } else { "put" };
                    let matching_type: Vec<_> = surface
                        .points()
                        .iter()
                        .filter(|p| p.is_call == is_call)
                        .collect();

                    let all_points: Vec<String> = surface
                        .points()
                        .iter()
                        .map(|p| {
                            format!(
                                "{} K={} exp={} iv={:.2}",
                                if p.is_call { "C" } else { "P" },
                                p.strike,
                                p.expiration,
                                p.iv
                            )
                        })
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
                        let strikes: Vec<f64> = matching_type
                            .iter()
                            .map(|p| p.strike.try_into().unwrap_or(0.0))
                            .collect();
                        let exps: Vec<String> = matching_type
                            .iter()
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
            }) {
                return self.leg_from_surface_iv(&point, estimated_iv, Vec::new());
            }

            // Opt-in missing-quote condition policies (default: MissingQuotePolicy::Error)
            if let Some(leg) = self.try_missing_quote_fallback(
                strike,
                &point,
                iv_surface,
                same_day_surface,
                pricing_provider,
            )? {
                return Ok(leg);
            }

            return Err(PricingError::InvalidIV(format!(
                "Cannot determine IV for {} strike {}, expiration {} - no market data, put-call parity failed, and interpolation failed",
                if is_call { "call" } else { "put" },
                strike_f64,
                expiration
            )));
        };

        // Use mid price from market data
        let market_price = matched_bar.close.ok_or_else(|| {
            PricingError::NoPriceFound(format!("{} {} {}", strike_f64, expiration, opt_type_str))
        })?;

        self.leg_from_print(&point, market_price, PriceSource::Print)
    }

    /// Opt-in missing-quote fallback when primary same-type surface interpolation returned `None`.
    fn try_missing_quote_fallback(
        &self,
        strike: &Strike,
        point: &PricingPoint,
        iv_surface: Option<&IVSurface>,
        same_day_surface: Option<&IVSurface>,
        pricing_provider: &dyn PricingIVProvider,
    ) -> Result<Option<LegPricing>, PricingError> {
        let is_call = point.option_type == OptionType::Call;
        match self.condition_pricing.missing_quote_policy {
            MissingQuotePolicy::Error => Ok(None),
            MissingQuotePolicy::OppositeTypeParity => {
                if let Some(iv) = try_opposite_type_iv_fallback(
                    self.condition_pricing.missing_quote_policy,
                    iv_surface,
                    pricing_provider,
                    strike,
                    point.expiration,
                    is_call,
                ) {
                    return self
                        .leg_from_surface_iv(
                            point,
                            iv,
                            vec![PricingConditionTag::OppositeTypeIvFallback],
                        )
                        .map(Some);
                }
                Ok(None)
            }
            MissingQuotePolicy::SameDaySameTypePrint => {
                if let Some(iv) = same_day_surface.and_then(|surface| {
                    pricing_provider.get_iv(surface, strike.value(), point.expiration, is_call)
                }) {
                    return self
                        .leg_from_surface_iv(
                            point,
                            iv,
                            vec![PricingConditionTag::SameDaySameTypeFallback],
                        )
                        .map(Some);
                }
                Ok(None)
            }
        }
    }

    /// The density policy: a print that is fresh for the chain's density is the price; else
    /// the surface; else the stale print; else parity; else an error (RS-0.12, pricing study).
    fn price_leg_by_density(
        &self,
        fill: &DensityFill,
        strike: &Strike,
        p: &PricingPoint,
        chain: &[OptionBar],
        iv_surface: Option<&IVSurface>,
        same_day_surface: Option<&IVSurface>,
        provider: &dyn PricingIVProvider,
    ) -> Result<LegPricing, PricingError> {
        const NANOS_PER_MINUTE: i64 = 60 * 1_000_000_000;
        let now = TradingTimestamp::from_datetime_utc(p.time).to_nanos();

        // Chain density: contracts with a valid positive finite print in the last `density_window` minutes
        // (`chain` holds one row per contract from `last_prints_within`).
        let density_window = i64::from(fill.density_window_minutes) * NANOS_PER_MINUTE;
        let density = chain
            .iter()
            .filter(|b| {
                let valid_close = b.close.is_some_and(|v| v.is_finite() && v > 0.0);
                let fresh = closed_ns(b).is_some_and(|t| t <= now && now - t <= density_window);
                valid_close && fresh
            })
            .count();

        // The contract's latest print and its age
        let is_call = p.option_type == OptionType::Call;
        let print = chain
            .iter()
            .filter(|b| {
                b.strike == p.strike
                    && b.expiration == p.expiration
                    && matches_option_type(b.option_type, p.option_type)
            })
            .filter_map(|b| Some((closed_ns(b)?, b.close.filter(|c| *c > 0.0)?)))
            .max_by_key(|(t, _)| *t)
            .map(|(t, c)| (c, now - t));

        let max_age = i64::from(fill.max_print_age_minutes(density)) * NANOS_PER_MINUTE;
        if let Some((price, age)) = print {
            if age <= max_age {
                return self.leg_from_print(p, price, PriceSource::Print);
            }
        }

        let deep_itm_contract = DeepItmContract {
            strike: p.strike,
            expiration: p.expiration,
            option_type: p.option_type,
            spot: p.spot,
            ttm: p.ttm,
            risk_free_rate: self.bs_config.risk_free_rate,
        };
        if let Some(deep_itm_result) = try_price_deep_itm(
            self.condition_pricing.deep_itm_policy,
            &deep_itm_contract,
            iv_surface,
        ) {
            return deep_itm_result;
        }

        if let Some(iv) =
            iv_surface.and_then(|s| provider.get_iv(s, strike.value(), p.expiration, is_call))
        {
            return self.leg_from_surface_iv(p, iv, Vec::new());
        }
        if let Some((price, _)) = print {
            return self.leg_from_print(p, price, PriceSource::StalePrint);
        }
        if let Some(parity) =
            self.try_put_call_parity(p.strike, p.expiration, p.option_type, chain, p.spot, p.ttm)
        {
            return Ok(parity);
        }
        if let Some(leg) =
            self.try_missing_quote_fallback(strike, p, iv_surface, same_day_surface, provider)?
        {
            return Ok(leg);
        }
        Err(PricingError::InvalidIV(format!(
            "Cannot price {} strike {} expiration {}: no print, no surface point, no parity",
            if is_call { "call" } else { "put" },
            p.strike,
            p.expiration
        )))
    }

    /// The leg priced by Black-Scholes at `iv` read off the surface
    fn leg_from_surface_iv(
        &self,
        p: &PricingPoint,
        iv: f64,
        conditions: Vec<PricingConditionTag>,
    ) -> Result<LegPricing, PricingError> {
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
            conditions,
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
            conditions: Vec::new(),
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
        chain: &[OptionBar],
        spot_price: f64,
        ttm: f64,
    ) -> Option<LegPricing> {
        // Look for the opposite option type at the same strike/expiration
        let opposite_type = match needed_type {
            OptionType::Call => CallPut::Put,
            OptionType::Put => CallPut::Call,
        };

        let matched = chain.iter().find(|b| {
            b.strike == strike && b.expiration == expiration && b.option_type == opposite_type
        })?;

        // Get the opposite option's market price
        let opposite_price = matched.close?;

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
            conditions: Vec::new(),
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

    pub(crate) fn calculate_ttm(&self, from: DateTime<Utc>, to_date: NaiveDate) -> f64 {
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
        chain: &[OptionBar],
        spot_price: f64,
        pricing_time: DateTime<Utc>,
        symbol: &str,
    ) -> Option<IVSurface> {
        let spot_decimal = Decimal::try_from(spot_price).ok()?;
        let mut points = Vec::new();

        for bar in chain {
            let Some(close) = bar.close else {
                continue;
            };
            let strike_f64 = bar.strike;

            // Skip invalid data
            if close <= 0.0 || strike_f64 <= 0.0 {
                continue;
            }

            let expiration = bar.expiration;
            let is_call = bar.option_type == CallPut::Call;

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

    fn fill_policy(&self) -> FillPolicy {
        self.fill_policy
    }

    fn condition_pricing(&self) -> ConditionPricingConfig {
        self.condition_pricing
    }

    fn price_with_surface(
        &self,
        trade: &CalendarSpread,
        chain: &[OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<SpreadPricing, PricingError> {
        self.price_spread_with_surface(trade, chain, spot, timestamp, iv_surface)
    }

    fn price_with_same_day_fallback(
        &self,
        trade: &CalendarSpread,
        chain: &[OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        _same_day_chain: &[OptionBar],
        same_day_surface: Option<&IVSurface>,
    ) -> Result<SpreadPricing, PricingError> {
        self.price_spread_internal(trade, chain, spot, timestamp, iv_surface, same_day_surface)
    }
}

#[cfg(test)]
mod tests;
