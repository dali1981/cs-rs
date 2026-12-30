//! Structure-blind signal specification (WHETHER to trade).

use crate::rules::RuleEvaluator;

/// Decoupled trading signal holding pre-trade rules,
/// completely blind to option payoff structure.
#[derive(Clone)]
pub struct SignalSpec {
    pub name: String,
    pub rules: RuleEvaluator,
}

impl SignalSpec {
    pub fn new(name: impl Into<String>, rules: RuleEvaluator) -> Self {
        Self {
            name: name.into(),
            rules,
        }
    }
}
