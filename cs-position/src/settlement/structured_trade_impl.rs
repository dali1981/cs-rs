//! ExecutableTrade implementation for `StructuredTrade -> StructuredTradeResult`.

use std::num::NonZeroU32;

use chrono::NaiveDate;
use cs_domain::entities::cost_impls::pnl_pct_on;
use cs_domain::trade::{CompositeTrade, LegPosition};
use cs_domain::{
    CallPut, EarningsEvent, LegExecutionRecord, MarginCalculator, StructureKind, StructuredTrade,
    StructuredTradeResult, SurfaceFeatureSnapshot, TradeDirection,
};
use cs_domain::{PerContract, PerShare};
use cs_pricing::composite_pricer::CompositePricing;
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
    if trade.legs_slice().is_empty() {
        return Err(ExecutionError::InvalidSpread(format!(
            "Structured trade {} has no legs",
            trade.vehicle_id()
        )));
    }
    if pricing.legs.len() != trade.legs_slice().len() {
        return Err(ExecutionError::InvalidSpread(format!(
            "Structured trade leg count mismatch for {}: priced {} vs trade {}",
            trade.vehicle_id(),
            pricing.legs.len(),
            trade.legs_slice().len()
        )));
    }

    trade.validate_entry(pricing, config)?;

    match trade.direction() {
        TradeDirection::Long if pricing.net_cost <= PerShare::ZERO => {
            Err(ExecutionError::InvalidSpread(format!(
                "Invalid long {} entry: net_cost={} (expected positive debit)",
                trade.vehicle_id(),
                pricing.net_cost
            )))
        }
        TradeDirection::Short if pricing.net_cost >= PerShare::ZERO => {
            Err(ExecutionError::InvalidSpread(format!(
                "Invalid short {} entry: net_cost={} (expected negative credit)",
                trade.vehicle_id(),
                pricing.net_cost
            )))
        }
        _ => Ok(()),
    }
}

