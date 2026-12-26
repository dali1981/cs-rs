//! ExecutableTrade implementation for `StructuredTrade -> StructuredTradeResult`.

use chrono::NaiveDate;
use cs_domain::entities::cost_impls::pnl_pct_on;
use cs_domain::trade::{CompositeTrade, LegPosition};
use cs_domain::{
    EarningsEvent, FailureReason, LegExecutionRecord, LegSources, MarginCalculator, StructureKind,
    StructuredTrade, StructuredTradeResult, SurfaceFeatureSnapshot, TradeDirection, TradeType,
    CONTRACT_MULTIPLIER,
};
use cs_pricing::composite_pricer::{CompositePricing, StructuredTradePricer};
use finq_core::OptionType;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use super::traits::ExecutableTrade;
use super::types::{ExecutionConfig, ExecutionError, SimulationOutput};
use crate::attribution::LegAttributionCalculator;

/// Validate entry pricing including direction-specific cash-flow sign.
///
/// `Long` vehicles must pay a strictly positive debit (`net_cost > 0`), and
/// `Short` vehicles must receive a strictly negative net cost (`net_cost < 0`).
pub fn validate_structured_entry(
    trade: &StructuredTrade,
    pricing: &CompositePricing,
    config: &ExecutionConfig,
) -> Result<(), ExecutionError> {
    if pricing.legs.len() != trade.legs.len() {
        return Err(ExecutionError::InvalidSpread(format!(
            "Structured trade leg count mismatch for {}: priced {} vs trade {}",
            trade.vehicle_id,
            pricing.legs.len(),
            trade.legs.len()
        )));
    }

    <StructuredTrade as ExecutableTrade>::validate_entry(pricing, config)?;

    match trade.direction {
        TradeDirection::Long if pricing.net_cost <= Decimal::ZERO => {
            Err(ExecutionError::InvalidSpread(format!(
                "Invalid long {} entry: net_cost={} (expected positive debit)",
                trade.vehicle_id, pricing.net_cost
            )))
        }
        TradeDirection::Short if pricing.net_cost >= Decimal::ZERO => {
            Err(ExecutionError::InvalidSpread(format!(
                "Invalid short {} entry: net_cost={} (expected negative credit)",
                trade.vehicle_id, pricing.net_cost
            )))
        }
        _ => Ok(()),
    }
}

fn capital_required_per_contract(
    trade: &StructuredTrade,
    entry_pricing: &CompositePricing,
    entry_net_cost: Decimal,
    theoretical_max_loss: Option<Decimal>,
    entry_spot: f64,
) -> Option<Decimal> {
    let calc = MarginCalculator::default();
    let mult = Decimal::from(CONTRACT_MULTIPLIER);

    if entry_net_cost >= Decimal::ZERO {
        let required = match theoretical_max_loss {
            Some(ml) => entry_net_cost.max(ml),
            None => entry_net_cost,
        };
        return Some(calc.debit_spread_margin(required));
    }

    let credit = entry_net_cost.abs();

    if trade.structure_kind == StructureKind::IronButterfly {
        if let Some(wing_width) = trade.wing_width_abs {
            return Some(calc.iron_butterfly_margin(credit, wing_width * mult));
        }
    }

    if let Some(max_loss) = theoretical_max_loss {
        return Some(calc.credit_spread_margin(credit, max_loss + credit));
    }

    if !entry_spot.is_finite() || entry_spot <= 0.0 {
        return None;
    }
    let spot_dec = Decimal::try_from(entry_spot)
        .ok()
        .filter(|s| *s > Decimal::ZERO)?;

    if trade.legs.len() != entry_pricing.legs.len() {
        return None;
    }

    match trade.structure_kind {
        StructureKind::Straddle if trade.legs.len() == 2 => {
            let mut call_prem = None;
            let mut put_prem = None;
            let mut strike = None;
            for ((leg, _), (lp, _)) in trade.legs.iter().zip(entry_pricing.legs.iter()) {
                strike.get_or_insert(leg.strike.value());
                match leg.option_type {
                    OptionType::Call => call_prem = Some(lp.price),
                    OptionType::Put => put_prem = Some(lp.price),
                }
            }
            match (call_prem, put_prem, strike) {
                (Some(c), Some(p), Some(k)) => {
                    Some(calc.short_straddle_margin(c, p, spot_dec, k) * mult)
                }
                _ => None,
            }
        }
        StructureKind::Strangle if trade.legs.len() == 2 => {
            let mut call_leg = None;
            let mut put_leg = None;
            for ((leg, _), (lp, _)) in trade.legs.iter().zip(entry_pricing.legs.iter()) {
                match leg.option_type {
                    OptionType::Call => call_leg = Some((lp.price, leg.strike.value())),
                    OptionType::Put => put_leg = Some((lp.price, leg.strike.value())),
                }
            }
            match (call_leg, put_leg) {
                (Some((cp, ck)), Some((pp, pk))) => {
                    let c_margin = calc.naked_short_equity_margin(cp, spot_dec, ck, true);
                    let p_margin = calc.naked_short_equity_margin(pp, spot_dec, pk, false);
                    Some((c_margin + pp).max(p_margin + cp) * mult)
                }
                _ => None,
            }
        }
        StructureKind::Calendar | StructureKind::CalendarStraddle => {
            let short_legs: Vec<_> = trade
                .legs
                .iter()
                .zip(entry_pricing.legs.iter())
                .filter(|((_, pos), _)| *pos == LegPosition::Short)
                .map(|((leg, _), (lp, _))| (lp.price, leg.strike.value(), leg.option_type))
                .collect();
            if short_legs.is_empty() {
                return None;
            }
            if short_legs.len() == 2 {
                let c = short_legs.iter().find(|(_, _, t)| *t == OptionType::Call);
                let p = short_legs.iter().find(|(_, _, t)| *t == OptionType::Put);
                if let (Some((cp, ck, _)), Some((pp, pk, _))) = (c, p) {
                    let c_margin = calc.naked_short_equity_margin(*cp, spot_dec, *ck, true);
                    let p_margin = calc.naked_short_equity_margin(*pp, spot_dec, *pk, false);
                    return Some((c_margin + *pp).max(p_margin + *cp) * mult);
                }
            }
            Some(
                short_legs
                    .into_iter()
                    .map(|(prem, k, opt)| {
                        calc.naked_short_equity_margin(prem, spot_dec, k, opt == OptionType::Call)
                    })
                    .sum::<Decimal>()
                    * mult,
            )
        }
        _ => None,
    }
}

