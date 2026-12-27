//! Generic pricer for any CompositeTrade

use chrono::{DateTime, Utc};
use cs_analytics::{IVSurface, PricingModel};
use cs_domain::trade::{CompositeTrade, LegPosition};
use cs_domain::{
    ConditionPricingConfig, LegContext, OptionBar, PricingConditionTag, TradeType, TradingContext,
};
use rust_decimal::Decimal;

use crate::condition_pricer::{apply_calendar_arb_to_composite, normalize_conditions};
use crate::spread_pricer::{LegPricing, PricingError, SpreadPricer, TradePricer};

/// Pricing result for a composite trade
#[derive(Debug, Clone)]
pub struct CompositePricing {
    /// Individual leg pricings with their positions
    pub legs: Vec<(LegPricing, LegPosition)>,
    /// Net cost (positive = debit, negative = credit)
    pub net_cost: Decimal,
    /// Net Greeks (`None` when `legs` is empty or any leg lacks finite Greeks)
    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,
    /// Average IV (simple average across legs with finite positive IV)
    pub avg_iv: Option<f64>,
    /// Non-standard pricing conditions triggered across legs or spread-level checks
    pub conditions: Vec<PricingConditionTag>,
}

impl CompositePricing {
    /// How many legs were priced by a print, by parity and by the surface
    pub fn leg_sources(&self) -> cs_domain::LegSources {
        self.legs
            .iter()
            .fold(cs_domain::LegSources::default(), |acc, (leg, _)| {
                acc.counting(leg.source)
            })
    }

    /// Construct CompositePricing from leg pricings and positions
    pub fn from_legs(legs: Vec<(LegPricing, LegPosition)>) -> Self {
        Self::from_legs_with_conditions(legs, Vec::new())
    }

    /// Construct CompositePricing from leg pricings, positions, and spread-level condition tags
    pub fn from_legs_with_conditions(
        legs: Vec<(LegPricing, LegPosition)>,
        mut extra_conditions: Vec<PricingConditionTag>,
    ) -> Self {
        let mut net_cost = Decimal::ZERO;
        let mut net_delta = 0.0;
        let mut net_gamma = 0.0;
        let mut net_theta = 0.0;
        let mut net_vega = 0.0;
        let mut all_greeks_valid = !legs.is_empty();
        let mut iv_sum = 0.0;
        let mut iv_count = 0;

        for (pricing, position) in &legs {
            let sign = position.sign_decimal();
            let sign_f64 = position.sign();

            // Long = pay (positive), Short = receive (negative)
            net_cost += pricing.price * sign;

            match &pricing.greeks {
                Some(greeks)
                    if greeks.delta.is_finite()
                        && greeks.gamma.is_finite()
                        && greeks.theta.is_finite()
                        && greeks.vega.is_finite() =>
                {
                    net_delta += greeks.delta * sign_f64;
                    net_gamma += greeks.gamma * sign_f64;
                    net_theta += greeks.theta * sign_f64;
                    net_vega += greeks.vega * sign_f64;
                }
                _ => {
                    all_greeks_valid = false;
                }
            }

            if let Some(iv) = pricing.iv.filter(|v| v.is_finite() && *v > 0.0) {
                iv_sum += iv;
                iv_count += 1;
            }

            extra_conditions.extend_from_slice(&pricing.conditions);
        }

        normalize_conditions(&mut extra_conditions);

        let (net_delta, net_gamma, net_theta, net_vega) = if all_greeks_valid
            && net_delta.is_finite()
            && net_gamma.is_finite()
            && net_theta.is_finite()
            && net_vega.is_finite()
        {
            (
                Some(net_delta),
                Some(net_gamma),
                Some(net_theta),
                Some(net_vega),
            )
        } else {
            (None, None, None, None)
        };

        Self {
            legs,
            net_cost,
            net_delta,
            net_gamma,
            net_theta,
            net_vega,
            avg_iv: (iv_count > 0)
                .then(|| iv_sum / iv_count as f64)
                .filter(|v| v.is_finite()),
            conditions: extra_conditions,
        }
    }

    /// Get pricing for a specific leg index
    pub fn leg(&self, index: usize) -> Option<&LegPricing> {
        self.legs.get(index).map(|(p, _)| p)
    }

