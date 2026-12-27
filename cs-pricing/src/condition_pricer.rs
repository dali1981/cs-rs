//! Condition-tagged pricing policies outside the core IV surface builder.
//!
//! All non-standard pricing behaviors are explicit, opt-in (default OFF / diagnostic `Allow`),
//! isolated here so `cs-pricing/src/iv_surface_builder.rs` remains untouched for standard contracts,
//! and attach searchable [`PricingConditionTag`] metadata decoupled from P&L calculations.

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use cs_analytics::{
    bs_delta, bs_greeks, bs_price, Greeks, IVSurface, PricingIVProvider, YEAR_DAYS,
};
use cs_domain::trade::LegPosition;
use cs_domain::{
    datetime::EASTERN, eastern_to_utc, CalendarArbPolicy, CallPut, DeepItmPolicy,
    EquityDataRepository, MissingQuotePolicy, OptionBar, OptionLeg, OptionsDataRepository,
    PriceSource, PricingConditionTag, ReadFailure, RepositoryError, Strike,
};
use rust_decimal::Decimal;
use tracing::debug;

use crate::iv_surface_builder::build_iv_surface_minute_aligned;
use crate::spread_pricer::{LegPricing, PricingError, TradePricer};

/// Minimum absolute reference delta (`|N(d1)|` for calls, `|N(d1) - 1|` for puts)
/// required to classify an ITM option as delta-1 / intrinsic-dominated under
/// [`DeepItmPolicy::IntrinsicDeltaOne`].
pub const DEEP_ITM_DELTA_THRESHOLD: f64 = 0.95;

/// Contract parameters evaluated for the deep-ITM delta-1 pricing condition.
#[derive(Debug, Clone, Copy)]
pub struct DeepItmContract {
    pub strike: f64,
    pub expiration: NaiveDate,
    pub option_type: CallPut,
    pub spot: f64,
    pub ttm: f64,
    pub risk_free_rate: f64,
}

/// Pair geometry for static calendar no-arbitrage checking / clamping.
#[derive(Debug, Clone, Copy)]
pub struct CalendarArbPair<'a> {
    pub symbol: &'a str,
    pub strike: f64,
    pub option_type: CallPut,
    pub spot: f64,
    pub short_ttm: f64,
    pub long_ttm: f64,
    pub risk_free_rate: f64,
}

/// Market inputs for on-demand same-day fallback pricing.
pub struct SameDayPricingInput<'a> {
    pub symbol: &'a str,
    pub chain: &'a [OptionBar],
    pub spot: f64,
    pub timestamp: DateTime<Utc>,
    pub iv_surface: Option<&'a IVSurface>,
}

/// Sort and deduplicate condition tags in place so serialized JSON is deterministic.
pub fn normalize_conditions(tags: &mut Vec<PricingConditionTag>) {
    tags.sort_unstable();
    tags.dedup();
}

/// Compute the lookback duration from regular-session open (`09:30 ET`) to `target_time`
/// on the same ET trading day, guaranteeing zero look-ahead and no prior-day bleed.
pub fn same_day_session_lookback(target_time: DateTime<Utc>) -> Duration {
    let et_date = target_time.with_timezone(&EASTERN).date_naive();
    let session_open = eastern_to_utc(et_date, NaiveTime::from_hms_opt(9, 30, 0).unwrap());
    (target_time - session_open).max(Duration::minutes(15))
}

/// Extract an OTM/ATM reference implied volatility from an existing [`IVSurface`]
/// without modifying `iv_surface_builder.rs`.
///
/// Only OTM/ATM points (`K/S >= 1` for calls, `K/S <= 1` for puts) are used so noisy
/// deep-ITM prints cannot corrupt the delta-1 classification.
fn reference_otm_atm_iv(surface: &IVSurface, expiration: NaiveDate) -> Option<f64> {
    let otm_or_atm: Vec<_> = surface
        .points()
        .iter()
        .filter(|p| {
            if !p.iv.is_finite() || p.iv <= 0.0 {
                return false;
            }
            let m = p.moneyness();
            if p.is_call {
                m >= 1.0 - 1e-6
            } else {
                m <= 1.0 + 1e-6
            }
        })
        .collect();

    if otm_or_atm.is_empty() {
        return None;
    }

    // Prefer exact target expiration; otherwise pick nearest expiration with OTM/ATM points.
    let target_exp = if otm_or_atm.iter().any(|p| p.expiration == expiration) {
        expiration
    } else {
        otm_or_atm
            .iter()
            .min_by_key(|p| (p.expiration - expiration).num_days().abs())?
            .expiration
    };

    let mut candidates: Vec<(f64, f64)> = otm_or_atm
        .into_iter()
        .filter(|p| p.expiration == target_exp)
        .map(|p| ((p.moneyness() - 1.0).abs(), p.iv))
        .collect();

    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut ivs: Vec<f64> = candidates.into_iter().take(3).map(|(_, iv)| iv).collect();
    ivs.sort_by(|a, b| a.total_cmp(b));
    let mid = ivs.len() / 2;
    if ivs.len() % 2 == 1 {
        Some(ivs[mid])
    } else {
        Some(0.5 * (ivs[mid - 1] + ivs[mid]))
    }
}