pub(crate) fn capital_required_per_contract(
    trade: &StructuredTrade,
    entry_pricing: &CompositePricing,
    entry_net_cost: PerContract,
    theoretical_max_loss: Option<PerContract>,
    entry_spot: f64,
) -> Option<PerContract> {
    let calc = MarginCalculator::default();

    if entry_net_cost >= PerContract::ZERO {
        let required = match theoretical_max_loss {
            Some(ml) => entry_net_cost.max(ml),
            None => entry_net_cost,
        };
        return Some(calc.debit_spread_margin(required));
    }

    let credit = entry_net_cost.abs();

    if trade.structure_kind() == StructureKind::IronButterfly {
        if let Some(wing_width) = trade.wing_width_abs() {
            return Some(calc.iron_butterfly_margin(credit, wing_width.to_per_contract()));
        }
    }

    if trade.structure_kind() == StructureKind::IronCondor
        && trade.direction() == TradeDirection::Short
        && trade.legs_slice().len() == 4
    {
        let mut strikes: Vec<Decimal> = trade
            .legs_slice()
            .iter()
            .map(|(l, _)| l.strike.value())
            .collect();
        strikes.sort();
        let put_wing = PerShare::new(strikes[1] - strikes[0]).to_per_contract();
        let call_wing = PerShare::new(strikes[3] - strikes[2]).to_per_contract();
        return Some(calc.iron_condor_margin(credit, put_wing, call_wing));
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

    if trade.legs_slice().len() != entry_pricing.legs.len() {
        return None;
    }

    match trade.structure_kind() {
        StructureKind::Straddle if trade.legs_slice().len() == 2 => {
            let mut call_prem = None;
            let mut put_prem = None;
            let mut strike = None;
            for ((leg, _), (lp, _)) in trade.legs_slice().iter().zip(entry_pricing.legs.iter()) {
                strike.get_or_insert(leg.strike.value());
                match leg.option_type {
                    CallPut::Call => call_prem = Some(lp.price),
                    CallPut::Put => put_prem = Some(lp.price),
                }
            }
            match (call_prem, put_prem, strike) {
                (Some(c), Some(p), Some(k)) => Some(
                    calc.short_straddle_margin(c, p, spot_dec, k)
                        .to_per_contract(),
                ),
                (None, _, _) | (_, None, _) | (_, _, None) => None,
            }
        }
        StructureKind::Strangle if trade.legs_slice().len() == 2 => {
            let mut call_leg = None;
            let mut put_leg = None;
            for ((leg, _), (lp, _)) in trade.legs_slice().iter().zip(entry_pricing.legs.iter()) {
                match leg.option_type {
                    CallPut::Call => call_leg = Some((lp.price, leg.strike.value())),
                    CallPut::Put => put_leg = Some((lp.price, leg.strike.value())),
                }
            }
            match (call_leg, put_leg) {
                (Some((cp, ck)), Some((pp, pk))) => Some(
                    calc.short_strangle_margin(cp, pp, spot_dec, ck, pk)
                        .to_per_contract(),
                ),
                (None, _) | (_, None) => None,
            }
        }
        StructureKind::Calendar | StructureKind::CalendarStraddle => {
            let short_legs: Vec<_> = trade
                .legs_slice()
                .iter()
                .zip(entry_pricing.legs.iter())
                .filter(|((_, pos), _)| *pos == LegPosition::Short)
                .map(|((leg, _), (lp, _))| (lp.price, leg.strike.value(), leg.option_type))
                .collect();
            if short_legs.is_empty() {
                return None;
            }
            if short_legs.len() == 2 {
                let c = short_legs.iter().find(|(_, _, t)| *t == CallPut::Call);
                let p = short_legs.iter().find(|(_, _, t)| *t == CallPut::Put);
                if let (Some((cp, ck, _)), Some((pp, pk, _))) = (c, p) {
                    return Some(
                        calc.short_strangle_margin(*cp, *pp, spot_dec, *ck, *pk)
                            .to_per_contract(),
                    );
                }
            }
            Some(
                short_legs
                    .into_iter()
                    .map(|(prem, k, opt)| {
                        calc.naked_short_equity_margin(prem, spot_dec, k, opt == CallPut::Call)
                    })
                    .fold(PerShare::ZERO, |acc, m| acc + m)
                    .to_per_contract(),
            )
        }
        StructureKind::Straddle | StructureKind::Strangle => None,
        StructureKind::Vertical
        | StructureKind::Butterfly
        | StructureKind::IronButterfly
        | StructureKind::Condor
        | StructureKind::IronCondor => None,
    }
}

fn has_static_arb_violation(
    trade: &StructuredTrade,
    entry_net_cost_per_share: PerShare,
    exit_net_cost: PerContract,
    gross_pnl: PerContract,
    theoretical_max_loss: Option<PerContract>,
) -> bool {
    let entry_violation = trade.has_entry_static_arb_violation(entry_net_cost_per_share);
    let exit_violation = match trade.structure_kind() {
        // Call calendars only, for the reason given on the entry rule.
        StructureKind::Calendar => {
            trade.option_type() == CallPut::Call
                && match trade.direction() {
                    TradeDirection::Long => exit_net_cost < PerContract::ZERO,
                    TradeDirection::Short => exit_net_cost > PerContract::ZERO,
                }
        }
        StructureKind::CalendarStraddle => false,
        StructureKind::Straddle
        | StructureKind::Strangle
        | StructureKind::Butterfly
        | StructureKind::IronButterfly
        | StructureKind::Condor
        | StructureKind::IronCondor
        | StructureKind::Vertical => {
            let exceeded_max_loss = theoretical_max_loss
                .is_some_and(|ml| gross_pnl < -ml - PerContract::new(Decimal::ONE));
            let inverted_exit = match trade.direction() {
                TradeDirection::Long => {
                    trade
                        .unclamped_min_terminal_pnl_per_share(PerShare::ZERO)
                        .is_some_and(|min_payoff| min_payoff >= PerShare::ZERO)
                        && exit_net_cost < PerContract::ZERO
                }
                TradeDirection::Short => {
                    trade
                        .unclamped_max_terminal_pnl_per_share(PerShare::ZERO)
                        .is_some_and(|max_payoff| max_payoff <= PerShare::ZERO)
                        && exit_net_cost > PerContract::ZERO
                }
            };
            exceeded_max_loss || inverted_exit
        }
    };
    entry_violation || exit_violation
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

impl ExecutableTrade for StructuredTrade {
    type Pricing = CompositePricing;
    type Result = StructuredTradeResult;

    fn symbol(&self) -> Option<&str> {
        CompositeTrade::symbol(self)
    }

    fn structure_kind(&self) -> StructureKind {
        self.structure_kind()
    }

    fn validate_entry(
        &self,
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

        if pricing.net_cost == PerShare::ZERO {
            return Err(ExecutionError::InvalidSpread(
                "Entry net_cost cannot be zero".to_string(),
            ));
        }

        let min_cost = config.min_entry_cost.for_structure(self.structure_kind());
        if pricing.net_cost.abs().value() < min_cost {
            return Err(ExecutionError::InvalidSpread(format!(
                "Entry |net_cost| too small for {:?}: |{}| < {}",
                self.structure_kind(),
                pricing.net_cost,
                min_cost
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
        let entry_net_cost = entry_pricing.net_cost.to_per_contract();
        let exit_net_cost = exit_pricing.net_cost.to_per_contract();
        let gross_pnl = exit_net_cost - entry_net_cost;
        let theoretical_max_loss = self
            .theoretical_max_loss_per_share(entry_pricing.net_cost)
            .map(PerShare::to_per_contract);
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
            exit_net_cost,
            gross_pnl,
            theoretical_max_loss,
        );
        let pnl_pct = pnl_pct_on(gross_pnl.value(), entry_net_cost.value());
        let ret_on_max_loss_pct = theoretical_max_loss
            .filter(|ml| *ml > PerContract::ZERO)
            .map(|ml| gross_pnl.value() / ml.value() * Decimal::from(100));

        let front_expiry = self.front_expiry();
        let back_expiry = self.back_expiry();
        let is_0dte_exit = front_expiry.is_some_and(|exp| exp == output.exit_time.date_naive());

        let (net_delta, net_gamma, net_theta, net_vega) = (
            entry_pricing.net_delta,
            entry_pricing.net_gamma,
            entry_pricing.net_theta,
            entry_pricing.net_vega,
        );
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
            self.wing_width_abs()
                .and_then(PerShare::checked_to_f64)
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

        let iv_entry = entry_pricing.avg_iv;
        let iv_exit = exit_pricing.avg_iv;
        let iv_change = match (iv_entry, iv_exit) {
            (Some(entry), Some(exit)) => Some(exit - entry),
            _ => None,
        };

        let resolved_symbol = CompositeTrade::symbol(self)
            .or_else(|| event.map(|e| e.symbol.as_str()))
            .unwrap_or_default();

        let (delta_pnl, gamma_pnl, theta_pnl, vega_pnl, unexplained_pnl) =
            LegAttributionCalculator::attribute_optional(
                resolved_symbol,
                &entry_pricing,
                &exit_pricing,
                output,
                gross_pnl.value(),
            );

        let legs: Vec<LegExecutionRecord> = self
            .legs_slice()
            .iter()
            .zip(entry_pricing.legs.iter())
            .zip(exit_pricing.legs.iter())
            .map(|(((leg, pos), (ep, _)), (xp, _))| LegExecutionRecord {
                symbol: leg.symbol.clone(),
                strike: leg.strike,
                expiration: leg.expiration,
                option_type: leg.option_type,
                position: *pos,
                qty: NonZeroU32::MIN,
                entry_price: ep.price,
                exit_price: xp.price,
                entry_iv: ep.iv,
                exit_iv: xp.iv,
                entry_delta: ep.greeks.map(|g| g.delta).filter(|v| v.is_finite()),
                entry_gamma: ep.greeks.map(|g| g.gamma).filter(|v| v.is_finite()),
                entry_theta: ep.greeks.map(|g| g.theta).filter(|v| v.is_finite()),
                entry_vega: ep.greeks.map(|g| g.vega).filter(|v| v.is_finite()),
                entry_source: Some(ep.source),
                exit_source: Some(xp.source),
            })
            .collect();

        StructuredTradeResult {
            signal_name: String::new(),
            vehicle_id: self.vehicle_id().to_string(),
            structure_kind: self.structure_kind(),
            direction: self.direction(),
            option_type: self.option_type(),
            symbol: resolved_symbol.to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            entry_time: output.entry_time,
            exit_time: output.exit_time,
            n_legs: self.legs_slice().len(),
            center_strike: self.center_strike(),
            lower_strike: self.lower_strike(),
            upper_strike: self.upper_strike(),
            front_expiry,
            back_expiry,
            wing_width_abs: self.wing_width_abs(),
            wing_width_pct_spot,
            is_asymmetric_wings: self.is_asymmetric_wings(),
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
            trading_costs: PerContract::ZERO,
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
            delta_pnl: delta_pnl.map(PerContract::new),
            gamma_pnl: gamma_pnl.map(PerContract::new),
            theta_pnl: theta_pnl.map(PerContract::new),
            vega_pnl: vega_pnl.map(PerContract::new),
            unexplained_pnl: unexplained_pnl.map(PerContract::new),
            degraded_enrichments: std::collections::BTreeSet::new(),
            success: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settlement::MinEntryCost;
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

    fn leg(strike: Decimal, exp: NaiveDate, opt: CallPut) -> OptionLeg {
        OptionLeg::new("TEST".to_string(), Strike::new(strike).unwrap(), exp, opt)
    }

    fn lp(price: Decimal, iv: Option<f64>, exp: NaiveDate, greeks: Option<Greeks>) -> LegPricing {
        LegPricing {
            price: PerShare::new(price),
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
            CallPut::Call,
            vec![
                (leg(dec(100), exp, CallPut::Call), LegPosition::Long),
                (leg(dec(100), exp, CallPut::Put), LegPosition::Long),
                (leg(dec(110), exp, CallPut::Call), LegPosition::Short),
                (leg(dec(90), exp, CallPut::Put), LegPosition::Short),
            ],
            Some(PerShare::new(dec(10))),
            false,
        )
        .unwrap();
        let trade_short = StructuredTrade::new(
            "iron-butterfly-short",
            StructureKind::IronButterfly,
            TradeDirection::Short,
            CallPut::Call,
            vec![
                (leg(dec(100), exp, CallPut::Call), LegPosition::Short),
                (leg(dec(100), exp, CallPut::Put), LegPosition::Short),
                (leg(dec(110), exp, CallPut::Call), LegPosition::Long),
                (leg(dec(90), exp, CallPut::Put), LegPosition::Long),
            ],
            Some(PerShare::new(dec(10))),
            false,
        )
        .unwrap();

        let cfg =
            ExecutionConfig::new(Some(1.0)).with_min_entry_cost(MinEntryCost::uniform(dec2(50)));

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
    fn one_config_applies_each_structures_own_floor() {
        let front = ymd(2025, 3, 21);
        let back = ymd(2025, 4, 18);
        let build = |kind, second_leg, second_position| {
            StructuredTrade::new(
                "v",
                kind,
                TradeDirection::Long,
                CallPut::Call,
                vec![
                    (leg(dec(100), front, CallPut::Call), second_position),
                    (second_leg, LegPosition::Long),
                ],
                None,
                false,
            )
            .unwrap()
        };
        let calendar = build(
            StructureKind::Calendar,
            leg(dec(100), back, CallPut::Call),
            LegPosition::Short,
        );
        let straddle = build(
            StructureKind::Straddle,
            leg(dec(100), front, CallPut::Put),
            LegPosition::Long,
        );
        let cfg = ExecutionConfig::new(None).with_min_entry_cost(MinEntryCost {
            calendar: dec(100),
            straddle: Decimal::ZERO,
            ..MinEntryCost::default()
        });
        let px = |first| {
            CompositePricing::from_legs(vec![
                (lp(dec(2), Some(0.40), front, None), first),
                (lp(dec(4), Some(0.40), back, None), LegPosition::Long),
            ])
        };

        let rejected = validate_structured_entry(&calendar, &px(LegPosition::Short), &cfg);
        assert!(
            rejected.unwrap_err().to_string().contains("too small"),
            "calendar must be held to the calendar floor"
        );
        assert!(validate_structured_entry(&straddle, &px(LegPosition::Long), &cfg).is_ok());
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
            CallPut::Call,
            vec![
                (leg(dec(100), front, CallPut::Call), LegPosition::Short),
                (leg(dec(100), back, CallPut::Call), LegPosition::Long),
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
        assert_eq!(res.entry_net_cost, PerContract::new(dec(200)));
        assert_eq!(res.exit_net_cost, PerContract::new(dec(250)));
        assert_eq!(res.gross_pnl, PerContract::new(dec(50)));
        assert_eq!(
            res.capital_required_val,
            Some(dec(200)).map(PerContract::new)
        );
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
            CallPut::Call,
            vec![
                (leg(dec(100), back, CallPut::Call), LegPosition::Short),
                (leg(dec(100), back, CallPut::Put), LegPosition::Short),
                (leg(dec(110), back, CallPut::Call), LegPosition::Long),
                (leg(dec(90), back, CallPut::Put), LegPosition::Long),
            ],
            Some(PerShare::new(dec(10))),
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
            CallPut::Call,
            vec![
                (leg(dec(100), back, CallPut::Call), LegPosition::Short),
                (leg(dec(100), back, CallPut::Put), LegPosition::Short),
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
        assert_eq!(
            st_res.capital_required_val,
            Some(dec2(290420)).map(PerContract::new)
        );
        assert!(!st_res.has_static_arb_violation);
        assert_eq!(
            ExecutableTrade::structure_kind(&straddle),
            StructureKind::Straddle
        );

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
            CallPut::Call,
            vec![
                (leg(dec(90), back, CallPut::Call), LegPosition::Long),
                (leg(dec(100), back, CallPut::Call), LegPosition::Short),
                (leg(dec(100), back, CallPut::Call), LegPosition::Short),
                (leg(dec(115), back, CallPut::Call), LegPosition::Long),
            ],
            Some(PerShare::new(dec(15))),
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
        assert_eq!(asym_res.entry_net_cost, PerContract::new(dec(200)));
        assert_eq!(asym_res.exit_net_cost, PerContract::new(dec(-100)));
        assert_eq!(
            asym_res.theoretical_max_loss,
            Some(dec(700)).map(PerContract::new)
        );
        assert_eq!(
            asym_res.capital_required_val,
            Some(dec(700)).map(PerContract::new)
        );
        assert!(!asym_res.has_static_arb_violation);
        assert_eq!(asym_res.wing_width_pct_spot, Some(15.0));
        assert_eq!(
            ExecutableTrade::structure_kind(&asym_bfly),
            StructureKind::Butterfly
        );

        // 2. Deep-ITM European put calendar negative exit is NOT flagged; call calendar IS flagged.
        let put_cal = StructuredTrade::new(
            "calendar-put",
            StructureKind::Calendar,
            TradeDirection::Long,
            CallPut::Put,
            vec![
                (leg(dec(150), front, CallPut::Put), LegPosition::Short),
                (leg(dec(150), back, CallPut::Put), LegPosition::Long),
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
            CallPut::Call,
            vec![
                (leg(dec(100), front, CallPut::Call), LegPosition::Short),
                (leg(dec(100), back, CallPut::Call), LegPosition::Long),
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
            CallPut::Call,
            vec![
                (leg(dec(150), front, CallPut::Call), LegPosition::Short),
                (leg(dec(150), front, CallPut::Put), LegPosition::Short),
                (leg(dec(150), back, CallPut::Call), LegPosition::Long),
                (leg(dec(150), back, CallPut::Put), LegPosition::Long),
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
            CallPut::Call,
            vec![
                (leg(dec(100), back, CallPut::Call), LegPosition::Long),
                (leg(dec(110), back, CallPut::Call), LegPosition::Short),
            ],
            Some(PerShare::new(dec(10))),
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
            ExecutableTrade::structure_kind(&overpaid_vert),
            StructureKind::Vertical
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
    fn short_strangle_settlement_margin_equals_reg_t_engine() {
        use cs_domain::{
            margin_engine_for_config, BprInputs, MarginConfig, MarginMode, OptionLegInput,
            OptionRight,
        };

        let entry = chrono::Utc
            .with_ymd_and_hms(2025, 2, 10, 20, 55, 0)
            .unwrap();
        let expiry = ymd(2025, 3, 19);
        let out = SimulationOutput::new(entry, entry, 100.0, 100.0, None, entry);
        let trade = StructuredTrade::new(
            "strangle-short",
            StructureKind::Strangle,
            TradeDirection::Short,
            CallPut::Call,
            vec![
                (leg(dec(110), expiry, CallPut::Call), LegPosition::Short),
                (leg(dec(90), expiry, CallPut::Put), LegPosition::Short),
            ],
            None,
            false,
        )
        .unwrap();
        let pricing = CompositePricing::from_legs(vec![
            (lp(dec(2), Some(0.40), expiry, None), LegPosition::Short),
            (lp(dec(3), Some(0.40), expiry, None), LegPosition::Short),
        ]);
        let settled = trade.to_result(pricing.clone(), pricing, &out, None);

        let input = |right, strike, mark_premium| OptionLegInput {
            right,
            strike,
            expiry,
            qty: -1,
            mark_premium,
        };
        let config = MarginConfig {
            mode: MarginMode::RegT,
            ..MarginConfig::default()
        };
        let reg_t = margin_engine_for_config(&config)
            .unwrap()
            .compute_snapshot(
                &BprInputs {
                    ts: entry,
                    underlying_symbol: "TEST".to_string(),
                    underlying_spot: dec(100),
                    option_legs: vec![
                        input(OptionRight::Call, dec(110), PerShare::new(dec(2))),
                        input(OptionRight::Put, dec(90), PerShare::new(dec(3))),
                    ],
                    hedge: None,
                },
                &config,
            )
            .option_initial;
        assert_eq!(
            settled.capital_required_val,
            Some(reg_t).map(PerContract::new)
        );
    }

    #[test]
    fn entry_static_arb_has_one_answer_for_trade_settlement_and_unit_risk() {
        use CallPut::{Call, Put};
        use LegPosition::{Long, Short};
        use StructureKind::{Calendar, CalendarStraddle, Vertical};

        let entry = chrono::Utc
            .with_ymd_and_hms(2025, 2, 10, 20, 55, 0)
            .unwrap();
        let (front, back) = (ymd(2025, 3, 19), ymd(2025, 4, 16));
        let out = SimulationOutput::new(entry, entry, 100.0, 100.0, None, entry);

        // Legs as (strike, expiry, right, position, price)
        let vertical = |long_px, short_px| {
            vec![
                (100, front, Call, Long, long_px),
                (110, front, Call, Short, short_px),
            ]
        };
        let calendar = |right, short_px, long_px| {
            vec![
                (100, front, right, Short, short_px),
                (100, back, right, Long, long_px),
            ]
        };
        let straddle_cal = vec![
            (100, front, Call, Short, 5),
            (100, front, Put, Short, 5),
            (100, back, Call, Long, 4),
            (100, back, Put, Long, 4),
        ];
        let cases = [
            (Vertical, Call, vertical(6, 2), false),
            (Vertical, Call, vertical(1, 2), true), // riskless: paid -1
            (Vertical, Call, vertical(13, 2), true), // dominated: paid 11 for width 10
            (Calendar, Call, calendar(Call, 2, 4), false),
            (Calendar, Call, calendar(Call, 4, 2), true),
            (Calendar, Put, calendar(Put, 4, 2), false),
            (CalendarStraddle, Call, straddle_cal, false),
        ];

        for (kind, option_type, rows, expected) in cases {
            let trade = StructuredTrade::new(
                "case",
                kind,
                TradeDirection::Long,
                option_type,
                rows.iter()
                    .map(|&(k, exp, right, pos, _)| (leg(dec(k), exp, right), pos))
                    .collect(),
                None,
                false,
            )
            .unwrap();
            let pricing = CompositePricing::from_legs(
                rows.iter()
                    .map(|&(_, exp, _, pos, px)| (lp(dec(px), Some(0.40), exp, None), pos))
                    .collect(),
            );
            assert_eq!(
                trade.has_entry_static_arb_violation(pricing.net_cost),
                expected,
                "{kind} {rows:?}"
            );
            let res = trade.to_result(pricing.clone(), pricing, &out, None);
            assert_eq!(res.has_static_arb_violation, expected, "{kind} {rows:?}");
            let snapshot = crate::sizing::unit_snapshot_from_structured_result(
                &res,
                cs_domain::HedgeCapitalBasis::default(),
                0.5,
                0.05,
            )
            .unwrap();
            assert_eq!(
                snapshot.entry_static_arb_violation, expected,
                "{kind} {rows:?}"
            );
        }
    }

    #[test]
    fn malformed_short_straddle_cannot_be_built() {
        let expiry = ymd(2025, 3, 19);
        for rights in [
            &[CallPut::Call, CallPut::Call][..],
            &[CallPut::Put, CallPut::Put][..],
            &[CallPut::Call, CallPut::Put, CallPut::Call][..],
        ] {
            let trade = StructuredTrade::new(
                "straddle-short",
                StructureKind::Straddle,
                TradeDirection::Short,
                CallPut::Call,
                rights
                    .iter()
                    .map(|&r| (leg(dec(100), expiry, r), LegPosition::Short))
                    .collect(),
                None,
                false,
            );
            assert!(trade.is_err(), "{rights:?}");
        }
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
            CallPut::Call,
            vec![
                (leg(dec(110), back, CallPut::Call), LegPosition::Short),
                (leg(dec(90), back, CallPut::Put), LegPosition::Short),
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
        assert_eq!(ss_res.entry_net_cost, PerContract::new(dec(-500)));
        assert_eq!(ss_res.gross_pnl, PerContract::new(dec(300)));
        assert_eq!(ss_res.theoretical_max_loss, None);
        assert_eq!(
            ss_res.capital_required_val,
            Some(dec(1500)).map(PerContract::new)
        );
        assert!(!ss_res.has_static_arb_violation);

        // Short vertical (bear call 100/110, credit $4 => max loss $6 = $600)
        let short_vert = StructuredTrade::new(
            "vertical-call-short",
            StructureKind::Vertical,
            TradeDirection::Short,
            CallPut::Call,
            vec![
                (leg(dec(100), back, CallPut::Call), LegPosition::Short),
                (leg(dec(110), back, CallPut::Call), LegPosition::Long),
            ],
            Some(PerShare::new(dec(10))),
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
        assert_eq!(sv_res.entry_net_cost, PerContract::new(dec(-400)));
        assert_eq!(
            sv_res.theoretical_max_loss,
            Some(dec(600)).map(PerContract::new)
        );
        assert_eq!(
            sv_res.capital_required_val,
            Some(dec(600)).map(PerContract::new)
        );
        assert!(!sv_res.has_static_arb_violation);

        // Short calendar (long front 100C @ 2, short back 100C @ 5 => naked back 100C = $2,500)
        let short_cal = StructuredTrade::new(
            "calendar-call-short",
            StructureKind::Calendar,
            TradeDirection::Short,
            CallPut::Call,
            vec![
                (leg(dec(100), front, CallPut::Call), LegPosition::Long),
                (leg(dec(100), back, CallPut::Call), LegPosition::Short),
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
        assert_eq!(sc_res.entry_net_cost, PerContract::new(dec(-300)));
        assert_eq!(sc_res.theoretical_max_loss, None);
        assert_eq!(
            sc_res.capital_required_val,
            Some(dec(2500)).map(PerContract::new)
        );
        assert!(!sc_res.has_static_arb_violation);

        // Short calendar straddle (short back 100C @ 5, 100P @ 4 => naked straddle = $2,900)
        let short_cs = StructuredTrade::new(
            "calendar-straddle-short",
            StructureKind::CalendarStraddle,
            TradeDirection::Short,
            CallPut::Call,
            vec![
                (leg(dec(100), front, CallPut::Call), LegPosition::Long),
                (leg(dec(100), front, CallPut::Put), LegPosition::Long),
                (leg(dec(100), back, CallPut::Call), LegPosition::Short),
                (leg(dec(100), back, CallPut::Put), LegPosition::Short),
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
        assert_eq!(scs_res.entry_net_cost, PerContract::new(dec(-500)));
        assert_eq!(scs_res.theoretical_max_loss, None);
        assert_eq!(
            scs_res.capital_required_val,
            Some(dec(2900)).map(PerContract::new)
        );
        assert!(!scs_res.has_static_arb_violation);
    }

    #[test]
    fn dom02_short_straddle_capital_and_roc_use_cboe_margin_and_premium_basis() {
        use chrono::Utc;
        use cs_domain::{HasAccounting, ReturnBasis};

        let entry = Utc.with_ymd_and_hms(2025, 2, 10, 15, 0, 0).unwrap();
        let exit = Utc.with_ymd_and_hms(2025, 2, 12, 15, 0, 0).unwrap();
        let exp = ymd(2025, 2, 21);
        let call = leg(dec(100), exp, CallPut::Call);
        let put = leg(dec(100), exp, CallPut::Put);
        let out = SimulationOutput::new(entry, exit, 99.46, 100.0, None, exit);

        let call_entry = lp(
            dec2(478),
            Some(0.45),
            exp,
            Some(greeks(0.51, 0.03, -0.10, 0.12)),
        );
        let put_entry = lp(
            dec2(437),
            Some(0.44),
            exp,
            Some(greeks(-0.49, 0.03, -0.09, 0.12)),
        );
        let entry_pricing = CompositePricing::from_legs(vec![
            (call_entry, LegPosition::Short),
            (put_entry, LegPosition::Short),
        ]);
        let exit_pricing = CompositePricing::from_legs(vec![
            (lp(dec2(378), Some(0.30), exp, None), LegPosition::Short),
            (lp(dec2(337), Some(0.30), exp, None), LegPosition::Short),
        ]);

        let structured = StructuredTrade::new(
            "straddle-short",
            StructureKind::Straddle,
            TradeDirection::Short,
            CallPut::Call,
            vec![(call, LegPosition::Short), (put, LegPosition::Short)],
            None,
            false,
        )
        .unwrap();

        let s_res = structured.to_result(entry_pricing, exit_pricing, &out, None);

        assert_eq!(s_res.pnl, PerContract::new(Decimal::from(200)));
        assert_eq!(
            s_res.try_capital_required().unwrap().initial_requirement,
            Decimal::new(290420, 2)
        );
        assert!(
            (s_res.return_on_basis(ReturnBasis::CapitalRequired).unwrap() - (200.0 / 2904.20))
                .abs()
                < 1e-12
        );
        assert!(
            (s_res.return_on_basis(ReturnBasis::Premium).unwrap() - (200.0 / 915.0)).abs() < 1e-12
        );
    }

    #[test]
    fn asymmetric_short_iron_butterfly_and_partial_greeks_on_structured_trade() {
        use chrono::Utc;
        use cs_domain::HasAccounting;

        let entry = Utc.with_ymd_and_hms(2025, 2, 10, 15, 0, 0).unwrap();
        let exit = Utc.with_ymd_and_hms(2025, 2, 11, 15, 0, 0).unwrap();
        let exp = ymd(2025, 3, 21);

        // Put wing = 100 - 90 = 10, call wing = 105 - 100 = 5 => wider wing = 10.
        let trade = StructuredTrade::new(
            "iron-butterfly-short",
            StructureKind::IronButterfly,
            TradeDirection::Short,
            CallPut::Call,
            vec![
                (leg(dec(100), exp, CallPut::Call), LegPosition::Short),
                (leg(dec(100), exp, CallPut::Put), LegPosition::Short),
                (leg(dec(105), exp, CallPut::Call), LegPosition::Long),
                (leg(dec(90), exp, CallPut::Put), LegPosition::Long),
            ],
            Some(PerShare::new(dec(10))),
            true,
        )
        .unwrap();

        // Net credit = (2.50 + 2.50) - (1.00 + 1.00) = 3.00/sh ($300/contract).
        // One leg missing Greeks => all net Greeks must be None.
        let pricing = CompositePricing::from_legs(vec![
            (
                lp(
                    dec2(250),
                    Some(0.30),
                    exp,
                    Some(greeks(0.5, 0.02, -0.05, 0.1)),
                ),
                LegPosition::Short,
            ),
            (lp(dec2(250), Some(0.30), exp, None), LegPosition::Short),
            (lp(dec2(100), Some(0.30), exp, None), LegPosition::Long),
            (lp(dec2(100), Some(0.30), exp, None), LegPosition::Long),
        ]);
        let out = SimulationOutput::new(entry, exit, 100.0, 100.0, None, exit);
        let res = trade.to_result(pricing.clone(), pricing, &out, None);

        assert_eq!(
            res.theoretical_max_loss,
            Some(dec(700)).map(PerContract::new)
        );
        assert_eq!(
            res.try_capital_required().unwrap().initial_requirement,
            dec(700)
        );
        assert_eq!(res.net_delta, None);
        assert_eq!(res.net_gamma, None);
        assert_eq!(res.net_theta, None);
        assert_eq!(res.net_vega, None);
    }

    #[test]
    fn prg04_leg_execution_record_populates_raw_unsigned_entry_greeks_or_none() {
        use chrono::Utc;
        let entry = Utc.with_ymd_and_hms(2025, 2, 10, 15, 0, 0).unwrap();
        let exit = Utc.with_ymd_and_hms(2025, 2, 12, 15, 0, 0).unwrap();
        let front = ymd(2025, 2, 21);
        let back = ymd(2025, 3, 21);
        let trade = StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(dec(100), front, CallPut::Call), LegPosition::Short),
                (leg(dec(100), back, CallPut::Call), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let entry_pricing = CompositePricing::from_legs(vec![
            (
                lp(
                    dec2(300),
                    Some(0.50),
                    front,
                    Some(greeks(0.52, 0.04, -0.15, 0.08)),
                ),
                LegPosition::Short,
            ),
            (lp(dec2(500), None, back, None), LegPosition::Long),
        ]);
        let exit_pricing = CompositePricing::from_legs(vec![
            (lp(dec2(150), Some(0.30), front, None), LegPosition::Short),
            (lp(dec2(400), Some(0.32), back, None), LegPosition::Long),
        ]);
        let out = SimulationOutput::new(entry, exit, 100.0, 101.0, None, exit);
        let res = trade.to_result(entry_pricing, exit_pricing, &out, None);

        // Short leg keeps raw unsigned per-share option Greeks.
        assert_eq!(res.legs[0].entry_delta, Some(0.52));
        assert_eq!(res.legs[0].entry_gamma, Some(0.04));
        assert_eq!(res.legs[0].entry_theta, Some(-0.15));
        assert_eq!(res.legs[0].entry_vega, Some(0.08));
        // Leg with unsolved IV keeps None (R2).
        assert_eq!(res.legs[1].entry_delta, None);
        assert_eq!(res.legs[1].entry_gamma, None);
        assert_eq!(res.legs[1].entry_theta, None);
        assert_eq!(res.legs[1].entry_vega, None);
        // Net Greeks stay None when any leg is missing Greeks (S02).
        assert_eq!(res.net_delta, None);
    }

    #[test]
    fn four_strike_condor_and_iron_condor_capital_bpr_parity_and_static_arb() {
        use chrono::Utc;
        use cs_domain::{
            margin_engine_for_config, BprInputs, HasAccounting, MarginConfig, MarginMode,
            OptionLegInput, OptionRight,
        };

        let entry = Utc.with_ymd_and_hms(2025, 2, 10, 15, 0, 0).unwrap();
        let exit = Utc.with_ymd_and_hms(2025, 2, 12, 15, 0, 0).unwrap();
        let exp = ymd(2025, 3, 21);
        let out = SimulationOutput::new(entry, exit, 100.0, 100.0, None, exit);
        let margin_cfg = MarginConfig {
            mode: MarginMode::RegT,
            ..MarginConfig::default()
        };
        let engine = margin_engine_for_config(&margin_cfg).expect("RegT engine");

        let assert_bpr_parity = |trade: &StructuredTrade,
                                 entry_px: &CompositePricing,
                                 exit_px: &CompositePricing,
                                 expected_cap: Decimal,
                                 expected_ml: Decimal,
                                 expected_arb: bool| {
            let res = trade.to_result(entry_px.clone(), exit_px.clone(), &out, None);
            assert_eq!(
                res.theoretical_max_loss,
                Some(expected_ml).map(PerContract::new),
                "{}",
                trade.vehicle_id()
            );
            assert_eq!(
                res.capital_required_val,
                Some(expected_cap).map(PerContract::new),
                "{}",
                trade.vehicle_id()
            );
            assert_eq!(
                res.try_capital_required().unwrap().initial_requirement,
                expected_cap,
                "{}",
                trade.vehicle_id()
            );
            assert_eq!(
                res.has_static_arb_violation,
                expected_arb,
                "{}",
                trade.vehicle_id()
            );
            let bpr_legs: Vec<OptionLegInput> = trade
                .legs_slice()
                .iter()
                .zip(entry_px.legs.iter())
                .map(|((l, pos), (ep, _))| OptionLegInput {
                    right: match l.option_type {
                        CallPut::Call => OptionRight::Call,
                        CallPut::Put => OptionRight::Put,
                    },
                    strike: l.strike.value(),
                    expiry: l.expiration,
                    qty: match pos {
                        LegPosition::Long => 1,
                        LegPosition::Short => -1,
                    },
                    mark_premium: ep.price,
                })
                .collect();
            let snap = engine.compute_snapshot(
                &BprInputs {
                    ts: entry,
                    underlying_symbol: "TEST".to_string(),
                    underlying_spot: dec(100),
                    option_legs: bpr_legs,
                    hedge: None,
                },
                &margin_cfg,
            );
            assert_eq!(
                (snap.option_initial, snap.option_maint),
                (expected_cap, expected_cap),
                "BPR parity {}",
                trade.vehicle_id()
            );
        };

        // 1. Symmetric long call condor (90/95/105/110), debit 2 => $200
        let sym_long_condor = StructuredTrade::new(
            "condor-call-long",
            StructureKind::Condor,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(dec(90), exp, CallPut::Call), LegPosition::Long),
                (leg(dec(95), exp, CallPut::Call), LegPosition::Short),
                (leg(dec(105), exp, CallPut::Call), LegPosition::Short),
                (leg(dec(110), exp, CallPut::Call), LegPosition::Long),
            ],
            Some(PerShare::new(dec(5))),
            false,
        )
        .unwrap();
        let sym_long_px = CompositePricing::from_legs(vec![
            (lp(dec(12), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(8), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(3), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(1), Some(0.35), exp, None), LegPosition::Long),
        ]);
        assert_bpr_parity(
            &sym_long_condor,
            &sym_long_px,
            &sym_long_px,
            dec(200),
            dec(200),
            false,
        );
        assert_eq!(
            ExecutableTrade::structure_kind(&sym_long_condor),
            StructureKind::Condor
        );

        // Overpaid long call condor (debit 7 > width 5) flags static arb
        let overpaid_px = CompositePricing::from_legs(vec![
            (lp(dec(15), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(7), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(2), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(1), Some(0.35), exp, None), LegPosition::Long),
        ]);
        let overpaid_res = sym_long_condor.to_result(overpaid_px, sym_long_px.clone(), &out, None);
        assert!(overpaid_res.has_static_arb_violation);

        // 2. Broken-wing asymmetric long call condor (85/95/105/120), debit 3 => max_loss = $800
        // Valid negative exit (-$1) must NOT false-flag static arb.
        let asym_long_condor = StructuredTrade::new(
            "condor-call-long-asym",
            StructureKind::Condor,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(dec(85), exp, CallPut::Call), LegPosition::Long),
                (leg(dec(95), exp, CallPut::Call), LegPosition::Short),
                (leg(dec(105), exp, CallPut::Call), LegPosition::Short),
                (leg(dec(120), exp, CallPut::Call), LegPosition::Long),
            ],
            Some(PerShare::new(dec(15))),
            true,
        )
        .unwrap();
        let asym_long_en = CompositePricing::from_legs(vec![
            (lp(dec(16), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(8), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(6), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(1), Some(0.35), exp, None), LegPosition::Long),
        ]);
        let asym_long_ex = CompositePricing::from_legs(vec![
            (lp(dec(5), Some(0.30), exp, None), LegPosition::Long),
            (lp(dec(4), Some(0.30), exp, None), LegPosition::Short),
            (lp(dec(3), Some(0.30), exp, None), LegPosition::Short),
            (lp(dec(1), Some(0.30), exp, None), LegPosition::Long),
        ]);
        assert_bpr_parity(
            &asym_long_condor,
            &asym_long_en,
            &asym_long_ex,
            dec(800),
            dec(800),
            false,
        );

        // 3. Asymmetric short call condor (85/95/105/120), credit 3 => max_loss = $700
        let asym_short_call = StructuredTrade::new(
            "condor-call-short",
            StructureKind::Condor,
            TradeDirection::Short,
            CallPut::Call,
            vec![
                (leg(dec(85), exp, CallPut::Call), LegPosition::Short),
                (leg(dec(95), exp, CallPut::Call), LegPosition::Long),
                (leg(dec(105), exp, CallPut::Call), LegPosition::Long),
                (leg(dec(120), exp, CallPut::Call), LegPosition::Short),
            ],
            Some(PerShare::new(dec(15))),
            true,
        )
        .unwrap();
        let asym_short_call_px = CompositePricing::from_legs(vec![
            (lp(dec(16), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(8), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(6), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(1), Some(0.35), exp, None), LegPosition::Short),
        ]);
        assert_bpr_parity(
            &asym_short_call,
            &asym_short_call_px,
            &asym_short_call_px,
            dec(700),
            dec(700),
            false,
        );

        // 4. Asymmetric short put condor (85/95/105/120), credit 3 => max_loss = $1,200
        let asym_short_put = StructuredTrade::new(
            "condor-put-short",
            StructureKind::Condor,
            TradeDirection::Short,
            CallPut::Put,
            vec![
                (leg(dec(85), exp, CallPut::Put), LegPosition::Short),
                (leg(dec(95), exp, CallPut::Put), LegPosition::Long),
                (leg(dec(105), exp, CallPut::Put), LegPosition::Long),
                (leg(dec(120), exp, CallPut::Put), LegPosition::Short),
            ],
            Some(PerShare::new(dec(15))),
            true,
        )
        .unwrap();
        let asym_short_put_px = CompositePricing::from_legs(vec![
            (lp(dec(1), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(6), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(8), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(16), Some(0.35), exp, None), LegPosition::Short),
        ]);
        assert_bpr_parity(
            &asym_short_put,
            &asym_short_put_px,
            &asym_short_put_px,
            dec(1200),
            dec(1200),
            false,
        );

        // 5. Asymmetric long put condor (85/95/105/120), debit 3
        // At S=0: 85 - 95 - 105 + 120 = +5; at S=85: 0 - 10 - 20 + 35 = +5; min_payoff = 0 => max_loss = $300
        let asym_long_put = StructuredTrade::new(
            "condor-put-long",
            StructureKind::Condor,
            TradeDirection::Long,
            CallPut::Put,
            vec![
                (leg(dec(85), exp, CallPut::Put), LegPosition::Long),
                (leg(dec(95), exp, CallPut::Put), LegPosition::Short),
                (leg(dec(105), exp, CallPut::Put), LegPosition::Short),
                (leg(dec(120), exp, CallPut::Put), LegPosition::Long),
            ],
            Some(PerShare::new(dec(15))),
            true,
        )
        .unwrap();
        let asym_long_put_px = CompositePricing::from_legs(vec![
            (lp(dec(1), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(6), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(8), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(16), Some(0.35), exp, None), LegPosition::Long),
        ]);
        assert_bpr_parity(
            &asym_long_put,
            &asym_long_put_px,
            &asym_long_put_px,
            dec(300),
            dec(300),
            false,
        );

        // 6. Symmetric & asymmetric short iron condor (85P/95P/105C/120C, put=10, call=15, credit=3 => $1,200)
        let asym_short_ic = StructuredTrade::new(
            "iron-condor-short",
            StructureKind::IronCondor,
            TradeDirection::Short,
            CallPut::Call,
            vec![
                (leg(dec(85), exp, CallPut::Put), LegPosition::Long),
                (leg(dec(95), exp, CallPut::Put), LegPosition::Short),
                (leg(dec(105), exp, CallPut::Call), LegPosition::Short),
                (leg(dec(120), exp, CallPut::Call), LegPosition::Long),
            ],
            Some(PerShare::new(dec(15))),
            true,
        )
        .unwrap();
        let asym_short_ic_px = CompositePricing::from_legs(vec![
            (lp(dec(1), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(3), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(3), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(2), Some(0.35), exp, None), LegPosition::Long),
        ]);
        assert_bpr_parity(
            &asym_short_ic,
            &asym_short_ic_px,
            &asym_short_ic_px,
            dec(1200),
            dec(1200),
            false,
        );
        assert_eq!(
            ExecutableTrade::structure_kind(&asym_short_ic),
            StructureKind::IronCondor
        );

        // Impossible credit (> wider wing 15) flags static arb on short IC
        let impossible_ic_px = CompositePricing::from_legs(vec![
            (lp(dec(1), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(10), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(10), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(2), Some(0.35), exp, None), LegPosition::Long),
        ]);
        let impossible_res =
            asym_short_ic.to_result(impossible_ic_px, asym_short_ic_px.clone(), &out, None);
        assert!(impossible_res.has_static_arb_violation);

        // 7. Asymmetric long iron condor (85P/95P/105C/120C, debit=3 => $300)
        let asym_long_ic = StructuredTrade::new(
            "iron-condor-long",
            StructureKind::IronCondor,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(dec(85), exp, CallPut::Put), LegPosition::Short),
                (leg(dec(95), exp, CallPut::Put), LegPosition::Long),
                (leg(dec(105), exp, CallPut::Call), LegPosition::Long),
                (leg(dec(120), exp, CallPut::Call), LegPosition::Short),
            ],
            Some(PerShare::new(dec(15))),
            true,
        )
        .unwrap();
        let asym_long_ic_px = CompositePricing::from_legs(vec![
            (lp(dec(1), Some(0.35), exp, None), LegPosition::Short),
            (lp(dec(3), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(3), Some(0.35), exp, None), LegPosition::Long),
            (lp(dec(2), Some(0.35), exp, None), LegPosition::Short),
        ]);
        assert_bpr_parity(
            &asym_long_ic,
            &asym_long_ic_px,
            &asym_long_ic_px,
            dec(300),
            dec(300),
            false,
        );
    }
}