fn has_static_arb_violation(
    trade: &StructuredTrade,
    entry_net_cost_per_share: Decimal,
    entry_net_cost: Decimal,
    exit_net_cost: Decimal,
    gross_pnl: Decimal,
    theoretical_max_loss: Option<Decimal>,
) -> bool {
    if trade.is_multi_expiry() {
        // Deep-ITM European put calendars with r > 0 can validly satisfy P(K, T2) < P(K, T1)
        // (and ultra-deep ITM puts inside a calendar straddle can carry negative time spread too).
        // On real-market dividend-paying stocks even call calendars can invert, so restrict
        // sign-based static-arb flagging to pure call calendars (exact no-arb at q == 0) and
        // keep CalendarStraddle out of false-positive static-arb flags.
        let check_sign = trade.structure_kind == StructureKind::Calendar
            && trade.option_type == OptionType::Call;
        if !check_sign {
            return false;
        }
        return match trade.direction {
            TradeDirection::Long => {
                entry_net_cost <= Decimal::ZERO || exit_net_cost < Decimal::ZERO
            }
            TradeDirection::Short => {
                entry_net_cost >= Decimal::ZERO || exit_net_cost > Decimal::ZERO
            }
        };
    }

    let riskless_entry = trade
        .unclamped_min_terminal_pnl_per_share(entry_net_cost_per_share)
        .is_some_and(|min_pnl| min_pnl > Decimal::ZERO);
    let dominated_entry = trade
        .unclamped_max_terminal_pnl_per_share(entry_net_cost_per_share)
        .is_some_and(|max_pnl| max_pnl < Decimal::ZERO);
    let exceeded_max_loss = theoretical_max_loss.is_some_and(|ml| gross_pnl < -ml - Decimal::ONE);
    let inverted_exit = match trade.direction {
        TradeDirection::Long => {
            trade
                .unclamped_min_terminal_pnl_per_share(Decimal::ZERO)
                .is_some_and(|min_payoff| min_payoff >= Decimal::ZERO)
                && exit_net_cost < Decimal::ZERO
        }
        TradeDirection::Short => {
            trade
                .unclamped_max_terminal_pnl_per_share(Decimal::ZERO)
                .is_some_and(|max_payoff| max_payoff <= Decimal::ZERO)
                && exit_net_cost > Decimal::ZERO
        }
    };

    riskless_entry || dominated_entry || exceeded_max_loss || inverted_exit
}

fn vega_breakdown(
    entry_pricing: &CompositePricing,
    front_expiry: NaiveDate,
    back_expiry: Option<NaiveDate>,
    entry_date: NaiveDate,
) -> (Option<f64>, Option<f64>, Option<f64>) {
    let mut front_sum = 0.0;
    let mut back_sum = 0.0;
    let mut weighted_sum = 0.0;
    let mut front_count = 0usize;
    let mut back_count = 0usize;
    let mut front_complete = true;
    let mut back_complete = true;
    let mut all_complete = !entry_pricing.legs.is_empty();

    for (leg_pricing, pos) in &entry_pricing.legs {
        let vega = leg_pricing
            .greeks
            .as_ref()
            .map(|g| g.vega)
            .filter(|v| v.is_finite());
        let is_front = leg_pricing.expiration == front_expiry;
        let is_back = back_expiry == Some(leg_pricing.expiration);

        if is_front {
            front_count += 1;
        } else if is_back {
            back_count += 1;
        }

        let Some(v) = vega else {
            if is_front {
                front_complete = false;
            } else if is_back {
                back_complete = false;
            }
            all_complete = false;
            continue;
        };

        let signed_vega = v * pos.sign();
        if is_front {
            front_sum += signed_vega;
        } else if is_back {
            back_sum += signed_vega;
        }
        if back_expiry.is_some() {
            let dte = (leg_pricing.expiration - entry_date).num_days().max(1) as f64;
            weighted_sum += signed_vega * (30.0 / dte).sqrt();
        }
    }

    let front_vega =
        (front_count > 0 && front_complete && front_sum.is_finite()).then_some(front_sum);
    let back_vega = (back_count > 0 && back_complete && back_sum.is_finite()).then_some(back_sum);
    let weighted_vega =
        (back_expiry.is_some() && all_complete && weighted_sum.is_finite()).then_some(weighted_sum);
    (front_vega, back_vega, weighted_vega)
}

fn finite_opt(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}

impl ExecutableTrade for StructuredTrade {
    type Pricer = StructuredTradePricer;
    type Pricing = CompositePricing;
    type Result = StructuredTradeResult;

    fn symbol(&self) -> &str {
        CompositeTrade::symbol(self)
    }

    /// Fallback static trade type required by `ExecutableTrade`; `execute_priced_trade`
    /// and the matrix runner call `instance_trade_type()` for exact per-structure costs.
    fn trade_type() -> TradeType {
        TradeType::IronButterfly
    }

    fn instance_trade_type(&self) -> TradeType {
        StructuredTrade::trade_type(self)
    }

    fn validate_entry(
        pricing: &CompositePricing,
        config: &ExecutionConfig,
    ) -> Result<(), ExecutionError> {
        if let Some(max_iv) = config.max_leg_iv {
            for (idx, (leg, _)) in pricing.legs.iter().enumerate() {
                if let Some(iv) = leg.iv {
                    if !iv.is_finite() {
                        return Err(ExecutionError::InvalidSpread(format!(
                            "leg {idx} IV is non-finite ({iv})"
                        )));
                    }
                    if iv > max_iv {
                        return Err(ExecutionError::InvalidSpread(format!(
                            "leg {idx} IV above max_leg_iv: {:.1}% > {:.1}% (unreliable pricing)",
                            iv * 100.0,
                            max_iv * 100.0
                        )));
                    }
                }
            }
        }

        if pricing.net_cost == Decimal::ZERO {
            return Err(ExecutionError::InvalidSpread(
                "Entry net_cost cannot be zero".to_string(),
            ));
        }

        if pricing.net_cost.abs() < config.min_entry_cost {
            return Err(ExecutionError::InvalidSpread(format!(
                "Entry |net_cost| too small: |{}| < {}",
                pricing.net_cost, config.min_entry_cost
            )));
        }

        Ok(())
    }

