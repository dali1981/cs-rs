//! Structure-agnostic named expiry rules decoupled from leg side (`Long`/`Short`).

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::datetime::TradingTimestamp;
use crate::strike_selection::{ExpirationCriteria, TradeSelectionCriteria};

/// Entry- and exit-horizon DTE constraints for a single named expiry slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpiryRule {
    /// Minimum calendar days from entry date to expiration (`expiry - entry_date >= min_entry_dte`).
    pub min_entry_dte: i32,
    /// Maximum calendar days from entry date to expiration (`expiry - entry_date <= max_entry_dte`).
    pub max_entry_dte: i32,
    /// Minimum calendar days remaining at exit (`expiry - exit_date >= min_exit_dte`).
    #[serde(default)]
    pub min_exit_dte: i64,
    /// Optional name of another slot whose resolved expiration must be strictly earlier.
    #[serde(default)]
    pub after: Option<String>,
}

impl ExpiryRule {
    /// Construct a new expiry rule with explicit entry/exit DTE bounds.
    pub fn new(min_entry_dte: i32, max_entry_dte: i32, min_exit_dte: i64) -> Self {
        Self {
            min_entry_dte,
            max_entry_dte,
            min_exit_dte,
            after: None,
        }
    }

    /// Require this slot's expiration to be strictly after another named slot.
    pub fn with_after(mut self, slot: impl Into<String>) -> Self {
        self.after = Some(slot.into());
        self
    }

    /// Validate bounds and ordering field syntax.
    pub fn validate(&self, slot_name: &str) -> Result<(), String> {
        if self.min_entry_dte < 0 {
            return Err(format!(
                "expiry slot '{slot_name}': min_entry_dte must be >= 0, got {}",
                self.min_entry_dte
            ));
        }
        if self.max_entry_dte < self.min_entry_dte {
            return Err(format!(
                "expiry slot '{slot_name}': max_entry_dte ({}) must be >= min_entry_dte ({})",
                self.max_entry_dte, self.min_entry_dte
            ));
        }
        if self.min_exit_dte < 0 {
            return Err(format!(
                "expiry slot '{slot_name}': min_exit_dte must be >= 0, got {}",
                self.min_exit_dte
            ));
        }
        if let Some(ref dep) = self.after {
            if dep.trim().is_empty() {
                return Err(format!(
                    "expiry slot '{slot_name}': 'after' cannot be empty"
                ));
            }
            if dep == slot_name {
                return Err(format!(
                    "expiry slot '{slot_name}': 'after' cannot reference itself"
                ));
            }
        }
        Ok(())
    }

    /// Earliest expiration date that is strictly unexpired at `exit_time`
    /// and satisfies `expiry - exit_date >= min_exit_dte`.
    pub fn min_expiration_for_exit(&self, exit_time: DateTime<Utc>) -> NaiveDate {
        min_expiration_for_exit_dte(exit_time, self.min_exit_dte)
    }
}

/// Shared helper ensuring `expiry` stays alive at `exit_time` and respects `min_exit_dte`.
pub(crate) fn min_expiration_for_exit_dte(
    exit_time: DateTime<Utc>,
    min_exit_dte: i64,
) -> NaiveDate {
    let exit_date = exit_time.date_naive();
    let earliest_alive =
        if TradingTimestamp::years_to_market_close_expiry(exit_time, exit_date) > 0.0 {
            exit_date
        } else {
            exit_date + chrono::Duration::days(1)
        };
    let horizon_date = exit_date + chrono::Duration::days(min_exit_dte.max(0));
    earliest_alive.max(horizon_date)
}

/// Named table of expiry slots resolved once per event in dependency order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ExpirySchedule {
    pub slots: BTreeMap<String, ExpiryRule>,
}

impl ExpirySchedule {
    /// Wrap a map of named expiry rules.
    pub fn new(slots: BTreeMap<String, ExpiryRule>) -> Self {
        Self { slots }
    }

    /// Build a single-slot schedule with a caller-chosen slot name.
    pub fn single(name: impl Into<String>, rule: ExpiryRule) -> Self {
        let mut slots = BTreeMap::new();
        slots.insert(name.into(), rule);
        Self { slots }
    }