/// Attempt to price a deep-ITM delta-1 contract via discounted intrinsic outside `iv_surface_builder`.
///
/// Returns `None` when `policy == DeepItmPolicy::Off`, when the contract is not strictly ITM,
/// when no OTM/ATM reference IV exists on `iv_surface`, or when `|Δ_ref| < DEEP_ITM_DELTA_THRESHOLD`.
pub fn try_price_deep_itm(
    policy: DeepItmPolicy,
    contract: &DeepItmContract,
    iv_surface: Option<&IVSurface>,
) -> Option<Result<LegPricing, PricingError>> {
    if policy == DeepItmPolicy::Off {
        return None;
    }
    let is_call = contract.option_type == CallPut::Call;
    let is_itm = if is_call {
        contract.spot > contract.strike
    } else {
        contract.strike > contract.spot
    };
    if !is_itm || contract.spot <= 0.0 || contract.strike <= 0.0 || contract.ttm <= 0.0 {
        return None;
    }

    let surface = iv_surface?;
    let sigma_ref = reference_otm_atm_iv(surface, contract.expiration)?;
    let ref_delta = bs_delta(
        contract.spot,
        contract.strike,
        contract.ttm,
        sigma_ref,
        is_call,
        contract.risk_free_rate,
    )
    .abs();
    if ref_delta < DEEP_ITM_DELTA_THRESHOLD {
        return None;
    }

    let discount = (-contract.risk_free_rate * contract.ttm).exp();
    let intrinsic = if is_call {
        (contract.spot - contract.strike * discount).max(0.0)
    } else {
        (contract.strike * discount - contract.spot).max(0.0)
    };
    let price = match Decimal::try_from(intrinsic) {
        Ok(d) => d,
        Err(_) => {
            return Some(Err(PricingError::InvalidPrice(format!(
                "deep-ITM discounted intrinsic price: {intrinsic}"
            ))));
        }
    };

    let greeks = Greeks {
        delta: if is_call { 1.0 } else { -1.0 },
        gamma: 0.0,
        theta: if is_call {
            -contract.risk_free_rate * contract.strike * discount / YEAR_DAYS
        } else {
            contract.risk_free_rate * contract.strike * discount / YEAR_DAYS
        },
        vega: 0.0,
        rho: if is_call {
            contract.strike * contract.ttm * discount * 0.01
        } else {
            -contract.strike * contract.ttm * discount * 0.01
        },
    };

    debug!(
        strike = contract.strike,
        expiration = %contract.expiration,
        is_call = is_call,
        spot = contract.spot,
        ttm = contract.ttm,
        sigma_ref = sigma_ref,
        ref_delta = ref_delta,
        intrinsic = intrinsic,
        "Deep-ITM delta-1 condition triggered; pricing via discounted intrinsic"
    );

    Some(Ok(LegPricing {
        price,
        iv: None,
        greeks: Some(greeks),
        expiration: contract.expiration,
        source: PriceSource::Surface,
        conditions: vec![PricingConditionTag::DeepItmIntrinsic],
    }))
}

/// Opt-in opposite-type IV surface lookup (put-call parity in IV space).
pub fn try_opposite_type_iv_fallback(
    policy: MissingQuotePolicy,
    iv_surface: Option<&IVSurface>,
    pricing_provider: &dyn PricingIVProvider,
    strike: &Strike,
    expiration: NaiveDate,
    is_call: bool,
) -> Option<f64> {
    if policy != MissingQuotePolicy::OppositeTypeParity {
        return None;
    }
    iv_surface
        .and_then(|surface| pricing_provider.get_iv(surface, strike.value(), expiration, !is_call))
}