    fn to_result(
        &self,
        entry_pricing: CompositePricing,
        exit_pricing: CompositePricing,
        output: &SimulationOutput,
        event: Option<&EarningsEvent>,
    ) -> StructuredTradeResult {
        let mult = Decimal::from(CONTRACT_MULTIPLIER);
        let entry_net_cost = entry_pricing.net_cost * mult;
        let exit_net_cost = exit_pricing.net_cost * mult;
        let gross_pnl = exit_net_cost - entry_net_cost;
        let theoretical_max_loss = self
            .theoretical_max_loss_per_share(entry_pricing.net_cost)
            .map(|ml| ml * mult);
        let capital_required_val = capital_required_per_contract(
            self,
            &entry_pricing,
            entry_net_cost,
            theoretical_max_loss,
            output.entry_spot,
        );
        let has_arb = has_static_arb_violation(
            self,
            entry_pricing.net_cost,
            entry_net_cost,
            exit_net_cost,
            gross_pnl,
            theoretical_max_loss,
        );
        let pnl_pct = pnl_pct_on(gross_pnl, entry_net_cost);
        let ret_on_max_loss_pct = theoretical_max_loss
            .filter(|ml| *ml > Decimal::ZERO)
            .map(|ml| gross_pnl / ml * Decimal::from(100));

        let front_expiry = self.front_expiry();
        let back_expiry = self.back_expiry();
        let is_0dte_exit = front_expiry.is_some_and(|exp| exp == output.exit_time.date_naive());

        let all_have_finite_greeks = !entry_pricing.legs.is_empty()
            && entry_pricing.legs.iter().all(|(l, _)| {
                l.greeks.as_ref().is_some_and(|g| {
                    g.delta.is_finite()
                        && g.gamma.is_finite()
                        && g.theta.is_finite()
                        && g.vega.is_finite()
                })
            });
        let (net_delta, net_gamma, net_theta, net_vega) = if all_have_finite_greeks {
            (
                finite_opt(entry_pricing.net_delta),
                finite_opt(entry_pricing.net_gamma),
                finite_opt(entry_pricing.net_theta),
                finite_opt(entry_pricing.net_vega),
            )
        } else {
            (None, None, None, None)
        };
        let spot_valid = output.entry_spot.is_finite() && output.entry_spot > 0.0;
        let gamma_1pct_delta_drift = if spot_valid {
            net_gamma.map(|g| g.abs() * output.entry_spot * 0.01)
        } else {
            None
        };
        let vega_pct_spot = if spot_valid {
            net_vega.map(|v| v / output.entry_spot * 100.0)
        } else {
            None
        };
        let theta_pct_spot = if spot_valid {
            net_theta.map(|t| t / output.entry_spot * 100.0)
        } else {
            None
        };
        let (front_vega, back_vega, weighted_vega) = match front_expiry {
            Some(front) => vega_breakdown(
                &entry_pricing,
                front,
                back_expiry,
                output.entry_time.date_naive(),
            ),
            None => (None, None, None),
        };

        let wing_width_pct_spot = if spot_valid {
            self.wing_width_abs
                .and_then(|w| w.to_f64())
                .map(|wf| wf / output.entry_spot * 100.0)
        } else {
            None
        };
        let spot_ret_pct = if spot_valid && output.exit_spot.is_finite() {
            let ret = ((output.exit_spot - output.entry_spot) / output.entry_spot) * 100.0;
            ret.is_finite().then_some(ret)
        } else {
            None
        };

        let iv_entry = (entry_pricing.avg_iv.is_finite() && entry_pricing.avg_iv > 0.0)
            .then_some(entry_pricing.avg_iv);
        let iv_exit = (exit_pricing.avg_iv.is_finite() && exit_pricing.avg_iv > 0.0)
            .then_some(exit_pricing.avg_iv);
        let iv_change = match (iv_entry, iv_exit) {
            (Some(entry), Some(exit)) => Some(exit - entry),
            _ => None,
        };

        let (delta_pnl, gamma_pnl, theta_pnl, vega_pnl, unexplained_pnl) =
            LegAttributionCalculator::attribute_optional(
                CompositeTrade::symbol(self),
                &entry_pricing,
                &exit_pricing,
                output,
                gross_pnl,
            );

        let legs: Vec<LegExecutionRecord> = self
            .legs
            .iter()
            .zip(entry_pricing.legs.iter())
            .zip(exit_pricing.legs.iter())
            .map(|(((leg, pos), (ep, _)), (xp, _))| LegExecutionRecord {
                symbol: leg.symbol.clone(),
                strike: leg.strike,
                expiration: leg.expiration,
                option_type: leg.option_type,
                position: *pos,
                entry_price: ep.price,
                exit_price: xp.price,
                entry_iv: ep.iv,
                exit_iv: xp.iv,
                entry_source: Some(ep.source),
                exit_source: Some(xp.source),
            })
            .collect();

        StructuredTradeResult {
            signal_name: String::new(),
            vehicle_id: self.vehicle_id.clone(),
            structure_kind: self.structure_kind,
            direction: self.direction,
            option_type: self.option_type,
            symbol: CompositeTrade::symbol(self).to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            entry_time: output.entry_time,
            exit_time: output.exit_time,
            n_legs: self.legs.len(),
            center_strike: self.center_strike(),
            lower_strike: self.lower_strike(),
            upper_strike: self.upper_strike(),
            front_expiry,
            back_expiry,
            wing_width_abs: self.wing_width_abs,
            wing_width_pct_spot,
            is_asymmetric_wings: self.is_asymmetric_wings,
            surface_features: SurfaceFeatureSnapshot::default(),
            iv_entry,
            iv_exit,
            iv_change,
            spot_at_entry: output.entry_spot,
            spot_at_exit: output.exit_spot,
            spot_ret_pct,
            is_0dte_exit,
            entry_net_cost,
            exit_net_cost,
            capital_required_val,
            theoretical_max_loss,
            has_static_arb_violation: has_arb,
            entry_leg_sources: entry_pricing.leg_sources(),
            exit_leg_sources: exit_pricing.leg_sources(),
            entry_pricing_conditions: entry_pricing.conditions,
            exit_pricing_conditions: exit_pricing.conditions,
            entry_surface_time: output.entry_surface_time,
            exit_surface_time: Some(output.exit_surface_time),
            legs,
            net_delta,
            net_gamma,
            net_theta,
            net_vega,
            front_vega,
            back_vega,
            weighted_vega,
            gamma_1pct_delta_drift,
            vega_pct_spot,
            theta_pct_spot,
            gross_pnl,
            trading_costs: Decimal::ZERO,
            pnl: gross_pnl,
            pnl_pct,
            ret_on_max_loss_pct,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            cost_summary: None,
            position_attribution: None,
            bpr_timeline: None,
            daily_marks: None,
            delta_pnl,
            gamma_pnl,
            theta_pnl,
            vega_pnl,
            unexplained_pnl,
            success: true,
            failure_reason: None,
        }
    }