    /// Convert legacy `[selection]` DTE criteria into a neutral two-slot chain (`e0` → `e1`).
    pub fn from_legacy_criteria(criteria: &ExpirationCriteria) -> Self {
        let mut slots = BTreeMap::new();
        slots.insert(
            "e0".to_string(),
            ExpiryRule::new(
                criteria.min_short_dte,
                criteria.max_short_dte,
                criteria.min_exit_dte,
            ),
        );
        slots.insert(
            "e1".to_string(),
            ExpiryRule::new(
                criteria.min_long_dte,
                criteria.max_long_dte,
                criteria.min_exit_dte,
            )
            .with_after("e0"),
        );
        Self { slots }
    }

    /// Default neutral two-slot schedule derived from `TradeSelectionCriteria::default()`.
    pub fn default_two_slot() -> Self {
        Self::from_legacy_criteria(&ExpirationCriteria::from(&TradeSelectionCriteria::default()))
    }

    /// Look up a named expiry rule.
    pub fn get(&self, slot: &str) -> Option<&ExpiryRule> {
        self.slots.get(slot)
    }

    /// Validate all rules, references, and acyclicity.
    pub fn validate(&self) -> Result<(), String> {
        if self.slots.is_empty() {
            return Err("expiry schedule must define at least one slot".to_string());
        }
        for (name, rule) in &self.slots {
            if name.trim().is_empty() {
                return Err("expiry slot name cannot be empty".to_string());
            }
            rule.validate(name)?;
            if let Some(ref dep) = rule.after {
                if !self.slots.contains_key(dep) {
                    return Err(format!(
                        "expiry slot '{name}': 'after' references unknown slot '{dep}'"
                    ));
                }
            }
        }
        let _ = self.topological_order()?;
        Ok(())
    }

    /// Return slot names ordered so every `after` dependency precedes its dependent.
    pub fn topological_order(&self) -> Result<Vec<String>, String> {
        let mut order = Vec::with_capacity(self.slots.len());
        let mut visited = BTreeSet::new();
        let mut visiting = BTreeSet::new();

        fn visit(
            name: &str,
            slots: &BTreeMap<String, ExpiryRule>,
            visiting: &mut BTreeSet<String>,
            visited: &mut BTreeSet<String>,
            order: &mut Vec<String>,
        ) -> Result<(), String> {
            if visited.contains(name) {
                return Ok(());
            }
            if !visiting.insert(name.to_string()) {
                return Err(format!(
                    "expiry schedule contains a cycle involving slot '{name}'"
                ));
            }
            let rule = slots
                .get(name)
                .ok_or_else(|| format!("expiry schedule references unknown slot '{name}'"))?;
            if let Some(ref dep) = rule.after {
                visit(dep, slots, visiting, visited, order)?;
            }
            visiting.remove(name);
            visited.insert(name.to_string());
            order.push(name.to_string());
            Ok(())
        }

        for name in self.slots.keys() {
            visit(name, &self.slots, &mut visiting, &mut visited, &mut order)?;
        }
        Ok(order)
    }