/// Apply the configured [`CalendarArbPolicy`] to a same-strike, same-type modeled calendar pair.
///
/// Checks total variance inversion (`σ₁²T₁ > σ₂²T₂`) and negative modeled calendar value
/// (`long_leg.price < short_leg.price`). Under default [`CalendarArbPolicy::Allow`], tags
/// [`PricingConditionTag::CalendarStaticArbDetected`] diagnostically with zero price mutation.
pub fn apply_calendar_arb_pair(
    policy: CalendarArbPolicy,
    pair: &CalendarArbPair<'_>,
    short_leg: &mut LegPricing,
    long_leg: &LegPricing,
    spread_conditions: &mut Vec<PricingConditionTag>,
) -> Result<(), PricingError> {
    if short_leg.expiration >= long_leg.expiration
        || pair.short_ttm <= 0.0
        || pair.long_ttm <= pair.short_ttm
    {
        return Ok(());
    }

    // Static calendar arbitrage diagnostics/policies apply to modeled spreads (at least one
    // leg not priced from an observed direct print).
    let has_modeled_leg =
        short_leg.source != PriceSource::Print || long_leg.source != PriceSource::Print;
    if !has_modeled_leg {
        return Ok(());
    }

    let variance_inverted = match (short_leg.iv, long_leg.iv) {
        (Some(iv_s), Some(iv_l)) if iv_s.is_finite() && iv_l.is_finite() => {
            iv_s * iv_s * pair.short_ttm > iv_l * iv_l * pair.long_ttm + 1e-12
        }
        _ => false,
    };
    let negative_value = long_leg.price < short_leg.price;

    if !variance_inverted && !negative_value {
        return Ok(());
    }

    match policy {
        CalendarArbPolicy::Allow => {
            debug!(
                symbol = pair.symbol,
                strike = pair.strike,
                short_expiry = %short_leg.expiration,
                long_expiry = %long_leg.expiration,
                short_iv = ?short_leg.iv,
                long_iv = ?long_leg.iv,
                short_price = %short_leg.price,
                long_price = %long_leg.price,
                variance_inverted = variance_inverted,
                negative_value = negative_value,
                "Calendar static arbitrage detected (Allow policy: diagnostic tag only)"
            );
            spread_conditions.push(PricingConditionTag::CalendarStaticArbDetected);
            normalize_conditions(spread_conditions);
            Ok(())
        }
        CalendarArbPolicy::Reject => Err(PricingError::CalendarStaticArbitrage {
            symbol: pair.symbol.to_string(),
            strike: pair.strike,
            short_expiry: short_leg.expiration,
            long_expiry: long_leg.expiration,
            short_iv: short_leg.iv,
            long_iv: long_leg.iv,
            short_price: short_leg.price,
            long_price: long_leg.price,
        }),
        CalendarArbPolicy::Clamp => {
            let Some(long_iv) = long_leg.iv.filter(|v| v.is_finite() && *v > 0.0) else {
                return Err(PricingError::CalendarStaticArbitrage {
                    symbol: pair.symbol.to_string(),
                    strike: pair.strike,
                    short_expiry: short_leg.expiration,
                    long_expiry: long_leg.expiration,
                    short_iv: short_leg.iv,
                    long_iv: long_leg.iv,
                    short_price: short_leg.price,
                    long_price: long_leg.price,
                });
            };

            let clamped_short_iv = (long_iv * long_iv * pair.long_ttm / pair.short_ttm).sqrt();
            let is_call = pair.option_type == CallPut::Call;
            let repriced = bs_price(
                pair.spot,
                pair.strike,
                pair.short_ttm,
                clamped_short_iv,
                is_call,
                pair.risk_free_rate,
            )
            .ok_or_else(|| {
                PricingError::InvalidPrice(format!(
                    "calendar-clamped short price inputs invalid (spot={}, strike={}, ttm={}, iv={clamped_short_iv})",
                    pair.spot, pair.strike, pair.short_ttm
                ))
            })?;
            let repriced_price = Decimal::try_from(repriced).map_err(|_| {
                PricingError::InvalidPrice(format!("calendar-clamped short price: {repriced}"))
            })?;
            let repriced_greeks = bs_greeks(
                pair.spot,
                pair.strike,
                pair.short_ttm,
                clamped_short_iv,
                is_call,
                pair.risk_free_rate,
            );

            debug!(
                symbol = pair.symbol,
                strike = pair.strike,
                short_expiry = %short_leg.expiration,
                long_expiry = %long_leg.expiration,
                orig_short_iv = ?short_leg.iv,
                clamped_short_iv = clamped_short_iv,
                orig_short_price = %short_leg.price,
                clamped_short_price = %repriced_price,
                long_price = %long_leg.price,
                "Calendar static arbitrage clamped via Gatheral variance bound"
            );

            short_leg.price = repriced_price;
            short_leg.iv = Some(clamped_short_iv);
            short_leg.greeks = repriced_greeks;
            short_leg.source = PriceSource::Surface;
            short_leg
                .conditions
                .push(PricingConditionTag::CalendarStaticArbClamped);
            normalize_conditions(&mut short_leg.conditions);

            spread_conditions.push(PricingConditionTag::CalendarStaticArbClamped);
            normalize_conditions(spread_conditions);
            Ok(())
        }
    }
}