    fn to_failed_result(
        &self,
        output: &SimulationOutput,
        event: Option<&EarningsEvent>,
        error: ExecutionError,
    ) -> StructuredTradeResult {
        StructuredTradeResult {
            signal_name: String::new(),
            vehicle_id: self.vehicle_id.clone(),
            structure_kind: self.structure_kind,
            direction: self.direction,
            option_type: self.option_type,
            symbol: CompositeTrade::symbol(self).to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            entry_time: output.entry_time,
            exit_time: output.exit_time,
            n_legs: self.legs.len(),
            center_strike: self.center_strike(),
            lower_strike: self.lower_strike(),
            upper_strike: self.upper_strike(),
            front_expiry: self.front_expiry(),
            back_expiry: self.back_expiry(),
            wing_width_abs: self.wing_width_abs,
            wing_width_pct_spot: None,
            is_asymmetric_wings: self.is_asymmetric_wings,
            surface_features: SurfaceFeatureSnapshot::default(),
            iv_entry: None,
            iv_exit: None,
            iv_change: None,
            spot_at_entry: 0.0,
            spot_at_exit: 0.0,
            spot_ret_pct: None,
            is_0dte_exit: false,
            entry_net_cost: Decimal::ZERO,
            exit_net_cost: Decimal::ZERO,
            capital_required_val: None,
            theoretical_max_loss: None,
            has_static_arb_violation: false,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            entry_surface_time: None,
            exit_surface_time: None,
            legs: Vec::new(),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            front_vega: None,
            back_vega: None,
            weighted_vega: None,
            gamma_1pct_delta_drift: None,
            vega_pct_spot: None,
            theta_pct_spot: None,
            gross_pnl: Decimal::ZERO,
            trading_costs: Decimal::ZERO,
            pnl: Decimal::ZERO,
            pnl_pct: Decimal::ZERO,
            ret_on_max_loss_pct: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            cost_summary: None,
            position_attribution: None,
            bpr_timeline: None,
            daily_marks: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            success: false,
            failure_reason: Some(FailureReason::from(&error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use cs_analytics::Greeks;
    use cs_domain::{OptionLeg, PriceSource, Strike};
    use cs_pricing::LegPricing;

    fn dec(n: i64) -> Decimal {
        Decimal::from(n)
    }

    fn dec2(n: i64) -> Decimal {
        Decimal::new(n, 2)
    }

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn leg(strike: Decimal, exp: NaiveDate, opt: OptionType) -> OptionLeg {
        OptionLeg::new("TEST".to_string(), Strike::new(strike).unwrap(), exp, opt)
    }

    fn lp(price: Decimal, iv: Option<f64>, exp: NaiveDate, greeks: Option<Greeks>) -> LegPricing {
        LegPricing {
            price,
            iv,
            greeks,
            expiration: exp,
            source: PriceSource::Print,
            conditions: Vec::new(),
        }
    }

    fn greeks(delta: f64, gamma: f64, theta: f64, vega: f64) -> Greeks {
        Greeks {
            delta,
            gamma,
            theta,
            vega,
            rho: 0.0,
        }
    }

    #[test]
    fn validate_structured_entry_enforces_iv_cost_and_direction_sign() {
        let exp = ymd(2025, 3, 21);
        let trade_long = StructuredTrade::new(
            "iron-butterfly-long",
            StructureKind::IronButterfly,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec(100), exp, OptionType::Call), LegPosition::Long),
                (leg(dec(100), exp, OptionType::Put), LegPosition::Long),
                (leg(dec(110), exp, OptionType::Call), LegPosition::Short),
                (leg(dec(90), exp, OptionType::Put), LegPosition::Short),
            ],
            Some(dec(10)),
            false,
        )
        .unwrap();
        let trade_short = StructuredTrade::new(
            "iron-butterfly-short",
            StructureKind::IronButterfly,
            TradeDirection::Short,
            OptionType::Call,
            vec![
                (leg(dec(100), exp, OptionType::Call), LegPosition::Short),
                (leg(dec(100), exp, OptionType::Put), LegPosition::Short),
                (leg(dec(110), exp, OptionType::Call), LegPosition::Long),
                (leg(dec(90), exp, OptionType::Put), LegPosition::Long),
            ],
            Some(dec(10)),
            false,
        )
        .unwrap();

        let cfg = ExecutionConfig::for_iron_butterfly(Some(1.0)).with_min_entry_cost(dec2(50));

        let credit_px = CompositePricing::from_legs(vec![
            (lp(dec(4), Some(0.40), exp, None), LegPosition::Short),
            (lp(dec(4), Some(0.40), exp, None), LegPosition::Short),
            (lp(dec(1), Some(0.40), exp, None), LegPosition::Long),
            (lp(dec(1), Some(0.40), exp, None), LegPosition::Long),
        ]);
        assert!(validate_structured_entry(&trade_short, &credit_px, &cfg).is_ok());
        assert!(validate_structured_entry(&trade_long, &credit_px, &cfg).is_err());

        let debit_px = CompositePricing::from_legs(vec![
            (lp(dec(4), Some(0.40), exp, None), LegPosition::Long),
            (lp(dec(4), Some(0.40), exp, None), LegPosition::Long),
            (lp(dec(1), Some(0.40), exp, None), LegPosition::Short),
            (lp(dec(1), Some(0.40), exp, None), LegPosition::Short),
        ]);
        assert!(validate_structured_entry(&trade_long, &debit_px, &cfg).is_ok());
        assert!(validate_structured_entry(&trade_short, &debit_px, &cfg).is_err());

        // Zero net_cost rejected
        let zero_px = CompositePricing::from_legs(vec![
            (lp(dec(2), Some(0.40), exp, None), LegPosition::Short),
            (lp(dec(2), Some(0.40), exp, None), LegPosition::Short),
            (lp(dec(2), Some(0.40), exp, None), LegPosition::Long),
            (lp(dec(2), Some(0.40), exp, None), LegPosition::Long),
        ]);
        assert!(validate_structured_entry(&trade_short, &zero_px, &cfg).is_err());

        // High leg IV rejected
        let high_iv_px = CompositePricing::from_legs(vec![
            (lp(dec(4), Some(1.50), exp, None), LegPosition::Short),
            (lp(dec(4), Some(0.40), exp, None), LegPosition::Short),
            (lp(dec(1), Some(0.40), exp, None), LegPosition::Long),
            (lp(dec(1), Some(0.40), exp, None), LegPosition::Long),
        ]);
        assert!(validate_structured_entry(&trade_short, &high_iv_px, &cfg).is_err());
    }

    #[test]
    fn to_result_computes_greeks_margin_static_arb_and_calendar_weighted_vega() {
        let entry = chrono::Utc
            .with_ymd_and_hms(2025, 2, 10, 20, 55, 0)
            .unwrap();
        let front = ymd(2025, 2, 17); // 7 DTE
        let back = ymd(2025, 3, 19); // 37 DTE
        let exit_0dte = chrono::Utc
            .with_ymd_and_hms(2025, 2, 17, 15, 30, 0)
            .unwrap();

        let cal = StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec(100), front, OptionType::Call), LegPosition::Short),
                (leg(dec(100), back, OptionType::Call), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let cal_entry = CompositePricing::from_legs(vec![
            (
                lp(
                    dec(2),
                    Some(0.50),
                    front,
                    Some(greeks(0.5, 0.04, -0.10, 0.10)),
                ),
                LegPosition::Short,
            ),
            (
                lp(
                    dec(4),
                    Some(0.35),
                    back,
                    Some(greeks(0.52, 0.02, -0.05, 0.20)),
                ),
                LegPosition::Long,
            ),
        ]);
        let cal_exit = CompositePricing::from_legs(vec![
            (lp(dec2(50), Some(0.30), front, None), LegPosition::Short),
            (lp(dec(3), Some(0.30), back, None), LegPosition::Long),
        ]);
        let out = SimulationOutput::new(entry, exit_0dte, 100.0, 100.0, None, exit_0dte);
        let res = cal.to_result(cal_entry, cal_exit, &out, None);

        assert!(res.is_0dte_exit);
        assert_eq!(res.entry_net_cost, dec(200));
        assert_eq!(res.exit_net_cost, dec(250));
        assert_eq!(res.gross_pnl, dec(50));
        assert_eq!(res.capital_required_val, Some(dec(200)));
        assert_eq!(res.theoretical_max_loss, None);
        assert!(!res.has_static_arb_violation);
        assert!((res.front_vega.unwrap() - (-0.10)).abs() < 1e-12);
        assert!((res.back_vega.unwrap() - 0.20).abs() < 1e-12);
        let expected_wv = -0.10 * (30.0_f64 / 7.0).sqrt() + 0.20 * (30.0_f64 / 37.0).sqrt();
        assert!((res.weighted_vega.unwrap() - expected_wv).abs() < 1e-12);
        assert!((res.vega_pct_spot.unwrap() - 0.10).abs() < 1e-12);
        assert!((res.theta_pct_spot.unwrap() - 0.05).abs() < 1e-12);
        assert!((res.gamma_1pct_delta_drift.unwrap() - 0.02).abs() < 1e-12);
        assert_eq!(res.legs.len(), 2);

        // Short iron butterfly with impossible credit (> wing width) flags static arb.
        let ib = StructuredTrade::new(
            "iron-butterfly-short",
            StructureKind::IronButterfly,
            TradeDirection::Short,
            OptionType::Call,
            vec![
                (leg(dec(100), back, OptionType::Call), LegPosition::Short),
                (leg(dec(100), back, OptionType::Put), LegPosition::Short),
                (leg(dec(110), back, OptionType::Call), LegPosition::Long),
                (leg(dec(90), back, OptionType::Put), LegPosition::Long),
            ],
            Some(dec(10)),
            false,
        )
        .unwrap();
        let ib_entry = CompositePricing::from_legs(vec![
            (lp(dec(7), Some(0.40), back, None), LegPosition::Short),
            (lp(dec(7), Some(0.40), back, None), LegPosition::Short),
            (lp(dec(1), Some(0.40), back, None), LegPosition::Long),
            (lp(dec(1), Some(0.40), back, None), LegPosition::Long),
        ]);
        let ib_exit = CompositePricing::from_legs(vec![
            (lp(dec(3), Some(0.30), back, None), LegPosition::Short),
            (lp(dec(3), Some(0.30), back, None), LegPosition::Short),
            (lp(dec(1), Some(0.30), back, None), LegPosition::Long),
            (lp(dec(1), Some(0.30), back, None), LegPosition::Long),
        ]);
        let ib_res = ib.to_result(ib_entry, ib_exit, &out, None);
        assert!(ib_res.has_static_arb_violation);
        assert_eq!(ib_res.wing_width_pct_spot, Some(10.0));

        // Short straddle uses MarginCalculator::short_straddle_margin.
        let straddle = StructuredTrade::new(
            "straddle-short",
            StructureKind::Straddle,
            TradeDirection::Short,
            OptionType::Call,
            vec![
                (leg(dec(100), back, OptionType::Call), LegPosition::Short),
                (leg(dec(100), back, OptionType::Put), LegPosition::Short),
            ],
            None,
            false,
        )
        .unwrap();
        let st_entry = CompositePricing::from_legs(vec![
            (lp(dec2(478), Some(0.40), back, None), LegPosition::Short),
            (lp(dec2(437), Some(0.40), back, None), LegPosition::Short),
        ]);
        let st_exit = CompositePricing::from_legs(vec![
            (lp(dec(2), Some(0.30), back, None), LegPosition::Short),
            (lp(dec(2), Some(0.30), back, None), LegPosition::Short),
        ]);
        let st_out = SimulationOutput::new(entry, exit_0dte, 99.46, 100.0, None, exit_0dte);
        let st_res = straddle.to_result(st_entry, st_exit, &st_out, None);
        assert_eq!(st_res.capital_required_val, Some(dec2(290420)));
        assert!(!st_res.has_static_arb_violation);
        assert_eq!(straddle.instance_trade_type(), TradeType::Straddle);

        // Zero or non-finite entry spot returns None capital and None spot_ret_pct (no fallbacks).
        let bad_spot_out = SimulationOutput::new(entry, exit_0dte, 0.0, 100.0, None, exit_0dte);
        let bad_spot_res = straddle.to_result(
            CompositePricing::from_legs(vec![
                (lp(dec2(478), Some(0.40), back, None), LegPosition::Short),
                (lp(dec2(437), Some(0.40), back, None), LegPosition::Short),
            ]),
            CompositePricing::from_legs(vec![
                (lp(dec(2), Some(0.30), back, None), LegPosition::Short),
                (lp(dec(2), Some(0.30), back, None), LegPosition::Short),
            ]),
            &bad_spot_out,
            None,
        );
        assert_eq!(bad_spot_res.capital_required_val, None);
        assert_eq!(bad_spot_res.spot_ret_pct, None);

        let nan_exit_out =
            SimulationOutput::new(entry, exit_0dte, 100.0, f64::NAN, None, exit_0dte);
        let nan_exit_res = straddle.to_result(
            CompositePricing::from_legs(vec![
                (lp(dec2(478), Some(0.40), back, None), LegPosition::Short),
                (lp(dec2(437), Some(0.40), back, None), LegPosition::Short),
            ]),
            CompositePricing::from_legs(vec![
                (lp(dec(2), Some(0.30), back, None), LegPosition::Short),
                (lp(dec(2), Some(0.30), back, None), LegPosition::Short),
            ]),
            &nan_exit_out,
            None,
        );
        assert_eq!(nan_exit_res.spot_ret_pct, None);
    }

