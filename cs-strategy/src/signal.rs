//! Structure-blind signal specification (WHEN and WHETHER to trade).

use crate::rules::RuleEvaluator;
use crate::timing::TimingStrategy;

/// Decoupled trading signal containing timing and pre-trade rules,
/// completely blind to option payoff structure.
#[derive(Clone)]
pub struct SignalSpec {
    pub name: String,
    pub timing: TimingStrategy,
    pub rules: RuleEvaluator,
}

impl SignalSpec {
    pub fn new(name: impl Into<String>, timing: TimingStrategy, rules: RuleEvaluator) -> Self {
        Self {
            name: name.into(),
            timing,
            rules,
        }
    }
}
