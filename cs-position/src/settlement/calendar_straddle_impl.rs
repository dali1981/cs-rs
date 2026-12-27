//! ExecutableTrade implementation for CalendarStraddle

use super::traits::ExecutableTrade;
use super::types::ExecutionError;
use super::types::{ExecutionConfig, SimulationOutput};
use crate::attribution::LegAttributionCalculator;
use cs_domain::{CalendarStraddle, CalendarStraddleResult, EarningsEvent, CONTRACT_MULTIPLIER};
use cs_pricing::composite_pricer::{CalendarStraddleCompositePricer, CompositePricing};
use rust_decimal::Decimal;

impl ExecutableTrade for CalendarStraddle {
    type Pricer = CalendarStraddleCompositePricer;
    type Pricing = CompositePricing;
    type Result = CalendarStraddleResult;

    fn symbol(&self) -> Option<&str> {
        Some(self.symbol())
    }

    fn trade_type() -> cs_domain::TradeType {
        cs_domain::TradeType::CalendarStraddle
    }

    fn validate_entry(
        pricing: &CompositePricing,
        config: &ExecutionConfig,
    ) -> Result<(), ExecutionError> {
        // CalendarStraddle legs: [0]=short_call, [1]=short_put, [2]=long_call, [3]=long_put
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

        // Validate: Calendar straddle must have positive entry cost (pay debit)
        if pricing.net_cost <= Decimal::ZERO {
            return Err(ExecutionError::InvalidSpread(format!(
                "Negative entry cost: {} (should pay debit)",
                pricing.net_cost,
            )));
        }

        // Validate: Entry cost must be reasonable
        if pricing.net_cost < config.min_entry_cost {
            return Err(ExecutionError::InvalidSpread(format!(
                "Entry cost too small: {} < {}",
                pricing.net_cost, config.min_entry_cost,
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
    ) -> CalendarStraddleResult {
        // CalendarStraddle legs: [0]=short_call, [1]=short_put, [2]=long_call, [3]=long_put
        let short_call_entry = &entry_pricing.legs[0].0;
        let short_put_entry = &entry_pricing.legs[1].0;
        let long_call_entry = &entry_pricing.legs[2].0;
        let long_put_entry = &entry_pricing.legs[3].0;

        let short_call_exit = &exit_pricing.legs[0].0;
        let short_put_exit = &exit_pricing.legs[1].0;
        let long_call_exit = &exit_pricing.legs[2].0;
        let long_put_exit = &exit_pricing.legs[3].0;

        // Calculate GROSS P&L (trading costs applied separately via ApplyCosts trait)
        let pnl_per_share = exit_pricing.net_cost - entry_pricing.net_cost;
        let pnl = pnl_per_share * Decimal::from(CONTRACT_MULTIPLIER);
        let pnl_pct = if entry_pricing.net_cost.abs() > Decimal::ZERO {
            (pnl / (entry_pricing.net_cost.abs() * Decimal::from(CONTRACT_MULTIPLIER)))
                * Decimal::from(100)
        } else {
            Decimal::ZERO
        };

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

        // Average IV for short and long straddles
        let short_iv_entry = match (short_call_entry.iv, short_put_entry.iv) {
            (Some(c), Some(p)) => Some((c + p) / 2.0),
            (Some(c), None) => Some(c),
            (None, Some(p)) => Some(p),
            _ => None,
        };

        let long_iv_entry = match (long_call_entry.iv, long_put_entry.iv) {
            (Some(c), Some(p)) => Some((c + p) / 2.0),
            (Some(c), None) => Some(c),
            (None, Some(p)) => Some(p),
            _ => None,
        };

        let short_iv_exit = match (short_call_exit.iv, short_put_exit.iv) {
            (Some(c), Some(p)) => Some((c + p) / 2.0),
            (Some(c), None) => Some(c),
            (None, Some(p)) => Some(p),
            _ => None,
        };

        let long_iv_exit = match (long_call_exit.iv, long_put_exit.iv) {
            (Some(c), Some(p)) => Some((c + p) / 2.0),
            (Some(c), None) => Some(c),
            (None, Some(p)) => Some(p),
            _ => None,
        };

        let iv_ratio_entry = match (short_iv_entry, long_iv_entry) {
            (Some(short), Some(long)) if long > 0.0 => Some(short / long),
            _ => None,
        };

        // P&L attribution using leg-by-leg approach
        let (delta_pnl, gamma_pnl, theta_pnl, vega_pnl, unexplained_pnl) =
            LegAttributionCalculator::attribute_optional(
                self.symbol(),
                &entry_pricing,
                &exit_pricing,
                output,
                pnl,
            );

        CalendarStraddleResult {
            symbol: self.symbol().to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            short_strike: self.short_call.strike,
            long_strike: self.long_call.strike,
            short_expiry: self.short_call.expiration,
            long_expiry: self.long_call.expiration,
            entry_time: output.entry_time,
            short_call_entry: short_call_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            short_put_entry: short_put_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_call_entry: long_call_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_put_entry: long_put_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            entry_cost: entry_pricing.net_cost * Decimal::from(CONTRACT_MULTIPLIER),
            exit_time: output.exit_time,
            short_call_exit: short_call_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            short_put_exit: short_put_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_call_exit: long_call_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_put_exit: long_put_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            exit_value: exit_pricing.net_cost * Decimal::from(CONTRACT_MULTIPLIER),
            entry_surface_time: output.entry_surface_time,
            entry_leg_sources: entry_pricing.leg_sources(),
            exit_leg_sources: exit_pricing.leg_sources(),
            entry_pricing_conditions: entry_pricing.conditions.clone(),
            exit_pricing_conditions: exit_pricing.conditions.clone(),
            exit_surface_time: Some(output.exit_surface_time),
            pnl,
            pnl_pct,
            net_delta,
            net_gamma,
            net_theta,
            net_vega,
            short_iv_entry,
            long_iv_entry,
            short_iv_exit,
            long_iv_exit,
            iv_ratio_entry,
            delta_pnl,
            gamma_pnl,
            theta_pnl,
            vega_pnl,
            unexplained_pnl,
            spot_at_entry: output.entry_spot,
            spot_at_exit: output.exit_spot,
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
    ) -> CalendarStraddleResult {
        let failure_reason = cs_domain::FailureReason::from(&error);

        CalendarStraddleResult {
            symbol: self.symbol().to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            short_strike: self.short_call.strike,
            long_strike: self.long_call.strike,
            short_expiry: self.short_call.expiration,
            long_expiry: self.long_call.expiration,
            entry_time: output.entry_time,
            short_call_entry: Decimal::ZERO,
            short_put_entry: Decimal::ZERO,
            long_call_entry: Decimal::ZERO,
            long_put_entry: Decimal::ZERO,
            entry_cost: Decimal::ZERO,
            exit_time: output.exit_time,
            short_call_exit: Decimal::ZERO,
            short_put_exit: Decimal::ZERO,
            long_call_exit: Decimal::ZERO,
            long_put_exit: Decimal::ZERO,
            exit_value: Decimal::ZERO,
            entry_surface_time: None,
            entry_leg_sources: cs_domain::LegSources::default(),
            exit_leg_sources: cs_domain::LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            pnl: Decimal::ZERO,
            pnl_pct: Decimal::ZERO,
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            short_iv_entry: None,
            long_iv_entry: None,
            short_iv_exit: None,
            long_iv_exit: None,
            iv_ratio_entry: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 0.0,
            spot_at_exit: 0.0,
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
