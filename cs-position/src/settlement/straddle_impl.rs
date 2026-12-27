//! ExecutableTrade implementation for LongStraddle and ShortStraddle

use super::traits::ExecutableTrade;
use super::types::ExecutionError;
use super::types::{ExecutionConfig, SimulationOutput};
use crate::attribution::LegAttributionCalculator;
use cs_domain::{
    EarningsEvent, LongStraddle, PricingSource, ShortStraddle, StraddleDirection, StraddleResult,
    CONTRACT_MULTIPLIER,
};
use cs_pricing::composite_pricer::{CompositePricer, CompositePricing, ShortStraddlePricer};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

impl ExecutableTrade for LongStraddle {
    type Pricer = CompositePricer;
    type Pricing = CompositePricing;
    type Result = StraddleResult;

    fn symbol(&self) -> &str {
        self.symbol()
    }

    fn trade_type() -> cs_domain::TradeType {
        cs_domain::TradeType::Straddle
    }

    fn validate_entry(
        pricing: &CompositePricing,
        config: &ExecutionConfig,
    ) -> Result<(), ExecutionError> {
        // Validate minimum straddle price (net_cost is positive for debit)
        if pricing.net_cost < config.min_entry_cost {
            return Err(ExecutionError::InvalidSpread(format!(
                "Straddle price too small: {} < {}",
                pricing.net_cost, config.min_entry_cost
            )));
        }

        // Validate entry IV (use average across legs)
        if let Some(max_iv) = config.max_leg_iv {
            if pricing.avg_iv > max_iv {
                return Err(ExecutionError::InvalidSpread(format!(
                    "IV above max_leg_iv: {:.1}% > {:.1}%",
                    pricing.avg_iv * 100.0,
                    max_iv * 100.0
                )));
            }
        }

        Ok(())
    }

    fn to_result(
        &self,
        entry_pricing: CompositePricing,
        exit_pricing: CompositePricing,
        output: &SimulationOutput,
        event: Option<&EarningsEvent>,
    ) -> StraddleResult {
        // Straddle legs: [0] = call (long), [1] = put (long)
        let call_entry = &entry_pricing.legs[0].0;
        let put_entry = &entry_pricing.legs[1].0;
        let call_exit = &exit_pricing.legs[0].0;
        let put_exit = &exit_pricing.legs[1].0;

        // Calculate GROSS P&L (trading costs applied separately via ApplyCosts trait)
        let pnl_per_share = exit_pricing.net_cost - entry_pricing.net_cost;
        let pnl = pnl_per_share * Decimal::from(CONTRACT_MULTIPLIER);
        let pnl_pct = if entry_pricing.net_cost.abs() > Decimal::ZERO {
            (pnl / (entry_pricing.net_cost.abs() * Decimal::from(CONTRACT_MULTIPLIER)))
                * Decimal::from(100)
        } else {
            Decimal::ZERO
        };

        // Net Greeks from CompositePricing (already computed)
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

        // IV
        let iv_entry = if entry_pricing.avg_iv > 0.0 {
            Some(entry_pricing.avg_iv)
        } else {
            None
        };
        let iv_exit = if exit_pricing.avg_iv > 0.0 {
            Some(exit_pricing.avg_iv)
        } else {
            None
        };
        let iv_change = match (iv_entry, iv_exit) {
            (Some(entry), Some(exit)) => Some(((exit - entry) / entry) * 100.0),
            _ => None,
        };

        // Expected move at entry
        let expected_move_pct = if output.entry_spot > 0.0 {
            Some((entry_pricing.net_cost.to_f64().unwrap_or(0.0) / output.entry_spot) * 100.0)
        } else {
            None
        };

        // Spot move
        let spot_move = output.exit_spot - output.entry_spot;
        let spot_move_pct = if output.entry_spot != 0.0 {
            (spot_move / output.entry_spot) * 100.0
        } else {
            0.0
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

        StraddleResult {
            symbol: self.symbol().to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            strike: self.strike(),
            expiration: self.expiration(),
            entry_time: output.entry_time,
            call_entry_price: call_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            put_entry_price: put_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            entry_debit: entry_pricing.net_cost * Decimal::from(CONTRACT_MULTIPLIER),
            exit_time: output.exit_time,
            call_exit_price: call_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            put_exit_price: put_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            exit_credit: exit_pricing.net_cost * Decimal::from(CONTRACT_MULTIPLIER),
            entry_surface_time: output.entry_surface_time,
            entry_leg_sources: entry_pricing.leg_sources(),
            exit_leg_sources: exit_pricing.leg_sources(),
            entry_pricing_conditions: entry_pricing.conditions.clone(),
            exit_pricing_conditions: exit_pricing.conditions.clone(),
            exit_surface_time: Some(output.exit_surface_time),
            exit_pricing_method: PricingSource::Market,
            pnl,
            pnl_pct,
            net_delta,
            net_gamma,
            net_theta,
            net_vega,
            iv_entry,
            iv_exit,
            iv_change,
            delta_pnl,
            gamma_pnl,
            theta_pnl,
            vega_pnl,
            unexplained_pnl,
            spot_at_entry: output.entry_spot,
            spot_at_exit: output.exit_spot,
            spot_move,
            spot_move_pct,
            expected_move_pct,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None, // Costs applied separately via ApplyCosts trait
            bpr_timeline: None,
            direction: Some(StraddleDirection::Long),
        }
    }

    fn to_failed_result(
        &self,
        output: &SimulationOutput,
        event: Option<&EarningsEvent>,
        error: ExecutionError,
    ) -> StraddleResult {
        let failure_reason = cs_domain::FailureReason::from(&error);

        StraddleResult {
            symbol: self.symbol().to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            strike: self.strike(),
            expiration: self.expiration(),
            entry_time: output.entry_time,
            call_entry_price: Decimal::ZERO,
            put_entry_price: Decimal::ZERO,
            entry_debit: Decimal::ZERO,
            exit_time: output.exit_time,
            call_exit_price: Decimal::ZERO,
            put_exit_price: Decimal::ZERO,
            exit_credit: Decimal::ZERO,
            entry_surface_time: None,
            entry_leg_sources: cs_domain::LegSources::default(),
            exit_leg_sources: cs_domain::LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            exit_pricing_method: PricingSource::Market,
            pnl: Decimal::ZERO,
            pnl_pct: Decimal::ZERO,
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            iv_change: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 0.0,
            spot_at_exit: 0.0,
            spot_move: 0.0,
            spot_move_pct: 0.0,
            expected_move_pct: None,
            success: false,
            failure_reason: Some(failure_reason),
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
            direction: Some(StraddleDirection::Long),
        }
    }
}

impl ExecutableTrade for ShortStraddle {
    type Pricer = ShortStraddlePricer;
    type Pricing = CompositePricing;
    type Result = StraddleResult;