    /// Average IV across all legs (recomputed from legs for consistency)
    pub fn avg_iv_from_legs(&self) -> Option<f64> {
        let ivs: Vec<f64> = self
            .legs
            .iter()
            .filter_map(|(p, _)| p.iv.filter(|v| v.is_finite() && *v > 0.0))
            .collect();

        (!ivs.is_empty())
            .then(|| ivs.iter().sum::<f64>() / ivs.len() as f64)
            .filter(|v| v.is_finite())
    }

    /// IV grouped by expiration (for calendars)
    pub fn iv_by_expiration(&self) -> std::collections::BTreeMap<chrono::NaiveDate, f64> {
        use std::collections::BTreeMap;

        let mut by_expiry: BTreeMap<chrono::NaiveDate, Vec<f64>> = BTreeMap::new();

        for (pricing, _) in &self.legs {
            if let Some(iv) = pricing.iv {
                by_expiry.entry(pricing.expiration).or_default().push(iv);
            }
        }

        by_expiry
            .into_iter()
            .map(|(exp, ivs)| (exp, ivs.iter().sum::<f64>() / ivs.len() as f64))
            .collect()
    }

    /// Detect if this is a calendar structure (multiple expirations)
    pub fn is_calendar(&self) -> bool {
        use std::collections::HashSet;
        let expirations: HashSet<chrono::NaiveDate> =
            self.legs.iter().map(|(p, _)| p.expiration).collect();
        expirations.len() > 1
    }

    /// For calendars: short IV / long IV ratio
    pub fn iv_ratio(&self) -> Option<f64> {
        if !self.is_calendar() {
            return None;
        }

        let by_exp = self.iv_by_expiration();
        let expirations: Vec<_> = by_exp.keys().collect();

        if expirations.len() != 2 {
            return None; // Not a simple calendar
        }

        let short_exp = expirations[0]; // Earlier = short
        let long_exp = expirations[1]; // Later = long

        let short_iv = by_exp.get(short_exp)?;
        let long_iv = by_exp.get(long_exp)?;

        Some(short_iv / long_iv)
    }

    /// Primary IV metric (for display)
    /// - Non-calendar: average IV
    /// - Calendar: short leg IV (earnings-affected)
    pub fn primary_iv(&self) -> Option<f64> {
        if self.is_calendar() {
            let by_exp = self.iv_by_expiration();
            by_exp.values().next().copied() // Earliest expiration
        } else {
            self.avg_iv_from_legs()
        }
    }

    /// Create a TradingContext from this pricing for cost calculations
    ///
    /// This bridges the gap between pricing (pure mid-price) and cost calculations.
    pub fn to_trading_context(
        &self,
        symbol: &str,
        spot: f64,
        time: DateTime<Utc>,
        trade_type: TradeType,
    ) -> TradingContext {
        // Build leg contexts from pricing
        let legs: Vec<LegContext> = self
            .legs
            .iter()
            .map(|(leg_pricing, position)| match position {
                LegPosition::Long => LegContext::long(leg_pricing.price, leg_pricing.iv),
                LegPosition::Short => LegContext::short(leg_pricing.price, leg_pricing.iv),
            })
            .collect();

        TradingContext::new(legs, symbol.to_string(), spot, time, trade_type)
    }
}

impl crate::spread_pricer::ToTradingContext for CompositePricing {
    fn to_trading_context(
        &self,
        symbol: &str,
        spot: f64,
        time: DateTime<Utc>,
        trade_type: TradeType,
    ) -> TradingContext {
        CompositePricing::to_trading_context(self, symbol, spot, time, trade_type)
    }
}

/// Generic pricer for any composite trade
pub struct CompositePricer {
    inner: SpreadPricer,
}

impl CompositePricer {
    /// Create a new CompositePricer wrapping a SpreadPricer
    pub fn new(inner: SpreadPricer) -> Self {
        Self { inner }
    }

    /// A pricer that interpolates missing legs with `pricing_model`
    pub fn with_pricing_model(pricing_model: PricingModel) -> Self {
        Self::new(SpreadPricer::new().with_pricing_model(pricing_model))
    }

    /// How a leg takes its price from the chain
    pub fn with_fill_policy(mut self, fill_policy: cs_domain::FillPolicy) -> Self {
        self.inner = self.inner.with_fill_policy(fill_policy);
        self
    }

    /// Opt-in condition pricing policies (default: Error / Off / Allow).
    pub fn with_condition_pricing(mut self, condition_pricing: ConditionPricingConfig) -> Self {
        self.inner = self.inner.with_condition_pricing(condition_pricing);
        self
    }

