//! ExecutableTrade implementation for IronButterfly

use super::traits::ExecutableTrade;
use super::types::ExecutionError;
use super::types::{ExecutionConfig, SimulationOutput};
use crate::attribution::LegAttributionCalculator;
use cs_domain::{EarningsEvent, IronButterfly, IronButterflyResult, CONTRACT_MULTIPLIER};
use cs_pricing::composite_pricer::{CompositePricing, IronButterflyCompositePricer};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

impl ExecutableTrade for IronButterfly {
    type Pricer = IronButterflyCompositePricer;
    type Pricing = CompositePricing;
    type Result = IronButterflyResult;

    fn symbol(&self) -> Option<&str> {
        Some(self.symbol())
    }

    fn trade_type() -> cs_domain::TradeType {
        cs_domain::TradeType::IronButterfly
    }

    fn validate_entry(
        pricing: &CompositePricing,
        config: &ExecutionConfig,
    ) -> Result<(), ExecutionError> {
        // IronButterfly legs: [0]=short_call, [1]=short_put, [2]=long_call, [3]=long_put
        let short_call = &pricing.legs[0].0;
        let short_put = &pricing.legs[1].0;
        let long_call = &pricing.legs[2].0;
        let long_put = &pricing.legs[3].0;

        // Validate max IV at entry
        if let Some(max_iv) = config.max_leg_iv {
            for (leg_name, leg_iv) in [
                ("short call", short_call.iv),
                ("short put", short_put.iv),
                ("long call", long_call.iv),
                ("long put", long_put.iv),
            ] {
                if let Some(iv) = leg_iv {
                    if iv > max_iv {
                        return Err(ExecutionError::InvalidSpread(format!(
                            "{} IV above max_leg_iv: {:.1}% > {:.1}% (unreliable pricing)",
                            leg_name,
                            iv * 100.0,
                            max_iv * 100.0,
                        )));
                    }
                }
            }
        }

        // Iron butterfly receives credit (net_cost is negative for credit)
        // CompositePricing uses: Long=pay(+), Short=receive(-)
        // So net_credit = -net_cost for iron butterfly
        let net_credit = -pricing.net_cost;

        // Validate: Iron butterfly must receive credit
        if net_credit <= Decimal::ZERO {
            return Err(ExecutionError::InvalidSpread(format!(
                "Invalid iron butterfly: net_credit={} (should be positive credit)",
                net_credit,
            )));
        }

        // Validate: Entry credit must be reasonable
        if net_credit < config.min_entry_cost {
            return Err(ExecutionError::InvalidSpread(format!(
                "Entry credit too small: {} < {}",
                net_credit, config.min_entry_cost,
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
    ) -> IronButterflyResult {
        // IronButterfly legs: [0]=short_call, [1]=short_put, [2]=long_call, [3]=long_put
        let short_call_entry = &entry_pricing.legs[0].0;
        let short_put_entry = &entry_pricing.legs[1].0;
        let long_call_entry = &entry_pricing.legs[2].0;
        let long_put_entry = &entry_pricing.legs[3].0;

        let short_call_exit = &exit_pricing.legs[0].0;
        let short_put_exit = &exit_pricing.legs[1].0;
        let long_call_exit = &exit_pricing.legs[2].0;
        let long_put_exit = &exit_pricing.legs[3].0;

        // Net credit = -net_cost (since short legs give credit)
        let entry_credit = -entry_pricing.net_cost;
        let exit_cost = -exit_pricing.net_cost;

        // Calculate GROSS P&L (trading costs applied separately via ApplyCosts trait)
        let pnl_per_share = entry_credit - exit_cost;
        let pnl = pnl_per_share * Decimal::from(CONTRACT_MULTIPLIER);
        let pnl_pct = if entry_credit.abs() > Decimal::ZERO {
            (pnl / (entry_credit.abs() * Decimal::from(CONTRACT_MULTIPLIER))) * Decimal::from(100)
        } else {
            Decimal::ZERO
        };

        // Calculate wider wing width and exact terminal max loss via shared payoff module
        let wing_width = IronButterflyTrade::wing_width(self);
        let max_loss = cs_domain::payoff::theoretical_max_loss_per_share(
            &cs_domain::CompositeTrade::legs(self),
            entry_pricing.net_cost,
        )
        .unwrap_or_else(|| (wing_width - entry_credit).max(Decimal::ZERO))
            * Decimal::from(CONTRACT_MULTIPLIER);

        // Net Greeks from CompositePricing (already computed with signs)
        let net_delta = entry_pricing
            .net_delta
            .map(|v| v * CONTRACT_MULTIPLIER as f64);
        let net_gamma = entry_pricing
            .net_gamma
            .map(|v| v * CONTRACT_MULTIPLIER as f64);
        let net_theta = entry_pricing
            .net_theta
            .map(|v| v * CONTRACT_MULTIPLIER as f64);
        let net_vega = entry_pricing
            .net_vega
            .map(|v| v * CONTRACT_MULTIPLIER as f64);

        // Average IV
        let iv_entry = entry_pricing.avg_iv;
        let iv_exit = exit_pricing.avg_iv;
        let iv_crush = match (iv_entry, iv_exit) {
            (Some(entry), Some(exit)) => Some(entry - exit),
            _ => None,
        };

        // P&L attribution using leg-by-leg approach
        let (delta_pnl, gamma_pnl, theta_pnl, vega_pnl, unexplained_pnl) =
            LegAttributionCalculator::attribute_optional(
                IronButterflyTrade::symbol(self),
                &entry_pricing,
                &exit_pricing,
                output,
                pnl,
            );

        // Breakeven calculation
        let center_strike_f64 = self.center_strike().value().to_f64().unwrap_or(0.0);
        let credit_per_share = entry_credit.to_f64().unwrap_or(0.0);
        let breakeven_up = center_strike_f64 + credit_per_share;
        let breakeven_down = center_strike_f64 - credit_per_share;
        let within_breakeven =
            output.exit_spot >= breakeven_down && output.exit_spot <= breakeven_up;

        let spot_move = output.exit_spot - output.entry_spot;
        let spot_move_pct = if output.entry_spot != 0.0 {
            (spot_move / output.entry_spot) * 100.0
        } else {
            0.0
        };

        IronButterflyResult {
            symbol: self.symbol().to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            direction: cs_domain::IronButterflyDirection::Short,
            center_strike: self.center_strike(),
            upper_strike: self.upper_strike(),
            lower_strike: self.lower_strike(),
            expiration: self.expiration(),
            wing_width,
            entry_time: output.entry_time,
            short_call_entry: short_call_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            short_put_entry: short_put_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_call_entry: long_call_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_put_entry: long_put_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            entry_credit: entry_credit * Decimal::from(CONTRACT_MULTIPLIER),
            exit_time: output.exit_time,
            short_call_exit: short_call_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            short_put_exit: short_put_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_call_exit: long_call_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_put_exit: long_put_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            exit_cost: exit_cost * Decimal::from(CONTRACT_MULTIPLIER),
            entry_surface_time: output.entry_surface_time,
            entry_leg_sources: entry_pricing.leg_sources(),
            exit_leg_sources: exit_pricing.leg_sources(),
            entry_pricing_conditions: entry_pricing.conditions.clone(),
            exit_pricing_conditions: exit_pricing.conditions.clone(),
            exit_surface_time: Some(output.exit_surface_time),
            pnl,
            pnl_pct,
            max_loss,
            net_delta,
            net_gamma,
            net_theta,
            net_vega,
            iv_entry,
            iv_exit,
            iv_crush,
            delta_pnl,
            gamma_pnl,
            theta_pnl,
            vega_pnl,
            unexplained_pnl,
            spot_at_entry: output.entry_spot,
            spot_at_exit: output.exit_spot,
            spot_move,
            spot_move_pct,
            breakeven_up,
            breakeven_down,
            within_breakeven,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None, // Costs applied separately via ApplyCosts trait
            bpr_timeline: None,
        }
    }

    fn to_failed_result(
        &self,
        output: &SimulationOutput,
        event: Option<&EarningsEvent>,
        error: ExecutionError,
    ) -> IronButterflyResult {
        let failure_reason = cs_domain::FailureReason::from(&error);

        IronButterflyResult {
            symbol: self.symbol().to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            direction: cs_domain::IronButterflyDirection::Short,
            center_strike: self.center_strike(),
            upper_strike: self.upper_strike(),
            lower_strike: self.lower_strike(),
            expiration: self.expiration(),
            wing_width: IronButterflyTrade::wing_width(self),
            entry_time: output.entry_time,
            short_call_entry: Decimal::ZERO,
            short_put_entry: Decimal::ZERO,
            long_call_entry: Decimal::ZERO,
            long_put_entry: Decimal::ZERO,
            entry_credit: Decimal::ZERO,
            exit_time: output.exit_time,
            short_call_exit: Decimal::ZERO,
            short_put_exit: Decimal::ZERO,
            long_call_exit: Decimal::ZERO,
            long_put_exit: Decimal::ZERO,
            exit_cost: Decimal::ZERO,
            entry_surface_time: None,
            entry_leg_sources: cs_domain::LegSources::default(),
            exit_leg_sources: cs_domain::LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            pnl: Decimal::ZERO,
            pnl_pct: Decimal::ZERO,
            max_loss: Decimal::ZERO,
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            iv_crush: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 0.0,
            spot_at_exit: 0.0,
            spot_move: 0.0,
            spot_move_pct: 0.0,
            breakeven_up: 0.0,
            breakeven_down: 0.0,
            within_breakeven: false,
            success: false,
            failure_reason: Some(failure_reason),
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
        }
    }
}

// ============================================================================
// LongIronButterfly ExecutableTrade implementation
// ============================================================================

use cs_domain::{IronButterflyDirection, IronButterflyTrade, LongIronButterfly};
use cs_pricing::composite_pricer::LongIronButterflyCompositePricer;

impl ExecutableTrade for LongIronButterfly {
    type Pricer = LongIronButterflyCompositePricer;
    type Pricing = CompositePricing;
    type Result = IronButterflyResult;

    fn symbol(&self) -> Option<&str> {
        Some(IronButterflyTrade::symbol(self))
    }

    fn trade_type() -> cs_domain::TradeType {
        cs_domain::TradeType::IronButterfly // Same result type, different direction
    }

    fn validate_entry(
        pricing: &CompositePricing,
        config: &ExecutionConfig,
    ) -> Result<(), ExecutionError> {
        // LongIronButterfly legs: [0]=center_call, [1]=center_put, [2]=upper_call, [3]=lower_put
        let center_call = &pricing.legs[0].0;
        let center_put = &pricing.legs[1].0;
        let upper_call = &pricing.legs[2].0;
        let lower_put = &pricing.legs[3].0;

        // Validate max IV at entry
        if let Some(max_iv) = config.max_leg_iv {
            for (leg_name, leg_iv) in [
                ("center call", center_call.iv),
                ("center put", center_put.iv),
                ("upper call", upper_call.iv),
                ("lower put", lower_put.iv),
            ] {
                if let Some(iv) = leg_iv {
                    if iv > max_iv {
                        return Err(ExecutionError::InvalidSpread(format!(
                            "{} IV above max_leg_iv: {:.1}% > {:.1}% (unreliable pricing)",
                            leg_name,
                            iv * 100.0,
                            max_iv * 100.0,
                        )));
                    }
                }
            }
        }

        // Long iron butterfly PAYS debit (net_cost is positive for debit)
        // CompositePricing uses: Long=pay(+), Short=receive(-)
        let net_debit = pricing.net_cost;

        // Validate: Long iron butterfly must pay debit
        if net_debit <= Decimal::ZERO {
            return Err(ExecutionError::InvalidSpread(format!(
                "Invalid long iron butterfly: net_debit={} (should be positive debit)",
                net_debit,
            )));
        }

        // Validate: Entry debit must be reasonable
        if net_debit < config.min_entry_cost {
            return Err(ExecutionError::InvalidSpread(format!(
                "Entry debit too small: {} < {}",
                net_debit, config.min_entry_cost,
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
    ) -> IronButterflyResult {
        // LongIronButterfly legs: [0]=center_call, [1]=center_put, [2]=upper_call, [3]=lower_put
        let center_call_entry = &entry_pricing.legs[0].0;
        let center_put_entry = &entry_pricing.legs[1].0;
        let upper_call_entry = &entry_pricing.legs[2].0;
        let lower_put_entry = &entry_pricing.legs[3].0;

        let center_call_exit = &exit_pricing.legs[0].0;
        let center_put_exit = &exit_pricing.legs[1].0;
        let upper_call_exit = &exit_pricing.legs[2].0;
        let lower_put_exit = &exit_pricing.legs[3].0;

        // Net debit = net_cost (since long legs pay)
        let entry_debit = entry_pricing.net_cost;
        let exit_credit = exit_pricing.net_cost; // What we receive when closing

        // Calculate GROSS P&L: we paid entry_debit, received exit_credit
        let pnl_per_share = exit_credit - entry_debit;
        let pnl = pnl_per_share * Decimal::from(CONTRACT_MULTIPLIER);
        let pnl_pct = if entry_debit.abs() > Decimal::ZERO {
            (pnl / (entry_debit.abs() * Decimal::from(CONTRACT_MULTIPLIER))) * Decimal::from(100)
        } else {
            Decimal::ZERO
        };

        // Wider wing width and exact terminal max loss via shared payoff module
        let wing_width = IronButterflyTrade::wing_width(self);
        let max_loss = cs_domain::payoff::theoretical_max_loss_per_share(
            &cs_domain::CompositeTrade::legs(self),
            entry_pricing.net_cost,
        )
        .unwrap_or_else(|| entry_debit.max(Decimal::ZERO))
            * Decimal::from(CONTRACT_MULTIPLIER);

        // Net Greeks from CompositePricing (already computed with signs)
        let net_delta = entry_pricing
            .net_delta
            .map(|v| v * CONTRACT_MULTIPLIER as f64);
        let net_gamma = entry_pricing
            .net_gamma
            .map(|v| v * CONTRACT_MULTIPLIER as f64);
        let net_theta = entry_pricing
            .net_theta
            .map(|v| v * CONTRACT_MULTIPLIER as f64);
        let net_vega = entry_pricing
            .net_vega
            .map(|v| v * CONTRACT_MULTIPLIER as f64);

        // Average IV
        let iv_entry = entry_pricing.avg_iv;
        let iv_exit = exit_pricing.avg_iv;
        let iv_crush = match (iv_entry, iv_exit) {
            (Some(entry), Some(exit)) => Some(entry - exit),
            _ => None,
        };

        // P&L attribution
        let (delta_pnl, gamma_pnl, theta_pnl, vega_pnl, unexplained_pnl) =
            LegAttributionCalculator::attribute_optional(
                IronButterflyTrade::symbol(self),
                &entry_pricing,
                &exit_pricing,
                output,
                pnl,
            );

        // Breakeven calculation for long iron butterfly
        // Long iron butterfly profits when stock moves significantly
        let center_strike_f64 = IronButterflyTrade::center_strike(self)
            .value()
            .to_f64()
            .unwrap_or(0.0);
        let debit_per_share = entry_debit.to_f64().unwrap_or(0.0);
        // Breakeven points: center +/- (wing_width - debit)
        let wing_width_f64 = (self.upper_call.strike.value() - self.center_call.strike.value())
            .to_f64()
            .unwrap_or(0.0);
        let breakeven_up = center_strike_f64 + wing_width_f64 - debit_per_share;
        let breakeven_down = center_strike_f64 - wing_width_f64 + debit_per_share;
        let within_breakeven =
            output.exit_spot >= breakeven_down && output.exit_spot <= breakeven_up;

        let spot_move = output.exit_spot - output.entry_spot;
        let spot_move_pct = if output.entry_spot != 0.0 {
            (spot_move / output.entry_spot) * 100.0
        } else {
            0.0
        };

        IronButterflyResult {
            symbol: IronButterflyTrade::symbol(self).to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            direction: IronButterflyDirection::Long,
            center_strike: IronButterflyTrade::center_strike(self),
            upper_strike: IronButterflyTrade::upper_strike(self),
            lower_strike: IronButterflyTrade::lower_strike(self),
            expiration: IronButterflyTrade::expiration(self),
            wing_width,
            entry_time: output.entry_time,
            // Map leg names to result fields (keeping field names for compatibility)
            short_call_entry: center_call_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            short_put_entry: center_put_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_call_entry: upper_call_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_put_entry: lower_put_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            entry_credit: -entry_debit * Decimal::from(CONTRACT_MULTIPLIER), // Negative because it's a debit
            exit_time: output.exit_time,
            short_call_exit: center_call_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            short_put_exit: center_put_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_call_exit: upper_call_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_put_exit: lower_put_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            exit_cost: exit_credit * Decimal::from(CONTRACT_MULTIPLIER),
            entry_surface_time: output.entry_surface_time,
            entry_leg_sources: entry_pricing.leg_sources(),
            exit_leg_sources: exit_pricing.leg_sources(),
            entry_pricing_conditions: entry_pricing.conditions.clone(),
            exit_pricing_conditions: exit_pricing.conditions.clone(),
            exit_surface_time: Some(output.exit_surface_time),
            pnl,
            pnl_pct,
            max_loss,
            net_delta,
            net_gamma,
            net_theta,
            net_vega,
            iv_entry,
            iv_exit,
            iv_crush,
            delta_pnl,
            gamma_pnl,
            theta_pnl,
            vega_pnl,
            unexplained_pnl,
            spot_at_entry: output.entry_spot,
            spot_at_exit: output.exit_spot,
            spot_move,
            spot_move_pct,
            breakeven_up,
            breakeven_down,
            within_breakeven,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
        }
    }

    fn to_failed_result(
        &self,
        output: &SimulationOutput,
        event: Option<&EarningsEvent>,
        error: ExecutionError,
    ) -> IronButterflyResult {
        let failure_reason = cs_domain::FailureReason::from(&error);

        IronButterflyResult {
            symbol: IronButterflyTrade::symbol(self).to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            direction: IronButterflyDirection::Long,
            center_strike: IronButterflyTrade::center_strike(self),
            upper_strike: IronButterflyTrade::upper_strike(self),
            lower_strike: IronButterflyTrade::lower_strike(self),
            expiration: IronButterflyTrade::expiration(self),
            wing_width: IronButterflyTrade::wing_width(self),
            entry_time: output.entry_time,
            short_call_entry: Decimal::ZERO,
            short_put_entry: Decimal::ZERO,
            long_call_entry: Decimal::ZERO,
            long_put_entry: Decimal::ZERO,
            entry_credit: Decimal::ZERO,
            exit_time: output.exit_time,
            short_call_exit: Decimal::ZERO,
            short_put_exit: Decimal::ZERO,
            long_call_exit: Decimal::ZERO,
            long_put_exit: Decimal::ZERO,
            exit_cost: Decimal::ZERO,
            entry_surface_time: None,
            entry_leg_sources: cs_domain::LegSources::default(),
            exit_leg_sources: cs_domain::LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            pnl: Decimal::ZERO,
            pnl_pct: Decimal::ZERO,
            max_loss: Decimal::ZERO,
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            iv_crush: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 0.0,
            spot_at_exit: 0.0,
            spot_move: 0.0,
            spot_move_pct: 0.0,
            breakeven_up: 0.0,
            breakeven_down: 0.0,
            within_breakeven: false,
            success: false,
            failure_reason: Some(failure_reason),
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone, Utc};
    use cs_analytics::Greeks;
    use cs_domain::{CallPut, LegPosition, OptionLeg, PriceSource, Strike};
    use cs_pricing::LegPricing;

    #[test]
    fn iron_butterfly_partial_leg_greeks_yield_none_net_greeks() {
        let entry = Utc.with_ymd_and_hms(2025, 2, 10, 15, 0, 0).unwrap();
        let exit = Utc.with_ymd_and_hms(2025, 2, 11, 15, 0, 0).unwrap();
        let exp = NaiveDate::from_ymd_opt(2025, 3, 21).unwrap();
        let leg_spec = |k: i64, opt| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::from(k)).unwrap(),
                exp,
                opt,
            )
        };
        let ib = cs_domain::IronButterfly::new(
            leg_spec(100, CallPut::Call),
            leg_spec(100, CallPut::Put),
            leg_spec(110, CallPut::Call),
            leg_spec(90, CallPut::Put),
        )
        .unwrap();

        let leg = |greeks| LegPricing {
            price: Decimal::from(2),
            iv: Some(0.30),
            greeks,
            expiration: exp,
            source: PriceSource::Print,
            conditions: Vec::new(),
        };
        let g = Some(Greeks {
            delta: 0.5,
            gamma: 0.02,
            theta: -0.05,
            vega: 0.1,
            rho: 0.0,
        });
        let partial = CompositePricing::from_legs(vec![
            (leg(g), LegPosition::Short),
            (leg(g), LegPosition::Short),
            (leg(g), LegPosition::Long),
            (leg(None), LegPosition::Long),
        ]);
        let output = SimulationOutput::new(entry, exit, 100.0, 101.0, None, exit);
        let result = ib.to_result(partial.clone(), partial, &output, None);
        assert_eq!(result.net_delta, None);
        assert_eq!(result.net_gamma, None);
        assert_eq!(result.net_theta, None);
        assert_eq!(result.net_vega, None);
    }

    #[test]
    fn asymmetric_short_iron_butterfly_max_loss_and_margin_use_wider_wing() {
        use cs_domain::{CallPut, HasAccounting, LegPosition, OptionLeg, PriceSource, Strike};
        use cs_pricing::LegPricing;

        let entry = Utc.with_ymd_and_hms(2025, 2, 10, 15, 0, 0).unwrap();
        let exit = Utc.with_ymd_and_hms(2025, 2, 11, 15, 0, 0).unwrap();
        let exp = NaiveDate::from_ymd_opt(2025, 3, 21).unwrap();
        let leg_spec = |k: i64, opt| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::from(k)).unwrap(),
                exp,
                opt,
            )
        };
        // Put wing = 100 - 90 = 10, call wing = 105 - 100 = 5 => wider wing = 10.
        let ib = cs_domain::IronButterfly::new(
            leg_spec(100, CallPut::Call),
            leg_spec(100, CallPut::Put),
            leg_spec(105, CallPut::Call),
            leg_spec(90, CallPut::Put),
        )
        .unwrap();
        let leg = |price: Decimal| LegPricing {
            price,
            iv: Some(0.30),
            greeks: None,
            expiration: exp,
            source: PriceSource::Print,
            conditions: Vec::new(),
        };
        // Net credit = (2.50 + 2.50) - (1.00 + 1.00) = 3.00 per share ($300/contract).
        let pricing = CompositePricing::from_legs(vec![
            (leg(Decimal::new(250, 2)), LegPosition::Short),
            (leg(Decimal::new(250, 2)), LegPosition::Short),
            (leg(Decimal::new(100, 2)), LegPosition::Long),
            (leg(Decimal::new(100, 2)), LegPosition::Long),
        ]);
        let output = SimulationOutput::new(entry, exit, 100.0, 100.0, None, exit);
        let result = ib.to_result(pricing.clone(), pricing.clone(), &output, None);

        assert_eq!(result.wing_width, Decimal::from(10));
        assert_eq!(result.max_loss, Decimal::from(700));
        assert_eq!(
            result.try_capital_required().unwrap().initial_requirement,
            Decimal::from(700)
        );

        // Parity with StructuredTrade on the exact same asymmetric legs.
        let structured = cs_domain::StructuredTrade::new(
            "iron-butterfly-short",
            cs_domain::StructureKind::IronButterfly,
            cs_domain::TradeDirection::Short,
            CallPut::Call,
            cs_domain::CompositeTrade::legs(&ib)
                .into_iter()
                .map(|(l, p)| (l.clone(), p))
                .collect(),
            Some(result.wing_width),
            true,
        )
        .unwrap();
        let structured_max_loss = structured
            .theoretical_max_loss_per_share(pricing.net_cost)
            .unwrap()
            * Decimal::from(cs_domain::CONTRACT_MULTIPLIER);
        assert_eq!(result.max_loss, structured_max_loss);

        // Credit >= wider wing clamps max_loss to 0 (no negative loss).
        let huge_credit = CompositePricing::from_legs(vec![
            (leg(Decimal::from(7)), LegPosition::Short),
            (leg(Decimal::from(7)), LegPosition::Short),
            (leg(Decimal::from(1)), LegPosition::Long),
            (leg(Decimal::from(1)), LegPosition::Long),
        ]);
        let zero_loss_res = ib.to_result(huge_credit.clone(), huge_credit, &output, None);
        assert_eq!(zero_loss_res.max_loss, Decimal::ZERO);
    }
}
