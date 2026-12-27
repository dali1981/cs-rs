//! ExecutableTrade implementation for CalendarSpread

use super::traits::ExecutableTrade;
use super::types::ExecutionError;
use super::types::{ExecutionConfig, SimulationOutput};
use crate::attribution::LegAttributionCalculator;
use cs_domain::{CalendarSpread, CalendarSpreadResult, EarningsEvent, CONTRACT_MULTIPLIER};
use cs_pricing::composite_pricer::{CalendarSpreadPricer, CompositePricing};
use rust_decimal::Decimal;

impl ExecutableTrade for CalendarSpread {
    type Pricer = CalendarSpreadPricer;
    type Pricing = CompositePricing;
    type Result = CalendarSpreadResult;

    fn symbol(&self) -> Option<&str> {
        Some(self.symbol())
    }

    fn trade_type() -> cs_domain::TradeType {
        cs_domain::TradeType::CalendarSpread
    }

    fn validate_entry(
        pricing: &CompositePricing,
        config: &ExecutionConfig,
    ) -> Result<(), ExecutionError> {
        // CalendarSpread legs: [0]=short_leg, [1]=long_leg
        let short_leg = &pricing.legs[0].0;
        let long_leg = &pricing.legs[1].0;

        // Validate max IV at entry
        if let Some(max_iv) = config.max_leg_iv {
            if let Some(short_iv) = short_leg.iv {
                if short_iv > max_iv {
                    return Err(ExecutionError::InvalidSpread(format!(
                        "Short leg IV above max_leg_iv: {:.1}% > {:.1}% (unreliable pricing)",
                        short_iv * 100.0,
                        max_iv * 100.0,
                    )));
                }
            }
            if let Some(long_iv) = long_leg.iv {
                if long_iv > max_iv {
                    return Err(ExecutionError::InvalidSpread(format!(
                        "Long leg IV above max_leg_iv: {:.1}% > {:.1}% (unreliable pricing)",
                        long_iv * 100.0,
                        max_iv * 100.0,
                    )));
                }
            }
        }

        // Validate: Calendar spread must have positive entry cost (long > short)
        if pricing.net_cost <= Decimal::ZERO {
            return Err(ExecutionError::InvalidSpread(format!(
                "Negative entry cost: {} (short={}, long={})",
                pricing.net_cost, short_leg.price, long_leg.price,
            )));
        }

        // Validate: Entry cost must be reasonable
        if pricing.net_cost < config.min_entry_cost {
            return Err(ExecutionError::InvalidSpread(format!(
                "Entry cost too small: {} < {} (short={}, long={})",
                pricing.net_cost, config.min_entry_cost, short_leg.price, long_leg.price,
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
    ) -> CalendarSpreadResult {
        // CalendarSpread legs: [0]=short_leg, [1]=long_leg
        let short_entry = &entry_pricing.legs[0].0;
        let long_entry = &entry_pricing.legs[1].0;
        let short_exit = &exit_pricing.legs[0].0;
        let long_exit = &exit_pricing.legs[1].0;

        // Calculate GROSS P&L (trading costs applied separately via ApplyCosts trait)
        let pnl_per_share = exit_pricing.net_cost - entry_pricing.net_cost;
        let pnl = pnl_per_share * Decimal::from(CONTRACT_MULTIPLIER);
        let pnl_pct = if entry_pricing.net_cost.abs() > Decimal::ZERO {
            (pnl / (entry_pricing.net_cost.abs() * Decimal::from(CONTRACT_MULTIPLIER)))
                * Decimal::from(100)
        } else {
            Decimal::ZERO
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

        CalendarSpreadResult {
            symbol: self.symbol().to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            strike: self.strike(),
            long_strike: if self.short_leg.strike != self.long_leg.strike {
                Some(self.long_leg.strike)
            } else {
                None
            },
            option_type: self.option_type(),
            short_expiry: self.short_expiry(),
            long_expiry: self.long_expiry(),
            entry_time: output.entry_time,
            short_entry_price: short_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_entry_price: long_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            entry_cost: entry_pricing.net_cost * Decimal::from(CONTRACT_MULTIPLIER),
            exit_time: output.exit_time,
            short_exit_price: short_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            long_exit_price: long_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            exit_value: exit_pricing.net_cost * Decimal::from(CONTRACT_MULTIPLIER),
            entry_surface_time: output.entry_surface_time,
            entry_leg_sources: entry_pricing.leg_sources(),
            exit_leg_sources: exit_pricing.leg_sources(),
            entry_pricing_conditions: entry_pricing.conditions.clone(),
            exit_pricing_conditions: exit_pricing.conditions.clone(),
            exit_surface_time: Some(output.exit_surface_time),
            pnl,
            pnl_per_contract: pnl,
            pnl_pct,
            short_delta: short_entry.greeks.map(|g| g.delta),
            short_gamma: short_entry.greeks.map(|g| g.gamma),
            short_theta: short_entry.greeks.map(|g| g.theta),
            short_vega: short_entry.greeks.map(|g| g.vega),
            long_delta: long_entry.greeks.map(|g| g.delta),
            long_gamma: long_entry.greeks.map(|g| g.gamma),
            long_theta: long_entry.greeks.map(|g| g.theta),
            long_vega: long_entry.greeks.map(|g| g.vega),
            iv_short_entry: short_entry.iv,
            iv_long_entry: long_entry.iv,
            iv_short_exit: short_exit.iv,
            iv_long_exit: long_exit.iv,
            iv_ratio_entry: match (short_entry.iv, long_entry.iv) {
                (Some(short_iv), Some(long_iv)) if long_iv > 0.0 => Some(short_iv / long_iv),
                _ => None,
            },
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
    ) -> CalendarSpreadResult {
        let failure_reason = cs_domain::FailureReason::from(&error);

        CalendarSpreadResult {
            symbol: self.symbol().to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            strike: self.strike(),
            long_strike: if self.short_leg.strike != self.long_leg.strike {
                Some(self.long_leg.strike)
            } else {
                None
            },
            option_type: self.option_type(),
            short_expiry: self.short_expiry(),
            long_expiry: self.long_expiry(),
            entry_time: output.entry_time,
            short_entry_price: Decimal::ZERO,
            long_entry_price: Decimal::ZERO,
            entry_cost: Decimal::ZERO,
            exit_time: output.exit_time,
            short_exit_price: Decimal::ZERO,
            long_exit_price: Decimal::ZERO,
            exit_value: Decimal::ZERO,
            entry_surface_time: None,
            entry_leg_sources: cs_domain::LegSources::default(),
            exit_leg_sources: cs_domain::LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            pnl: Decimal::ZERO,
            pnl_per_contract: Decimal::ZERO,
            pnl_pct: Decimal::ZERO,
            short_delta: None,
            short_gamma: None,
            short_theta: None,
            short_vega: None,
            long_delta: None,
            long_gamma: None,
            long_theta: None,
            long_vega: None,
            iv_short_entry: None,
            iv_long_entry: None,
            iv_short_exit: None,
            iv_long_exit: None,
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