    /// Maximum bar age (in minutes) accepted for `FixedWindow` put-call parity pricing.
    pub fn with_max_bar_age_minutes(mut self, max_bar_age_minutes: u32) -> Self {
        self.inner = self.inner.with_max_bar_age_minutes(max_bar_age_minutes);
        self
    }

    /// Price any composite trade
    pub fn price<T: CompositeTrade>(
        &self,
        trade: &T,
        chain: &[OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.price_internal(trade, chain, spot, timestamp, iv_surface, None)
    }

    /// Price a composite trade with an optional same-day fallback surface.
    pub fn price_with_same_day<T: CompositeTrade>(
        &self,
        trade: &T,
        chain: &[OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        same_day_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.price_internal(trade, chain, spot, timestamp, iv_surface, same_day_surface)
    }

    fn price_internal<T: CompositeTrade>(
        &self,
        trade: &T,
        chain: &[OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        same_day_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        let trade_legs = trade.legs();
        let symbol = trade.symbol().ok_or_else(|| {
            PricingError::NoPriceFound("trade has no legs (missing symbol)".into())
        })?;
        let mut leg_pricings = Vec::with_capacity(trade_legs.len());

        // Create pricing provider based on configured pricing model
        let pricing_provider = self
            .inner
            .pricing_model()
            .to_provider_with_rate(self.inner.risk_free_rate());

        for &(leg, position) in &trade_legs {
            let pricing = self.inner.price_leg_with_same_day(
                symbol,
                &leg.strike,
                leg.expiration,
                leg.option_type,
                chain,
                spot,
                timestamp,
                iv_surface,
                same_day_surface,
                pricing_provider.as_ref(),
            )?;

            leg_pricings.push((pricing, position));
        }

        let mut extra_conditions = Vec::new();
        apply_calendar_arb_to_composite(
            self.inner.condition_pricing().calendar_arb_policy,
            symbol,
            &trade_legs,
            &mut leg_pricings,
            spot,
            self.inner.risk_free_rate(),
            |exp| self.inner.calculate_ttm(timestamp, exp),
            &mut extra_conditions,
        )?;

        Ok(CompositePricing::from_legs_with_conditions(
            leg_pricings,
            extra_conditions,
        ))
    }

    /// Expose the inner SpreadPricer for advanced use cases
    pub fn inner(&self) -> &SpreadPricer {
        &self.inner
    }
}

impl Default for CompositePricer {
    fn default() -> Self {
        Self::new(SpreadPricer::new())
    }
}

// ============================================================================
// TradePricer implementations for each CompositeTrade type
// These enable CompositePricer to be used with the generic execute_trade()
// ============================================================================

use cs_domain::{
    CalendarSpread, CalendarStraddle, IronButterfly, LongIronButterfly, LongStraddle,
    ShortStraddle, StructuredTrade,
};

impl TradePricer for CompositePricer {
    type Trade = LongStraddle;
    type Pricing = CompositePricing;

    fn fill_policy(&self) -> cs_domain::FillPolicy {
        self.inner.fill_policy()
    }

    fn condition_pricing(&self) -> ConditionPricingConfig {
        self.inner.condition_pricing()
    }

    fn price_with_surface(
        &self,
        trade: &LongStraddle,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.price(trade, chain, spot, timestamp, iv_surface)
    }

    fn price_with_same_day_fallback(
        &self,
        trade: &LongStraddle,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        _same_day_chain: &[cs_domain::OptionBar],
        same_day_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.price_with_same_day(trade, chain, spot, timestamp, iv_surface, same_day_surface)
    }
}

/// Newtype wrapper to enable TradePricer impl for ShortStraddle
pub struct ShortStraddlePricer(pub CompositePricer);

impl ShortStraddlePricer {
    pub fn new() -> Self {
        Self(CompositePricer::default())
    }
}

impl Default for ShortStraddlePricer {
    fn default() -> Self {
        Self::new()
    }
}

impl TradePricer for ShortStraddlePricer {
    type Trade = ShortStraddle;
    type Pricing = CompositePricing;

    fn fill_policy(&self) -> cs_domain::FillPolicy {
        self.0.inner().fill_policy()
    }

    fn condition_pricing(&self) -> ConditionPricingConfig {
        self.0.inner().condition_pricing()
    }

    fn price_with_surface(
        &self,
        trade: &ShortStraddle,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0.price(trade, chain, spot, timestamp, iv_surface)
    }

    fn price_with_same_day_fallback(
        &self,
        trade: &ShortStraddle,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        _same_day_chain: &[cs_domain::OptionBar],
        same_day_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0
            .price_with_same_day(trade, chain, spot, timestamp, iv_surface, same_day_surface)
    }
}

/// Newtype wrapper to enable TradePricer impl for CalendarSpread
pub struct CalendarSpreadPricer(pub CompositePricer);

impl CalendarSpreadPricer {
    pub fn new() -> Self {
        Self(CompositePricer::default())
    }
}

impl Default for CalendarSpreadPricer {
    fn default() -> Self {
        Self::new()
    }
}

impl TradePricer for CalendarSpreadPricer {
    type Trade = CalendarSpread;
    type Pricing = CompositePricing;

    fn fill_policy(&self) -> cs_domain::FillPolicy {
        self.0.inner().fill_policy()
    }

    fn condition_pricing(&self) -> ConditionPricingConfig {
        self.0.inner().condition_pricing()
    }

    fn price_with_surface(
        &self,
        trade: &CalendarSpread,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0.price(trade, chain, spot, timestamp, iv_surface)
    }

    fn price_with_same_day_fallback(
        &self,
        trade: &CalendarSpread,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        _same_day_chain: &[cs_domain::OptionBar],
        same_day_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0
            .price_with_same_day(trade, chain, spot, timestamp, iv_surface, same_day_surface)
    }
}

/// Newtype wrapper to enable TradePricer impl for IronButterfly
pub struct IronButterflyCompositePricer(pub CompositePricer);

impl IronButterflyCompositePricer {
    pub fn new() -> Self {
        Self(CompositePricer::default())
    }
}

impl Default for IronButterflyCompositePricer {
    fn default() -> Self {
        Self::new()
    }
}

impl TradePricer for IronButterflyCompositePricer {
    type Trade = IronButterfly;
    type Pricing = CompositePricing;

    fn fill_policy(&self) -> cs_domain::FillPolicy {
        self.0.inner().fill_policy()
    }

    fn condition_pricing(&self) -> ConditionPricingConfig {
        self.0.inner().condition_pricing()
    }

    fn price_with_surface(
        &self,
        trade: &IronButterfly,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0.price(trade, chain, spot, timestamp, iv_surface)
    }

    fn price_with_same_day_fallback(
        &self,
        trade: &IronButterfly,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        _same_day_chain: &[cs_domain::OptionBar],
        same_day_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0
            .price_with_same_day(trade, chain, spot, timestamp, iv_surface, same_day_surface)
    }
}

/// Newtype wrapper to enable TradePricer impl for LongIronButterfly
pub struct LongIronButterflyCompositePricer(pub CompositePricer);

impl LongIronButterflyCompositePricer {
    pub fn new() -> Self {
        Self(CompositePricer::default())
    }
}

impl Default for LongIronButterflyCompositePricer {
    fn default() -> Self {
        Self::new()
    }
}

impl TradePricer for LongIronButterflyCompositePricer {
    type Trade = LongIronButterfly;
    type Pricing = CompositePricing;

    fn fill_policy(&self) -> cs_domain::FillPolicy {
        self.0.inner().fill_policy()
    }

    fn condition_pricing(&self) -> ConditionPricingConfig {
        self.0.inner().condition_pricing()
    }

    fn price_with_surface(
        &self,
        trade: &LongIronButterfly,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0.price(trade, chain, spot, timestamp, iv_surface)
    }

    fn price_with_same_day_fallback(
        &self,
        trade: &LongIronButterfly,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        _same_day_chain: &[cs_domain::OptionBar],
        same_day_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0
            .price_with_same_day(trade, chain, spot, timestamp, iv_surface, same_day_surface)
    }
}

/// Newtype wrapper to enable TradePricer impl for CalendarStraddle
pub struct CalendarStraddleCompositePricer(pub CompositePricer);

impl CalendarStraddleCompositePricer {
    pub fn new() -> Self {
        Self(CompositePricer::default())
    }
}

impl Default for CalendarStraddleCompositePricer {
    fn default() -> Self {
        Self::new()
    }
}

impl TradePricer for CalendarStraddleCompositePricer {
    type Trade = CalendarStraddle;
    type Pricing = CompositePricing;

    fn fill_policy(&self) -> cs_domain::FillPolicy {
        self.0.inner().fill_policy()
    }

    fn condition_pricing(&self) -> ConditionPricingConfig {
        self.0.inner().condition_pricing()
    }

    fn price_with_surface(
        &self,
        trade: &CalendarStraddle,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0.price(trade, chain, spot, timestamp, iv_surface)
    }

    fn price_with_same_day_fallback(
        &self,
        trade: &CalendarStraddle,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        _same_day_chain: &[cs_domain::OptionBar],
        same_day_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0
            .price_with_same_day(trade, chain, spot, timestamp, iv_surface, same_day_surface)
    }
}

/// Newtype wrapper to enable TradePricer impl for StructuredTrade
pub struct StructuredTradePricer(pub CompositePricer);

impl StructuredTradePricer {
    pub fn new() -> Self {
        Self(CompositePricer::default())
    }
}

impl Default for StructuredTradePricer {
    fn default() -> Self {
        Self::new()
    }
}

impl TradePricer for StructuredTradePricer {
    type Trade = StructuredTrade;
    type Pricing = CompositePricing;

    fn fill_policy(&self) -> cs_domain::FillPolicy {
        self.0.inner().fill_policy()
    }

    fn condition_pricing(&self) -> ConditionPricingConfig {
        self.0.inner().condition_pricing()
    }

    fn price_with_surface(
        &self,
        trade: &StructuredTrade,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0.price(trade, chain, spot, timestamp, iv_surface)
    }

    fn price_with_same_day_fallback(
        &self,
        trade: &StructuredTrade,
        chain: &[cs_domain::OptionBar],
        spot: f64,
        timestamp: DateTime<Utc>,
        iv_surface: Option<&IVSurface>,
        _same_day_chain: &[cs_domain::OptionBar],
        same_day_surface: Option<&IVSurface>,
    ) -> Result<CompositePricing, PricingError> {
        self.0
            .price_with_same_day(trade, chain, spot, timestamp, iv_surface, same_day_surface)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cs_domain::trade::LegPosition;

    #[test]
    fn test_composite_pricing_from_legs() {
        use chrono::NaiveDate;
        use cs_analytics::Greeks;

        let exp_date = NaiveDate::from_ymd_opt(2025, 3, 21).unwrap();

        // Create mock leg pricings
        let leg1 = LegPricing {
            price: Decimal::from(100),
            iv: Some(0.25),
            greeks: Some(Greeks {
                delta: 0.5,
                gamma: 0.01,
                theta: -0.05,
                vega: 0.2,
                rho: 0.1,
            }),
            expiration: exp_date,
            source: cs_domain::PriceSource::Print,
            conditions: Vec::new(),
        };

        let leg2 = LegPricing {
            price: Decimal::from(50),
            iv: Some(0.30),
            greeks: Some(Greeks {
                delta: 0.3,
                gamma: 0.02,
                theta: -0.03,
                vega: 0.15,
                rho: 0.05,
            }),
            expiration: exp_date,
            source: cs_domain::PriceSource::Print,
            conditions: Vec::new(),
        };

        // Long leg1, Short leg2
        let legs = vec![(leg1, LegPosition::Long), (leg2, LegPosition::Short)];

        let pricing = CompositePricing::from_legs(legs);

        // Verify net cost: 100 * 1 + 50 * (-1) = 50
        assert_eq!(pricing.net_cost, Decimal::from(50));

        // Verify net delta: 0.5 * 1 + 0.3 * (-1) = 0.2
        assert_eq!(pricing.net_delta, Some(0.2));

        // Verify net gamma: 0.01 * 1 + 0.02 * (-1) = -0.01
        assert_eq!(pricing.net_gamma, Some(-0.01));

        // Verify average IV: (0.25 + 0.30) / 2 = 0.275
        assert_eq!(pricing.avg_iv, Some(0.275));
    }

    #[test]
    fn prc07_composite_pricing_avg_iv_uses_none_not_zero_sentinel() {
        let empty = CompositePricing::from_legs(vec![]);
        assert_eq!(empty.avg_iv, None);
        assert_eq!(empty.avg_iv_from_legs(), None);

        let exp = chrono::NaiveDate::from_ymd_opt(2025, 3, 21).expect("valid test timestamp");
        let no_iv = LegPricing {
            price: Decimal::from(10),
            iv: None,
            greeks: None,
            expiration: exp,
            source: cs_domain::PriceSource::Print,
            conditions: Vec::new(),
        };
        let pricing = CompositePricing::from_legs(vec![(no_iv, LegPosition::Long)]);
        assert_eq!(pricing.avg_iv, None);
        assert_eq!(pricing.avg_iv_from_legs(), None);
    }

    #[test]
    fn composite_pricing_net_greeks_none_when_any_leg_missing_or_non_finite() {
        use chrono::NaiveDate;
        use cs_analytics::Greeks;

        let exp = NaiveDate::from_ymd_opt(2025, 3, 21).unwrap();
        let make_leg = |greeks| LegPricing {
            price: Decimal::from(10),
            iv: Some(0.25),
            greeks,
            expiration: exp,
            source: cs_domain::PriceSource::Print,
            conditions: Vec::new(),
        };
        let valid = Some(Greeks {
            delta: 0.5,
            gamma: 0.01,
            theta: -0.05,
            vega: 0.2,
            rho: 0.1,
        });

        let empty = CompositePricing::from_legs(vec![]);
        assert_eq!(
            (
                empty.net_delta,
                empty.net_gamma,
                empty.net_theta,
                empty.net_vega
            ),
            (None, None, None, None)
        );

        let partial = CompositePricing::from_legs(vec![
            (make_leg(valid), LegPosition::Long),
            (make_leg(None), LegPosition::Short),
        ]);
        assert_eq!(
            (
                partial.net_delta,
                partial.net_gamma,
                partial.net_theta,
                partial.net_vega
            ),
            (None, None, None, None)
        );

        let non_finite = CompositePricing::from_legs(vec![
            (make_leg(valid), LegPosition::Long),
            (
                make_leg(Some(Greeks {
                    delta: f64::NAN,
                    gamma: 0.01,
                    theta: -0.05,
                    vega: 0.2,
                    rho: 0.1,
                })),
                LegPosition::Short,
            ),
        ]);
        assert_eq!(
            (
                non_finite.net_delta,
                non_finite.net_gamma,
                non_finite.net_theta,
                non_finite.net_vega
            ),
            (None, None, None, None)
        );
    }

    #[test]
    fn structured_trade_pricer_forwards_policies_and_satisfies_put_call_parity() {
        use chrono::NaiveDate;
        use cs_analytics::bs_price;
        use cs_domain::{
            CallPut, MarketTime, OptionBar, OptionLeg, StandardButterfly, Strike, StructureKind,
            TradeDirection,
        };
        use rust_decimal::prelude::ToPrimitive;

        let pricing_time = NaiveDate::from_ymd_opt(2025, 2, 10)
            .unwrap()
            .and_hms_opt(20, 55, 0)
            .unwrap()
            .and_utc();
        let exp = NaiveDate::from_ymd_opt(2025, 3, 12).unwrap();
        let closed_time = pricing_time;
        let bar_ts = closed_time - chrono::Duration::minutes(1);
        let spot = 100.0;
        let vol = 0.30;
        let r = 0.05;
        let ttm =
            crate::iv_surface_builder::calculate_ttm(closed_time, exp, &MarketTime::new(16, 0));
        let k_lo = 90.0;
        let k_mid = 100.0;
        let k_hi = 110.0;

        let mut chain = Vec::new();
        for strike in [k_lo, k_mid, k_hi] {
            for (is_call, cp) in [(true, CallPut::Call), (false, CallPut::Put)] {
                chain.push(OptionBar {
                    strike,
                    expiration: exp,
                    option_type: cp,
                    close: Some(
                        bs_price(spot, strike, ttm, vol, is_call, r)
                            .expect("valid bs_price inputs"),
                    ),
                    timestamp: Some(bar_ts),
                });
            }
        }

        let leg = |strike: Decimal, opt: CallPut| {
            OptionLeg::new("TEST".to_string(), Strike::new(strike).unwrap(), exp, opt)
        };
        let bfly_entity = StandardButterfly::new(
            leg(Decimal::from(90), CallPut::Call),
            leg(Decimal::from(100), CallPut::Call),
            leg(Decimal::from(110), CallPut::Call),
            true,
        )
        .unwrap();
        let long_call_butterfly = StructuredTrade::new(
            "butterfly-call-long",
            StructureKind::Butterfly,
            TradeDirection::Long,
            CallPut::Call,
            bfly_entity
                .legs()
                .into_iter()
                .map(|(l, p)| (l.clone(), p))
                .collect(),
            Some(Decimal::from(10)),
            false,
        )
        .unwrap();
        let short_iron_butterfly = StructuredTrade::new(
            "iron-butterfly-short",
            StructureKind::IronButterfly,
            TradeDirection::Short,
            CallPut::Call,
            vec![
                (leg(Decimal::from(100), CallPut::Call), LegPosition::Short),
                (leg(Decimal::from(100), CallPut::Put), LegPosition::Short),
                (leg(Decimal::from(110), CallPut::Call), LegPosition::Long),
                (leg(Decimal::from(90), CallPut::Put), LegPosition::Long),
            ],
            Some(Decimal::from(10)),
            false,
        )
        .unwrap();

        let fill_policy = cs_domain::FillPolicy::FixedWindow;
        let condition_pricing = ConditionPricingConfig::default();
        let pricer = StructuredTradePricer(
            CompositePricer::default()
                .with_fill_policy(fill_policy)
                .with_condition_pricing(condition_pricing),
        );
        assert_eq!(pricer.fill_policy(), fill_policy);
        assert_eq!(pricer.condition_pricing(), condition_pricing);

        let bfly_px = pricer
            .price_with_surface(&long_call_butterfly, &chain, spot, pricing_time, None)
            .unwrap();
        let ib_px = pricer
            .price_with_surface(&short_iron_butterfly, &chain, spot, pricing_time, None)
            .unwrap();
        let bfly_fallback = pricer
            .price_with_same_day_fallback(
                &long_call_butterfly,
                &chain,
                spot,
                pricing_time,
                None,
                &[],
                None,
            )
            .unwrap();
        assert_eq!(bfly_fallback.net_cost, bfly_px.net_cost);

        // Long Call Butterfly pays debit (> 0); Short Iron Butterfly receives credit (< 0).
        let bfly_debit = bfly_px.net_cost.to_f64().unwrap();
        let ib_credit = -ib_px.net_cost.to_f64().unwrap();
        assert!(bfly_debit > 0.0);
        assert!(ib_credit > 0.0);

        // Put-call parity identity (q = 0):
        // Long Call Butterfly - Short Iron Butterfly
        //   = (C(K_lo) - P(K_lo)) - (C(K_mid) - P(K_mid))
        //   = (K_mid - K_lo) * exp(-rT) = (K_hi - K_mid) * exp(-rT)
        let wing = k_hi - k_mid;
        let discount = (-r * ttm).exp();
        let pv_wing = wing * discount;
        assert!(
            ((bfly_debit + ib_credit) - pv_wing).abs() < 1e-4,
            "debit={bfly_debit}, credit={ib_credit}, pv_wing={pv_wing}"
        );

        // Delta, gamma, and vega match identically under put-call parity.
        let (bfly_d, ib_d) = (bfly_px.net_delta.unwrap(), ib_px.net_delta.unwrap());
        assert!(
            (bfly_d - ib_d).abs() < 1e-5,
            "delta diff: {} vs {}",
            bfly_d,
            ib_d
        );
        let (bfly_g, ib_g) = (bfly_px.net_gamma.unwrap(), ib_px.net_gamma.unwrap());
        assert!(
            (bfly_g - ib_g).abs() < 1e-5,
            "gamma diff: {} vs {}",
            bfly_g,
            ib_g
        );
        let (bfly_v, ib_v) = (bfly_px.net_vega.unwrap(), ib_px.net_vega.unwrap());
        assert!(
            (bfly_v - ib_v).abs() < 1e-5,
            "vega diff: {} vs {}",
            bfly_v,
            ib_v
        );

        // Theta differs strictly by the risk-free carry of the synthetic zero-coupon bond
        // pv_wing = (K_hi - K_mid) * exp(-rT): d/dt = +r * pv_wing / YEAR_DAYS.
        let expected_theta_carry = r * pv_wing / cs_domain::YEAR_DAYS;
        let theta_diff = bfly_px.net_theta.unwrap() - ib_px.net_theta.unwrap();
        assert!(
            (theta_diff - expected_theta_carry).abs() < 1e-5,
            "theta_diff={theta_diff}, expected_carry={expected_theta_carry}"
        );
    }
}
