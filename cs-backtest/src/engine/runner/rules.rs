//! Market-rule, trade-rule and entry-price evaluation.

use crate::backtest_use_case::TradeGenerationError;
use cs_domain::*;
use cs_pricing::composite_pricer::CompositePricing;
use cs_strategy::market_snapshot::PreparedData;
use cs_strategy::rules::RuleEvaluator;

pub(crate) fn passes_market_rules(
    rule_evaluator: &RuleEvaluator,
    event: &EarningsEvent,
    data: &PreparedData,
) -> Result<(), TradeGenerationError> {
    if !rule_evaluator.has_market_rules() {
        return Ok(());
    }

    match rule_evaluator.eval_market_rules_with_reason(event, data) {
        Ok(None) => Ok(()),
        Ok(Some(rule_name)) => Err(TradeGenerationError {
            symbol: event.symbol.clone(),
            earnings_date: event.earnings_date,
            earnings_time: event.earnings_time,
            reason: "MARKET_RULE_FAILED".into(),
            details: Some(format!("Rule: {}", rule_name)),
            phase: "filter".into(),
        }),
        Err(e) => Err(TradeGenerationError {
            symbol: event.symbol.clone(),
            earnings_date: event.earnings_date,
            earnings_time: event.earnings_time,
            reason: "MARKET_RULE_ERROR".into(),
            details: Some(e.to_string()),
            phase: "filter".into(),
        }),
    }
}

pub(crate) fn passes_trade_rules(
    rule_evaluator: &RuleEvaluator,
    event: &EarningsEvent,
    entry_price: Option<f64>,
) -> Result<(), TradeGenerationError> {
    if !rule_evaluator.has_trade_rules() {
        return Ok(());
    }
    let Some(entry_price) = entry_price else {
        return Err(TradeGenerationError {
            symbol: event.symbol.clone(),
            earnings_date: event.earnings_date,
            earnings_time: event.earnings_time,
            reason: "TRADE_RULE_FAILED".into(),
            details: Some("entry price is not representable".into()),
            phase: "filter".into(),
        });
    };

    match rule_evaluator.eval_trade_rules_with_reason(event, entry_price) {
        None => Ok(()),
        Some(rule_name) => Err(TradeGenerationError {
            symbol: event.symbol.clone(),
            earnings_date: event.earnings_date,
            earnings_time: event.earnings_time,
            reason: "TRADE_RULE_FAILED".into(),
            details: Some(format!(
                "Rule: {}, entry_price: {:.4}",
                rule_name, entry_price
            )),
            phase: "filter".into(),
        }),
    }
}

pub(crate) fn entry_price_per_contract(pricing: &CompositePricing) -> Option<f64> {
    pricing.net_cost.abs().to_per_contract().checked_to_f64()
}