    #[test]
    fn to_result_asymmetric_butterfly_put_calendar_overpaid_vertical_and_partial_greeks() {
        let entry = chrono::Utc
            .with_ymd_and_hms(2025, 2, 10, 20, 55, 0)
            .unwrap();
        let front = ymd(2025, 2, 17);
        let back = ymd(2025, 3, 19);
        let exit = chrono::Utc
            .with_ymd_and_hms(2025, 2, 17, 15, 30, 0)
            .unwrap();
        let out = SimulationOutput::new(entry, exit, 100.0, 100.0, None, exit);

        // 1. Broken-wing asymmetric long call butterfly (90/100/115), debit $2 => max loss $7 ($700).
        // Negative exit (-$1) is economically valid for a broken-wing butterfly, so no static-arb flag.
        let asym_bfly = StructuredTrade::new(
            "butterfly-call-long-asym",
            StructureKind::Butterfly,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec(90), back, OptionType::Call), LegPosition::Long),
                (leg(dec(100), back, OptionType::Call), LegPosition::Short),
                (leg(dec(100), back, OptionType::Call), LegPosition::Short),
                (leg(dec(115), back, OptionType::Call), LegPosition::Long),
            ],
            Some(dec(15)),
            true,
        )
        .unwrap();
        let asym_entry = CompositePricing::from_legs(vec![
            (lp(dec(12), Some(0.40), back, None), LegPosition::Long),
            (lp(dec(6), Some(0.40), back, None), LegPosition::Short),
            (lp(dec(6), Some(0.40), back, None), LegPosition::Short),
            (lp(dec(2), Some(0.40), back, None), LegPosition::Long),
        ]);
        let asym_exit = CompositePricing::from_legs(vec![
            (lp(dec(5), Some(0.30), back, None), LegPosition::Long),
            (lp(dec(4), Some(0.30), back, None), LegPosition::Short),
            (lp(dec(4), Some(0.30), back, None), LegPosition::Short),
            (lp(dec(2), Some(0.30), back, None), LegPosition::Long),
        ]);
        let asym_res = asym_bfly.to_result(asym_entry, asym_exit, &out, None);
        assert_eq!(asym_res.entry_net_cost, dec(200));
        assert_eq!(asym_res.exit_net_cost, dec(-100));
        assert_eq!(asym_res.theoretical_max_loss, Some(dec(700)));
        assert_eq!(asym_res.capital_required_val, Some(dec(700)));
        assert!(!asym_res.has_static_arb_violation);
        assert_eq!(asym_res.wing_width_pct_spot, Some(15.0));
        assert_eq!(asym_bfly.instance_trade_type(), TradeType::Butterfly);

        // 2. Deep-ITM European put calendar negative exit is NOT flagged; call calendar IS flagged.
        let put_cal = StructuredTrade::new(
            "calendar-put",
            StructureKind::Calendar,
            TradeDirection::Long,
            OptionType::Put,
            vec![
                (leg(dec(150), front, OptionType::Put), LegPosition::Short),
                (leg(dec(150), back, OptionType::Put), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let cal_entry = CompositePricing::from_legs(vec![
            (lp(dec(50), Some(0.30), front, None), LegPosition::Short),
            (lp(dec(51), Some(0.30), back, None), LegPosition::Long),
        ]);
        let cal_neg_exit = CompositePricing::from_legs(vec![
            (lp(dec(50), Some(0.30), front, None), LegPosition::Short),
            (lp(dec(49), Some(0.30), back, None), LegPosition::Long),
        ]);
        let put_cal_res = put_cal.to_result(cal_entry.clone(), cal_neg_exit.clone(), &out, None);
        assert!(!put_cal_res.has_static_arb_violation);

        let call_cal = StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec(100), front, OptionType::Call), LegPosition::Short),
                (leg(dec(100), back, OptionType::Call), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let call_cal_res = call_cal.to_result(cal_entry, cal_neg_exit, &out, None);
        assert!(call_cal_res.has_static_arb_violation);

        // Deep-ITM European calendar straddle with negative exit (from put r > 0 discounting)
        // must NOT be false-flagged, whereas pure Call Calendar above IS flagged.
        let deep_itm_cs = StructuredTrade::new(
            "calendar-straddle",
            StructureKind::CalendarStraddle,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec(150), front, OptionType::Call), LegPosition::Short),
                (leg(dec(150), front, OptionType::Put), LegPosition::Short),
                (leg(dec(150), back, OptionType::Call), LegPosition::Long),
                (leg(dec(150), back, OptionType::Put), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let deep_cs_entry = CompositePricing::from_legs(vec![
            (lp(dec2(1), Some(0.30), front, None), LegPosition::Short),
            (lp(dec(50), Some(0.30), front, None), LegPosition::Short),
            (lp(dec2(2), Some(0.30), back, None), LegPosition::Long),
            (lp(dec(51), Some(0.30), back, None), LegPosition::Long),
        ]);
        let deep_cs_neg_exit = CompositePricing::from_legs(vec![
            (lp(dec2(1), Some(0.30), front, None), LegPosition::Short),
            (lp(dec(50), Some(0.30), front, None), LegPosition::Short),
            (lp(dec2(1), Some(0.30), back, None), LegPosition::Long),
            (lp(dec(49), Some(0.30), back, None), LegPosition::Long),
        ]);
        let deep_cs_res = deep_itm_cs.to_result(deep_cs_entry, deep_cs_neg_exit, &out, None);
        assert!(!deep_cs_res.has_static_arb_violation);

        // 3. Overpaid long vertical (debit $12 > width $10) flags static arb.
        let overpaid_vert = StructuredTrade::new(
            "vertical-call-long",
            StructureKind::Vertical,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec(100), back, OptionType::Call), LegPosition::Long),
                (leg(dec(110), back, OptionType::Call), LegPosition::Short),
            ],
            Some(dec(10)),
            false,
        )
        .unwrap();
        let ov_entry = CompositePricing::from_legs(vec![
            (lp(dec(15), Some(0.40), back, None), LegPosition::Long),
            (lp(dec(3), Some(0.40), back, None), LegPosition::Short),
        ]);
        let ov_exit = CompositePricing::from_legs(vec![
            (lp(dec(8), Some(0.30), back, None), LegPosition::Long),
            (lp(dec(2), Some(0.30), back, None), LegPosition::Short),
        ]);
        let ov_res = overpaid_vert.to_result(ov_entry, ov_exit, &out, None);
        assert!(ov_res.has_static_arb_violation);
        assert_eq!(
            overpaid_vert.instance_trade_type(),
            TradeType::VerticalSpread
        );

        // 4. Partial missing leg Greeks => net_* and weighted_vega are None;
        //    complete front bucket keeps front_vega while incomplete back bucket is None.
        let partial_entry = CompositePricing::from_legs(vec![
            (
                lp(
                    dec(2),
                    Some(0.50),
                    front,
                    Some(greeks(0.5, 0.04, -0.10, 0.10)),
                ),
                LegPosition::Short,
            ),
            (lp(dec(4), Some(0.35), back, None), LegPosition::Long),
        ]);
        let partial_exit = CompositePricing::from_legs(vec![
            (lp(dec(1), Some(0.30), front, None), LegPosition::Short),
            (lp(dec(3), Some(0.30), back, None), LegPosition::Long),
        ]);
        let partial_res = call_cal.to_result(partial_entry, partial_exit, &out, None);
        assert_eq!(partial_res.net_delta, None);
        assert_eq!(partial_res.net_gamma, None);
        assert_eq!(partial_res.net_theta, None);
        assert_eq!(partial_res.net_vega, None);
        assert_eq!(partial_res.gamma_1pct_delta_drift, None);
        assert_eq!(partial_res.vega_pct_spot, None);
        assert_eq!(partial_res.theta_pct_spot, None);
        assert!((partial_res.front_vega.unwrap() - (-0.10)).abs() < 1e-12);
        assert_eq!(partial_res.back_vega, None);
        assert_eq!(partial_res.weighted_vega, None);

        // Non-finite IV on one leg does not poison CompositePricing::avg_iv.
        let nan_iv_entry = CompositePricing::from_legs(vec![
            (lp(dec(2), Some(f64::NAN), front, None), LegPosition::Short),
            (lp(dec(4), Some(0.35), back, None), LegPosition::Long),
        ]);
        let nan_res =
            call_cal.to_result(nan_iv_entry, partial_exit_for_nan(front, back), &out, None);
        assert_eq!(nan_res.iv_entry, Some(0.35));
    }

    fn partial_exit_for_nan(front: NaiveDate, back: NaiveDate) -> CompositePricing {
        CompositePricing::from_legs(vec![
            (lp(dec(1), Some(0.30), front, None), LegPosition::Short),
            (lp(dec(3), Some(0.30), back, None), LegPosition::Long),
        ])
    }

    #[test]
    fn to_result_short_strangle_vertical_calendar_and_calendar_straddle() {
        let entry = chrono::Utc
            .with_ymd_and_hms(2025, 2, 10, 20, 55, 0)
            .unwrap();
        let front = ymd(2025, 2, 17);
        let back = ymd(2025, 3, 19);
        let exit = chrono::Utc
            .with_ymd_and_hms(2025, 2, 17, 15, 30, 0)
            .unwrap();
        let out = SimulationOutput::new(entry, exit, 100.0, 100.0, None, exit);

        // Short strangle (110C @ 2, 90P @ 3, spot 100): max(12+3, 13+2) = 15 => $1,500
        let short_strangle = StructuredTrade::new(
            "strangle-short",
            StructureKind::Strangle,
            TradeDirection::Short,
            OptionType::Call,
            vec![
                (leg(dec(110), back, OptionType::Call), LegPosition::Short),
                (leg(dec(90), back, OptionType::Put), LegPosition::Short),
            ],
            None,
            false,
        )
        .unwrap();
        let ss_entry = CompositePricing::from_legs(vec![
            (lp(dec(2), Some(0.40), back, None), LegPosition::Short),
            (lp(dec(3), Some(0.40), back, None), LegPosition::Short),
        ]);
        let ss_exit = CompositePricing::from_legs(vec![
            (lp(dec(1), Some(0.30), back, None), LegPosition::Short),
            (lp(dec(1), Some(0.30), back, None), LegPosition::Short),
        ]);
        let ss_res = short_strangle.to_result(ss_entry, ss_exit, &out, None);
        assert_eq!(ss_res.entry_net_cost, dec(-500));
        assert_eq!(ss_res.gross_pnl, dec(300));
        assert_eq!(ss_res.theoretical_max_loss, None);
        assert_eq!(ss_res.capital_required_val, Some(dec(1500)));
        assert!(!ss_res.has_static_arb_violation);

        // Short vertical (bear call 100/110, credit $4 => max loss $6 = $600)
        let short_vert = StructuredTrade::new(
            "vertical-call-short",
            StructureKind::Vertical,
            TradeDirection::Short,
            OptionType::Call,
            vec![
                (leg(dec(100), back, OptionType::Call), LegPosition::Short),
                (leg(dec(110), back, OptionType::Call), LegPosition::Long),
            ],
            Some(dec(10)),
            false,
        )
        .unwrap();
        let sv_entry = CompositePricing::from_legs(vec![
            (lp(dec(6), Some(0.40), back, None), LegPosition::Short),
            (lp(dec(2), Some(0.40), back, None), LegPosition::Long),
        ]);
        let sv_exit = CompositePricing::from_legs(vec![
            (lp(dec(3), Some(0.30), back, None), LegPosition::Short),
            (lp(dec(1), Some(0.30), back, None), LegPosition::Long),
        ]);
        let sv_res = short_vert.to_result(sv_entry, sv_exit, &out, None);
        assert_eq!(sv_res.entry_net_cost, dec(-400));
        assert_eq!(sv_res.theoretical_max_loss, Some(dec(600)));
        assert_eq!(sv_res.capital_required_val, Some(dec(600)));
        assert!(!sv_res.has_static_arb_violation);

        // Short calendar (long front 100C @ 2, short back 100C @ 5 => naked back 100C = $2,500)
        let short_cal = StructuredTrade::new(
            "calendar-call-short",
            StructureKind::Calendar,
            TradeDirection::Short,
            OptionType::Call,
            vec![
                (leg(dec(100), front, OptionType::Call), LegPosition::Long),
                (leg(dec(100), back, OptionType::Call), LegPosition::Short),
            ],
            None,
            false,
        )
        .unwrap();
        let sc_entry = CompositePricing::from_legs(vec![
            (lp(dec(2), Some(0.50), front, None), LegPosition::Long),
            (lp(dec(5), Some(0.35), back, None), LegPosition::Short),
        ]);
        let sc_exit = CompositePricing::from_legs(vec![
            (lp(dec(1), Some(0.30), front, None), LegPosition::Long),
            (lp(dec(3), Some(0.30), back, None), LegPosition::Short),
        ]);
        let sc_res = short_cal.to_result(sc_entry, sc_exit, &out, None);
        assert_eq!(sc_res.entry_net_cost, dec(-300));
        assert_eq!(sc_res.theoretical_max_loss, None);
        assert_eq!(sc_res.capital_required_val, Some(dec(2500)));
        assert!(!sc_res.has_static_arb_violation);

        // Short calendar straddle (short back 100C @ 5, 100P @ 4 => naked straddle = $2,900)
        let short_cs = StructuredTrade::new(
            "calendar-straddle-short",
            StructureKind::CalendarStraddle,
            TradeDirection::Short,
            OptionType::Call,
            vec![
                (leg(dec(100), front, OptionType::Call), LegPosition::Long),
                (leg(dec(100), front, OptionType::Put), LegPosition::Long),
                (leg(dec(100), back, OptionType::Call), LegPosition::Short),
                (leg(dec(100), back, OptionType::Put), LegPosition::Short),
            ],
            None,
            false,
        )
        .unwrap();
        let scs_entry = CompositePricing::from_legs(vec![
            (lp(dec(2), Some(0.50), front, None), LegPosition::Long),
            (lp(dec(2), Some(0.50), front, None), LegPosition::Long),
            (lp(dec(5), Some(0.35), back, None), LegPosition::Short),
            (lp(dec(4), Some(0.35), back, None), LegPosition::Short),
        ]);
        let scs_exit = CompositePricing::from_legs(vec![
            (lp(dec(1), Some(0.30), front, None), LegPosition::Long),
            (lp(dec(1), Some(0.30), front, None), LegPosition::Long),
            (lp(dec(3), Some(0.30), back, None), LegPosition::Short),
            (lp(dec(2), Some(0.30), back, None), LegPosition::Short),
        ]);
        let scs_res = short_cs.to_result(scs_entry, scs_exit, &out, None);
        assert_eq!(scs_res.entry_net_cost, dec(-500));
        assert_eq!(scs_res.theoretical_max_loss, None);
        assert_eq!(scs_res.capital_required_val, Some(dec(2900)));
        assert!(!scs_res.has_static_arb_violation);
    }
}