    fn symbol(&self) -> &str {
        self.symbol()
    }

    fn trade_type() -> cs_domain::TradeType {
        cs_domain::TradeType::Straddle
    }

    fn validate_entry(
        pricing: &CompositePricing,
        config: &ExecutionConfig,
    ) -> Result<(), ExecutionError> {
        // For short straddle, net_cost is negative (credit received)
        // Validate minimum premium magnitude
        if pricing.net_cost.abs() < config.min_entry_cost {
            return Err(ExecutionError::InvalidSpread(format!(
                "Short straddle premium too small: |{}| < {}",
                pricing.net_cost, config.min_entry_cost
            )));
        }

        // Validate entry IV (use average across legs)
        if let Some(max_iv) = config.max_leg_iv {
            if pricing.avg_iv > max_iv {
                return Err(ExecutionError::InvalidSpread(format!(
                    "IV above max_leg_iv: {:.1}% > {:.1}%",
                    pricing.avg_iv * 100.0,
                    max_iv * 100.0
                )));
            }
        }

        Ok(())
    }

    fn to_result(
        &self,
        entry_pricing: CompositePricing,
        exit_pricing: CompositePricing,
        output: &SimulationOutput,
        event: Option<&EarningsEvent>,
    ) -> StraddleResult {
        // Short straddle legs: [0] = call (short), [1] = put (short)
        let call_entry = &entry_pricing.legs[0].0;
        let put_entry = &entry_pricing.legs[1].0;
        let call_exit = &exit_pricing.legs[0].0;
        let put_exit = &exit_pricing.legs[1].0;

        // Calculate GROSS P&L (trading costs applied separately via ApplyCosts trait)
        // For short position: profit when exit_cost < entry_cost (buying back cheaper)
        let pnl_per_share = exit_pricing.net_cost - entry_pricing.net_cost;
        let pnl = pnl_per_share * Decimal::from(CONTRACT_MULTIPLIER);
        let pnl_pct = if entry_pricing.net_cost.abs() > Decimal::ZERO {
            (pnl / (entry_pricing.net_cost.abs() * Decimal::from(CONTRACT_MULTIPLIER)))
                * Decimal::from(100)
        } else {
            Decimal::ZERO
        };

        // Net Greeks from CompositePricing (already computed with short position signs)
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

        // IV
        let iv_entry = if entry_pricing.avg_iv > 0.0 {
            Some(entry_pricing.avg_iv)
        } else {
            None
        };
        let iv_exit = if exit_pricing.avg_iv > 0.0 {
            Some(exit_pricing.avg_iv)
        } else {
            None
        };
        let iv_change = match (iv_entry, iv_exit) {
            (Some(entry), Some(exit)) => Some(((exit - entry) / entry) * 100.0),
            _ => None,
        };

        // Expected move at entry (credit received as % of spot)
        let expected_move_pct = if output.entry_spot > 0.0 {
            Some((entry_pricing.net_cost.abs().to_f64().unwrap_or(0.0) / output.entry_spot) * 100.0)
        } else {
            None
        };

        // Spot move
        let spot_move = output.exit_spot - output.entry_spot;
        let spot_move_pct = if output.entry_spot != 0.0 {
            (spot_move / output.entry_spot) * 100.0
        } else {
            0.0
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

        StraddleResult {
            symbol: self.symbol().to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            strike: self.strike(),
            expiration: self.expiration(),
            entry_time: output.entry_time,
            call_entry_price: call_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            put_entry_price: put_entry.price * Decimal::from(CONTRACT_MULTIPLIER),
            entry_debit: entry_pricing.net_cost * Decimal::from(CONTRACT_MULTIPLIER), // Negative for short (credit)
            exit_time: output.exit_time,
            call_exit_price: call_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            put_exit_price: put_exit.price * Decimal::from(CONTRACT_MULTIPLIER),
            exit_credit: exit_pricing.net_cost * Decimal::from(CONTRACT_MULTIPLIER), // Negative for short (debit to close)
            entry_surface_time: output.entry_surface_time,
            entry_leg_sources: entry_pricing.leg_sources(),
            exit_leg_sources: exit_pricing.leg_sources(),
            entry_pricing_conditions: entry_pricing.conditions.clone(),
            exit_pricing_conditions: exit_pricing.conditions.clone(),
            exit_surface_time: Some(output.exit_surface_time),
            exit_pricing_method: PricingSource::Market,
            pnl,
            pnl_pct,
            net_delta,
            net_gamma,
            net_theta,
            net_vega,
            iv_entry,
            iv_exit,
            iv_change,
            delta_pnl,
            gamma_pnl,
            theta_pnl,
            vega_pnl,
            unexplained_pnl,
            spot_at_entry: output.entry_spot,
            spot_at_exit: output.exit_spot,
            spot_move,
            spot_move_pct,
            expected_move_pct,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
            direction: Some(StraddleDirection::Short),
        }
    }

    fn to_failed_result(
        &self,
        output: &SimulationOutput,
        event: Option<&EarningsEvent>,
        error: ExecutionError,
    ) -> StraddleResult {
        let failure_reason = cs_domain::FailureReason::from(&error);

        StraddleResult {
            symbol: self.symbol().to_string(),
            earnings_date: event.map(|e| e.earnings_date),
            earnings_time: event.map(|e| e.earnings_time),
            strike: self.strike(),
            expiration: self.expiration(),
            entry_time: output.entry_time,
            call_entry_price: Decimal::ZERO,
            put_entry_price: Decimal::ZERO,
            entry_debit: Decimal::ZERO,
            exit_time: output.exit_time,
            call_exit_price: Decimal::ZERO,
            put_exit_price: Decimal::ZERO,
            exit_credit: Decimal::ZERO,
            entry_surface_time: None,
            entry_leg_sources: cs_domain::LegSources::default(),
            exit_leg_sources: cs_domain::LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            exit_pricing_method: PricingSource::Market,
            pnl: Decimal::ZERO,
            pnl_pct: Decimal::ZERO,
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            iv_change: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 0.0,
            spot_at_exit: 0.0,
            spot_move: 0.0,
            spot_move_pct: 0.0,
            expected_move_pct: None,
            success: false,
            failure_reason: Some(failure_reason),
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
            direction: Some(StraddleDirection::Short),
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
    fn straddle_partial_leg_greeks_yield_none_net_greeks() {
        let entry = Utc.with_ymd_and_hms(2025, 2, 10, 15, 0, 0).unwrap();
        let exit = Utc.with_ymd_and_hms(2025, 2, 11, 15, 0, 0).unwrap();
        let exp = NaiveDate::from_ymd_opt(2025, 3, 21).unwrap();
        let strike = Strike::new(Decimal::from(100)).unwrap();
        let straddle = LongStraddle::new(
            OptionLeg::new("TEST".into(), strike, exp, CallPut::Call),
            OptionLeg::new("TEST".into(), strike, exp, CallPut::Put),
        )
        .unwrap();

        let leg = |greeks| LegPricing {
            price: Decimal::from(5),
            iv: Some(0.30),
            greeks,
            expiration: exp,
            source: PriceSource::Print,
            conditions: Vec::new(),
        };
        let partial = CompositePricing::from_legs(vec![
            (
                leg(Some(Greeks {
                    delta: 0.5,
                    gamma: 0.02,
                    theta: -0.05,
                    vega: 0.1,
                    rho: 0.0,
                })),
                LegPosition::Long,
            ),
            (leg(None), LegPosition::Long),
        ]);
        let output = SimulationOutput::new(entry, exit, 100.0, 101.0, None, exit);
        let result = straddle.to_result(partial.clone(), partial, &output, None);
        assert_eq!(result.net_delta, None);
        assert_eq!(result.net_gamma, None);
        assert_eq!(result.net_theta, None);
        assert_eq!(result.net_vega, None);
    }
}