/// Apply [`CalendarArbPolicy`] to every same-strike, same-type short/long calendar pair in a
/// composite trade (covers `CalendarSpread` and `CalendarStraddle` uniformly).
pub fn apply_calendar_arb_to_composite(
    policy: CalendarArbPolicy,
    symbol: &str,
    trade_legs: &[(&OptionLeg, LegPosition)],
    leg_pricings: &mut [(LegPricing, LegPosition)],
    spot: f64,
    risk_free_rate: f64,
    ttm_for_expiry: impl Fn(NaiveDate) -> f64,
    extra_conditions: &mut Vec<PricingConditionTag>,
) -> Result<(), PricingError> {
    let n = trade_legs.len().min(leg_pricings.len());
    for short_idx in 0..n {
        let (short_meta, short_pos) = trade_legs[short_idx];
        if short_pos != LegPosition::Short {
            continue;
        }
        let long_idx = (0..n).find(|&idx| {
            let (long_meta, long_pos) = trade_legs[idx];
            long_pos == LegPosition::Long
                && long_meta.strike == short_meta.strike
                && long_meta.option_type == short_meta.option_type
                && long_meta.expiration > short_meta.expiration
        });
        let Some(long_idx) = long_idx else {
            continue;
        };

        let pair = CalendarArbPair {
            symbol,
            strike: short_meta.strike.into(),
            option_type: short_meta.option_type,
            spot,
            short_ttm: ttm_for_expiry(short_meta.expiration),
            long_ttm: ttm_for_expiry(trade_legs[long_idx].0.expiration),
            risk_free_rate,
        };
        let long_pricing_snapshot = leg_pricings[long_idx].0.clone();

        apply_calendar_arb_pair(
            policy,
            &pair,
            &mut leg_pricings[short_idx].0,
            &long_pricing_snapshot,
            extra_conditions,
        )?;
    }

    Ok(())
}

