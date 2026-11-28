use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Entry checks: what a priced trade must clear before it is simulated.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EntryChecks {
    pub min_entry_cost: MinEntryCost,
}

/// Minimum net premium at entry, in dollars per share, by structure: the
/// debit paid or the credit received.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MinEntryCost {
    /// Calendar spread debit
    pub calendar: Decimal,
    /// Calendar straddle debit
    pub calendar_straddle: Decimal,
    /// Straddle premium: long and post-earnings (debit), short (credit)
    pub straddle: Decimal,
    /// Iron butterfly premium: short (credit), long (debit).
    pub iron_butterfly: Decimal,
}

impl Default for MinEntryCost {
    fn default() -> Self {
        Self {
            calendar: Decimal::new(5, 2),
            calendar_straddle: Decimal::new(50, 2),
            straddle: Decimal::new(50, 2),
            iron_butterfly: Decimal::new(10, 2),
        }
    }
}

impl MinEntryCost {
    /// Every threshold with its config key, for validation and logging
    pub fn entries(&self) -> [(&'static str, Decimal); 4] {
        [
            ("calendar", self.calendar),
            ("calendar_straddle", self.calendar_straddle),
            ("straddle", self.straddle),
            ("iron_butterfly", self.iron_butterfly),
        ]
    }
}