    /// Return the unique linear `after`-chain for binding preset vehicles without
    /// hardcoding slot names. Fails if the schedule has multiple independent roots
    /// or branches at any slot.
    pub fn ordered_chain(&self) -> Result<Vec<String>, String> {
        self.validate()?;

        let roots: Vec<&String> = self
            .slots
            .iter()
            .filter(|(_, rule)| rule.after.is_none())
            .map(|(name, _)| name)
            .collect();
        if roots.len() != 1 {
            let names: Vec<&str> = roots.iter().map(|s| s.as_str()).collect();
            return Err(format!(
                "expiry schedule has {} independent root slots ({}); preset vehicles require a single ordered chain",
                roots.len(),
                names.join(", ")
            ));
        }

        let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (name, rule) in &self.slots {
            if let Some(ref dep) = rule.after {
                children
                    .entry(dep.as_str())
                    .or_default()
                    .push(name.as_str());
            }
        }
        for (parent, kids) in &children {
            if kids.len() > 1 {
                return Err(format!(
                    "expiry schedule branches at slot '{parent}' ({}); preset vehicles require a single ordered chain",
                    kids.join(", ")
                ));
            }
        }

        let mut chain = Vec::with_capacity(self.slots.len());
        let mut current = Some(roots[0].as_str());
        while let Some(name) = current {
            chain.push(name.to_string());
            current = children.get(name).and_then(|kids| kids.first().copied());
        }
        Ok(chain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_single_two_and_three_slot_chains() {
        let single = ExpirySchedule::single("main", ExpiryRule::new(7, 45, 1));
        assert_eq!(single.ordered_chain().unwrap(), vec!["main"]);

        let mut slots = BTreeMap::new();
        slots.insert("a".to_string(), ExpiryRule::new(3, 30, 1));
        slots.insert("b".to_string(), ExpiryRule::new(14, 60, 1).with_after("a"));
        slots.insert("c".to_string(), ExpiryRule::new(30, 120, 1).with_after("b"));
        let three = ExpirySchedule::new(slots);
        assert_eq!(three.ordered_chain().unwrap(), vec!["a", "b", "c"]);
        assert_eq!(three.topological_order().unwrap(), vec!["a", "b", "c"]);
    }

    #[test]
    fn rejects_invalid_rules_unknown_deps_cycles_and_ambiguous_graphs() {
        assert!(ExpirySchedule::new(BTreeMap::new()).validate().is_err());
        assert!(ExpirySchedule::single("main", ExpiryRule::new(-1, 30, 0))
            .validate()
            .is_err());
        assert!(ExpirySchedule::single("main", ExpiryRule::new(20, 10, 0))
            .validate()
            .is_err());
        assert!(ExpirySchedule::single("main", ExpiryRule::new(3, 30, -1))
            .validate()
            .is_err());
        assert!(
            ExpirySchedule::single("main", ExpiryRule::new(3, 30, 0).with_after("main"))
                .validate()
                .is_err()
        );
        assert!(
            ExpirySchedule::single("main", ExpiryRule::new(3, 30, 0).with_after("missing"))
                .validate()
                .is_err()
        );

        let mut cycle = BTreeMap::new();
        cycle.insert("a".to_string(), ExpiryRule::new(3, 30, 0).with_after("b"));
        cycle.insert("b".to_string(), ExpiryRule::new(14, 60, 0).with_after("a"));
        assert!(ExpirySchedule::new(cycle).validate().is_err());

        let mut two_roots = BTreeMap::new();
        two_roots.insert("x".to_string(), ExpiryRule::new(3, 30, 0));
        two_roots.insert("y".to_string(), ExpiryRule::new(7, 45, 0));
        let sched = ExpirySchedule::new(two_roots);
        assert!(sched.validate().is_ok());
        assert!(sched.ordered_chain().is_err());

        let mut branched = BTreeMap::new();
        branched.insert("root".to_string(), ExpiryRule::new(3, 30, 0));
        branched.insert(
            "left".to_string(),
            ExpiryRule::new(14, 60, 0).with_after("root"),
        );
        branched.insert(
            "right".to_string(),
            ExpiryRule::new(21, 90, 0).with_after("root"),
        );
        assert!(ExpirySchedule::new(branched).ordered_chain().is_err());
    }

    #[test]
    fn from_legacy_criteria_maps_to_neutral_two_slot_chain() {
        let criteria = ExpirationCriteria::new(5, 45, 15, 60).with_min_exit_dte(2);
        let sched = ExpirySchedule::from_legacy_criteria(&criteria);
        assert_eq!(sched.ordered_chain().unwrap(), vec!["e0", "e1"]);
        assert_eq!(sched.get("e0").unwrap().min_entry_dte, 5);
        assert_eq!(sched.get("e0").unwrap().max_entry_dte, 45);
        assert_eq!(sched.get("e0").unwrap().min_exit_dte, 2);
        assert_eq!(sched.get("e0").unwrap().after, None);
        assert_eq!(sched.get("e1").unwrap().min_entry_dte, 15);
        assert_eq!(sched.get("e1").unwrap().max_entry_dte, 60);
        assert_eq!(sched.get("e1").unwrap().min_exit_dte, 2);
        assert_eq!(sched.get("e1").unwrap().after.as_deref(), Some("e0"));
    }
}