/// Price a trade via `pricer`, fetching the same-day chain/surface on demand ONLY if the primary
/// pass fails with `PricingError::InvalidIV` AND `MissingQuotePolicy::SameDaySameTypePrint` is enabled.
///
/// Zero extra repository I/O occurs when `missing_quote_policy` is `Error` or `OppositeTypeParity`,
/// or when the primary window succeeds.
pub async fn price_trade_with_same_day_fallback<Pr>(
    pricer: &Pr,
    trade: &Pr::Trade,
    input: SameDayPricingInput<'_>,
    options_repo: &dyn OptionsDataRepository,
    equity_repo: &dyn EquityDataRepository,
) -> Result<Pr::Pricing, PricingError>
where
    Pr: TradePricer + ?Sized,
{
    match pricer.price_with_surface(
        trade,
        input.chain,
        input.spot,
        input.timestamp,
        input.iv_surface,
    ) {
        Ok(pricing) => Ok(pricing),
        Err(PricingError::InvalidIV(orig_err))
            if pricer.condition_pricing().missing_quote_policy
                == MissingQuotePolicy::SameDaySameTypePrint =>
        {
            let lookback = same_day_session_lookback(input.timestamp);
            let same_day_chain = match options_repo
                .get_option_bars_at_time_within(input.symbol, input.timestamp, lookback)
                .await
            {
                Ok(chain) => chain,
                Err(RepositoryError::NotFound(_)) => {
                    return Err(PricingError::InvalidIV(orig_err));
                }
                Err(err) => {
                    return Err(PricingError::Repository(ReadFailure::new(
                        input.symbol,
                        input.timestamp,
                        err,
                    )));
                }
            };
            let same_day_surface =
                build_iv_surface_minute_aligned(&same_day_chain, equity_repo, input.symbol).await?;
            pricer.price_with_same_day_fallback(
                trade,
                input.chain,
                input.spot,
                input.timestamp,
                input.iv_surface,
                &same_day_chain,
                same_day_surface.as_ref(),
            )
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composite_pricer::{CalendarSpreadPricer, CompositePricer};
    use crate::spread_pricer::SpreadPricer;
    use chrono::TimeZone;
    use cs_analytics::IVPoint;
    use cs_domain::{CalendarSpread, ConditionPricingConfig, OptionLeg};
    use rust_decimal::prelude::ToPrimitive;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn iv_point(
        strike: f64,
        expiration: NaiveDate,
        iv: f64,
        spot: f64,
        is_call: bool,
        ts: DateTime<Utc>,
    ) -> IVPoint {
        IVPoint {
            strike: Decimal::try_from(strike).unwrap(),
            expiration,
            iv,
            timestamp: ts,
            underlying_price: Decimal::try_from(spot).unwrap(),
            is_call,
            contract_ticker: format!(
                "T{}{}{}",
                expiration.format("%y%m%d"),
                if is_call { "C" } else { "P" },
                strike as i64
            ),
        }
    }

    fn barrick_calendar() -> CalendarSpread {
        let strike = Strike::try_from(21.5).unwrap();
        CalendarSpread::new(
            OptionLeg::new("B".to_string(), strike, ymd(2025, 8, 8), CallPut::Call),
            OptionLeg::new("B".to_string(), strike, ymd(2025, 8, 15), CallPut::Call),
        )
        .unwrap()
    }

    /// Surface matching the Barrick Gold (`B`) 2025-08-07 19:55Z exit anomaly:
    /// deep-ITM 1-DTE call prints produce 131.54% IV at K=21.5 while OTM/ATM calls are ~40%,
    /// and 8-DTE call IV at K=21.5 is 39.56%.
    fn barrick_corrupted_surface(ts: DateTime<Utc>, spot: f64) -> IVSurface {
        let short_exp = ymd(2025, 8, 8);
        let long_exp = ymd(2025, 8, 15);
        let points = vec![
            // Corrupted deep-ITM 1-DTE calls (matching Part 1 audit)
            iv_point(18.5, short_exp, 1.45, spot, true, ts),
            iv_point(21.5, short_exp, 1.3154, spot, true, ts),
            // Clean OTM/ATM 1-DTE calls & puts
            iv_point(23.5, short_exp, 0.42, spot, true, ts),
            iv_point(24.0, short_exp, 0.40, spot, true, ts),
            iv_point(23.0, short_exp, 0.41, spot, false, ts),
            // Clean 8-DTE calls
            iv_point(21.5, long_exp, 0.3956, spot, true, ts),
            iv_point(23.5, long_exp, 0.39, spot, true, ts),
        ];
        IVSurface::new(
            points,
            "B".to_string(),
            ts,
            Decimal::try_from(spot).unwrap(),
        )
    }

    #[test]
    fn default_config_fails_loud_on_missing_same_type_quotes() {
        let ts = Utc.with_ymd_and_hms(2025, 7, 23, 19, 55, 0).unwrap();
        let exp = ymd(2025, 8, 15);
        let spot = 355.0;
        // Surface has ONLY a Put point (like HCA 2025-07-23 19:55Z)
        let surface = IVSurface::new(
            vec![iv_point(335.0, exp, 0.40, spot, false, ts)],
            "HCA".to_string(),
            ts,
            Decimal::try_from(spot).unwrap(),
        );
        let pricer = SpreadPricer::new(); // Default = MissingQuotePolicy::Error
        let provider = pricer
            .pricing_model()
            .to_provider_with_rate(pricer.risk_free_rate());
        let strike = Strike::try_from(360.0).unwrap();

        let err = pricer
            .price_leg(
                "HCA",
                &strike,
                exp,
                CallPut::Call,
                &[],
                spot,
                ts,
                Some(&surface),
                provider.as_ref(),
            )
            .unwrap_err();
        assert!(matches!(err, PricingError::InvalidIV(_)));
    }

    #[test]
    fn opposite_type_parity_prices_missing_call_and_emits_tag() {
        let ts = Utc.with_ymd_and_hms(2025, 7, 23, 19, 55, 0).unwrap();
        let exp = ymd(2025, 8, 15);
        let spot = 355.0;
        let surface = IVSurface::new(
            vec![iv_point(335.0, exp, 0.40, spot, false, ts)],
            "HCA".to_string(),
            ts,
            Decimal::try_from(spot).unwrap(),
        );
        let pricer = SpreadPricer::new().with_condition_pricing(ConditionPricingConfig {
            missing_quote_policy: MissingQuotePolicy::OppositeTypeParity,
            ..ConditionPricingConfig::default()
        });
        let provider = pricer
            .pricing_model()
            .to_provider_with_rate(pricer.risk_free_rate());
        let strike = Strike::try_from(360.0).unwrap();

        let leg = pricer
            .price_leg(
                "HCA",
                &strike,
                exp,
                CallPut::Call,
                &[],
                spot,
                ts,
                Some(&surface),
                provider.as_ref(),
            )
            .unwrap();
        assert_eq!(leg.source, PriceSource::Surface);
        assert_eq!(
            leg.conditions,
            vec![PricingConditionTag::OppositeTypeIvFallback]
        );
        assert!((leg.iv.unwrap() - 0.40).abs() < 1e-6);
        assert!(leg.price > Decimal::ZERO);
    }

    #[test]
    fn same_day_same_type_fallback_prices_missing_call_and_emits_tag() {
        let ts = Utc.with_ymd_and_hms(2025, 7, 23, 19, 55, 0).unwrap();
        let short_exp = ymd(2025, 8, 15);
        let long_exp = ymd(2025, 9, 19);
        let spot = 355.0;
        // Primary 15m surface has only a put
        let primary_surface = IVSurface::new(
            vec![iv_point(335.0, short_exp, 0.40, spot, false, ts)],
            "HCA".to_string(),
            ts,
            Decimal::try_from(spot).unwrap(),
        );
        // Earlier same-day surface has same-type calls
        let earlier = Utc.with_ymd_and_hms(2025, 7, 23, 19, 28, 0).unwrap();
        let same_day_surface = IVSurface::new(
            vec![
                iv_point(360.0, short_exp, 0.34, spot, true, earlier),
                iv_point(360.0, long_exp, 0.31, spot, true, earlier),
            ],
            "HCA".to_string(),
            earlier,
            Decimal::try_from(spot).unwrap(),
        );
        let spread = CalendarSpread::new(
            OptionLeg::new(
                "HCA".into(),
                Strike::try_from(360.0).unwrap(),
                short_exp,
                CallPut::Call,
            ),
            OptionLeg::new(
                "HCA".into(),
                Strike::try_from(360.0).unwrap(),
                long_exp,
                CallPut::Call,
            ),
        )
        .unwrap();

        let pricer = CalendarSpreadPricer(CompositePricer::default().with_condition_pricing(
            ConditionPricingConfig {
                missing_quote_policy: MissingQuotePolicy::SameDaySameTypePrint,
                ..ConditionPricingConfig::default()
            },
        ));
        // Primary pass fails loudly so caller fetches same-day surface on demand
        assert!(pricer
            .price_with_surface(&spread, &[], spot, ts, Some(&primary_surface))
            .is_err());

        // Fallback pass succeeds using same-day same-type calls and emits exact tag
        let priced = pricer
            .price_with_same_day_fallback(
                &spread,
                &[],
                spot,
                ts,
                Some(&primary_surface),
                &[],
                Some(&same_day_surface),
            )
            .unwrap();
        assert_eq!(
            priced.conditions,
            vec![PricingConditionTag::SameDaySameTypeFallback]
        );
        assert!(priced.net_cost > Decimal::ZERO);
    }

    #[test]
    fn barrick_deep_itm_default_allow_preserves_price_and_tags_arb_detected() {
        let ts = Utc.with_ymd_and_hms(2025, 8, 7, 19, 55, 0).unwrap();
        let spot = 23.165;
        let spread = barrick_calendar();
        let surface = barrick_corrupted_surface(ts, spot);

        // Default config: DeepItmPolicy::Off, CalendarArbPolicy::Allow
        let pricer = CalendarSpreadPricer(CompositePricer::default());
        let priced = pricer
            .price_with_surface(&spread, &[], spot, ts, Some(&surface))
            .unwrap();

        // Short leg keeps corrupted 131.54% IV -> inverted negative net_cost (zero price mutation)
        assert!(
            priced.net_cost < Decimal::ZERO,
            "default Allow must not mutate price"
        );
        assert_eq!(
            priced.conditions,
            vec![PricingConditionTag::CalendarStaticArbDetected]
        );
    }

    #[test]
    fn barrick_deep_itm_intrinsic_prices_short_leg_cleanly_and_leaves_long_on_surface() {
        let ts = Utc.with_ymd_and_hms(2025, 8, 7, 19, 55, 0).unwrap();
        let spot = 23.165;
        let spread = barrick_calendar();
        let surface = barrick_corrupted_surface(ts, spot);

        let pricer = CalendarSpreadPricer(CompositePricer::default().with_condition_pricing(
            ConditionPricingConfig {
                deep_itm_policy: DeepItmPolicy::IntrinsicDeltaOne,
                ..ConditionPricingConfig::default()
            },
        ));
        let priced = pricer
            .price_with_surface(&spread, &[], spot, ts, Some(&surface))
            .unwrap();

        let short = &priced.legs[0].0;
        let long = &priced.legs[1].0;

        // Short 1-DTE leg priced via discounted intrinsic (~$1.668/sh), tagged DeepItmIntrinsic
        let short_px = short.price.to_f64().unwrap();
        assert!(
            (short_px - 1.668).abs() < 0.005,
            "expected ~$1.668 discounted intrinsic, got {short_px}"
        );
        assert_eq!(short.iv, None);
        assert_eq!(short.greeks.unwrap().delta, 1.0);
        assert_eq!(short.greeks.unwrap().gamma, 0.0);
        assert_eq!(short.greeks.unwrap().vega, 0.0);
        assert_eq!(
            short.conditions,
            vec![PricingConditionTag::DeepItmIntrinsic]
        );

        // Long 8-DTE leg (ref delta ~0.907 < 0.95) stays on surface with 39.56% IV
        assert!(long.conditions.is_empty());
        assert!((long.iv.unwrap() - 0.3956).abs() < 1e-6);

        // Calendar exit value is positive (~$0.08/sh = ~$8/ctr) with no arb inversion
        assert!(priced.net_cost > Decimal::ZERO);
        assert_eq!(
            priced.conditions,
            vec![PricingConditionTag::DeepItmIntrinsic]
        );
    }

    #[test]
    fn calendar_arb_reject_returns_explicit_error() {
        let ts = Utc.with_ymd_and_hms(2025, 8, 7, 19, 55, 0).unwrap();
        let spot = 23.165;
        let spread = barrick_calendar();
        let surface = barrick_corrupted_surface(ts, spot);

        let pricer = CalendarSpreadPricer(CompositePricer::default().with_condition_pricing(
            ConditionPricingConfig {
                calendar_arb_policy: CalendarArbPolicy::Reject,
                ..ConditionPricingConfig::default()
            },
        ));
        let err = pricer
            .price_with_surface(&spread, &[], spot, ts, Some(&surface))
            .unwrap_err();
        assert!(matches!(err, PricingError::CalendarStaticArbitrage { .. }));
    }

    #[test]
    fn calendar_arb_clamp_eliminates_negative_value_and_emits_tag() {
        let ts = Utc.with_ymd_and_hms(2025, 8, 7, 19, 55, 0).unwrap();
        let spot = 23.165;
        let spread = barrick_calendar();
        let surface = barrick_corrupted_surface(ts, spot);

        let pricer = CalendarSpreadPricer(CompositePricer::default().with_condition_pricing(
            ConditionPricingConfig {
                calendar_arb_policy: CalendarArbPolicy::Clamp,
                ..ConditionPricingConfig::default()
            },
        ));
        let priced = pricer
            .price_with_surface(&spread, &[], spot, ts, Some(&surface))
            .unwrap();

        assert!(
            priced.net_cost >= Decimal::ZERO,
            "clamped calendar must be non-negative, got {}",
            priced.net_cost
        );
        assert_eq!(
            priced.conditions,
            vec![PricingConditionTag::CalendarStaticArbClamped]
        );
        let short_iv = priced.legs[0].0.iv.unwrap();
        assert!(
            short_iv < 1.3154,
            "short IV should be clamped below 131.54%"
        );
    }

    #[test]
    fn sticky_strike_respects_missing_quote_policy_and_tags_opposite_type_fallback() {
        let ts = Utc.with_ymd_and_hms(2025, 7, 23, 19, 55, 0).unwrap();
        let exp = ymd(2025, 8, 15);
        let spot = 355.0;
        let surface = IVSurface::new(
            vec![iv_point(335.0, exp, 0.40, spot, false, ts)],
            "HCA".to_string(),
            ts,
            Decimal::try_from(spot).unwrap(),
        );
        let strike = Strike::try_from(360.0).unwrap();

        let default_pricer =
            SpreadPricer::new().with_pricing_model(cs_analytics::PricingModel::StickyStrike);
        let default_provider = default_pricer
            .pricing_model()
            .to_provider_with_rate(default_pricer.risk_free_rate());
        let err = default_pricer
            .price_leg(
                "HCA",
                &strike,
                exp,
                CallPut::Call,
                &[],
                spot,
                ts,
                Some(&surface),
                default_provider.as_ref(),
            )
            .unwrap_err();
        assert!(matches!(err, PricingError::InvalidIV(_)));

        let opt_in_pricer = SpreadPricer::new()
            .with_pricing_model(cs_analytics::PricingModel::StickyStrike)
            .with_condition_pricing(ConditionPricingConfig {
                missing_quote_policy: MissingQuotePolicy::OppositeTypeParity,
                ..ConditionPricingConfig::default()
            });
        let opt_in_provider = opt_in_pricer
            .pricing_model()
            .to_provider_with_rate(opt_in_pricer.risk_free_rate());
        let leg = opt_in_pricer
            .price_leg(
                "HCA",
                &strike,
                exp,
                CallPut::Call,
                &[],
                spot,
                ts,
                Some(&surface),
                opt_in_provider.as_ref(),
            )
            .unwrap();
        assert_eq!(leg.source, PriceSource::Surface);
        assert_eq!(
            leg.conditions,
            vec![PricingConditionTag::OppositeTypeIvFallback]
        );
    }

    #[tokio::test]
    async fn same_day_fallback_storage_error_is_not_masked_as_invalid_iv() {
        use cs_domain::testing::{FaultInjectingOptionsRepo, StubEquityRepo, StubOptionsRepo};
        use cs_domain::RepositoryError;

        let ts = Utc.with_ymd_and_hms(2025, 7, 23, 19, 55, 0).unwrap();
        let short_exp = ymd(2025, 8, 15);
        let long_exp = ymd(2025, 9, 19);
        let spot = 355.0;
        let primary_surface = IVSurface::new(
            vec![iv_point(335.0, short_exp, 0.40, spot, false, ts)],
            "HCA".to_string(),
            ts,
            Decimal::try_from(spot).unwrap(),
        );
        let spread = CalendarSpread::new(
            OptionLeg::new(
                "HCA".into(),
                Strike::try_from(360.0).unwrap(),
                short_exp,
                CallPut::Call,
            ),
            OptionLeg::new(
                "HCA".into(),
                Strike::try_from(360.0).unwrap(),
                long_exp,
                CallPut::Call,
            ),
        )
        .unwrap();
        let pricer = CalendarSpreadPricer(CompositePricer::default().with_condition_pricing(
            ConditionPricingConfig {
                missing_quote_policy: MissingQuotePolicy::SameDaySameTypePrint,
                ..ConditionPricingConfig::default()
            },
        ));
        let options_repo = FaultInjectingOptionsRepo::new(StubOptionsRepo::new())
            .fail_at_time_within(|_, _, _| {
                Some(RepositoryError::Storage("corrupt same-day".into()))
            });
        let equity_repo = StubEquityRepo::constant_spot(Decimal::from(355));

        let err = price_trade_with_same_day_fallback(
            &pricer,
            &spread,
            SameDayPricingInput {
                symbol: "HCA",
                chain: &[],
                spot,
                timestamp: ts,
                iv_surface: Some(&primary_surface),
            },
            &options_repo,
            &equity_repo,
        )
        .await
        .unwrap_err();

        assert!(
            matches!(
                err,
                PricingError::Repository(ReadFailure {
                    source: RepositoryError::Storage(_),
                    ..
                })
            ),
            "expected PricingError::Repository(Storage), got {err:?}"
        );
        assert!(err.to_string().contains("HCA"), "{err}");
        assert!(err.to_string().contains("corrupt same-day"), "{err}");

        // NotFound still collapses to InvalidIV
        let nf_repo = FaultInjectingOptionsRepo::new(StubOptionsRepo::new());
        let nf_err = price_trade_with_same_day_fallback(
            &pricer,
            &spread,
            SameDayPricingInput {
                symbol: "HCA",
                chain: &[],
                spot,
                timestamp: ts,
                iv_surface: Some(&primary_surface),
            },
            &nf_repo,
            &equity_repo,
        )
        .await
        .unwrap_err();
        assert!(matches!(nf_err, PricingError::InvalidIV(_)), "{nf_err:?}");

        // Surface spot Storage error during same-day fallback propagates as PricingError::Repository
        let earlier = ts - Duration::minutes(10);
        let chain_repo = StubOptionsRepo::new().with_at_time_within(move |_, _, _| {
            Ok(vec![OptionBar {
                strike: 360.0,
                expiration: short_exp,
                option_type: CallPut::Call,
                close: Some(8.0),
                timestamp: Some(earlier),
            }])
        });
        let bad_eq = cs_domain::testing::FaultInjectingEquityRepo::new(equity_repo).fail_spot(
            move |_, t| (t == earlier).then(|| RepositoryError::Storage("corrupt eq".into())),
        );
        let spot_err = price_trade_with_same_day_fallback(
            &pricer,
            &spread,
            SameDayPricingInput {
                symbol: "HCA",
                chain: &[],
                spot,
                timestamp: ts,
                iv_surface: Some(&primary_surface),
            },
            &chain_repo,
            &bad_eq,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(
                spot_err,
                PricingError::Repository(ReadFailure {
                    time,
                    source: RepositoryError::Storage(_),
                    ..
                }) if time == earlier
            ),
            "{spot_err:?}"
        );
    }
}
