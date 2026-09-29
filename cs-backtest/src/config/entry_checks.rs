use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::SpreadType;

/// Entry checks: what a priced trade must clear before it is simulated.
///
/// The thresholds used to be constants inside `ExecutionConfig::for_*`, and
/// the backtest path never applied them, so credit calendars and $0.01
/// spreads were traded (RS-1.1). They are configuration now, under
/// `[entry_checks]`, so a run states what it rejects.
///
/// What stays in code is each structure's definition, not a threshold: a
/// calendar, calendar straddle, long straddle or long iron butterfly is paid
/// for (a debit), a short straddle or short iron butterfly is paid (a
/// credit). A calendar priced as a credit has its near leg marked above its
/// far leg at the same strike, which only stale marks produce, and its
/// `pnl_pct` would divide by a negative cost.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EntryChecks {
    pub min_entry_cost: MinEntryCost,
}

/// Minimum net premium at entry, in dollars per share, by structure: the
/// debit paid or the credit received.
///
/// A premium this small is mostly the bid/ask of the marks it came from, and
/// the trade's `pnl_pct` divides by it. The defaults are the values the code
/// carried before RS-1.1; nothing recorded why these numbers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MinEntryCost {
    /// Calendar spread debit
    pub calendar: Decimal,
    /// Calendar straddle debit
    pub calendar_straddle: Decimal,
    /// Straddle premium: long and post-earnings (debit), short (credit)
    pub straddle: Decimal,
    /// Iron butterfly premium: short (credit), long (debit). The campaign
    /// path also uses it for strangles, butterflies and condors.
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
    /// The threshold for one structure
    pub fn for_spread(&self, spread: SpreadType) -> Decimal {
        match spread {
            SpreadType::Calendar => self.calendar,
            SpreadType::CalendarStraddle => self.calendar_straddle,
            SpreadType::Straddle | SpreadType::ShortStraddle | SpreadType::PostEarningsStraddle => {
                self.straddle
            }
            SpreadType::IronButterfly | SpreadType::LongIronButterfly => self.iron_butterfly,
        }
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_former_constants() {
        let min = MinEntryCost::default();
        assert_eq!(min.for_spread(SpreadType::Calendar), Decimal::new(5, 2));
        assert_eq!(
            min.for_spread(SpreadType::CalendarStraddle),
            Decimal::new(50, 2)
        );
        assert_eq!(
            min.for_spread(SpreadType::ShortStraddle),
            Decimal::new(50, 2)
        );
        assert_eq!(
            min.for_spread(SpreadType::LongIronButterfly),
            Decimal::new(10, 2)
        );
    }

    #[test]
    fn a_partial_section_keeps_the_other_defaults() {
        let checks: EntryChecks =
            serde_json::from_str(r#"{"min_entry_cost": {"calendar": "0.10"}}"#).unwrap();
        assert_eq!(checks.min_entry_cost.calendar, Decimal::new(10, 2));
        assert_eq!(checks.min_entry_cost.straddle, Decimal::new(50, 2));
    }

    #[test]
    fn an_unknown_key_is_an_error() {
        let result: Result<EntryChecks, _> =
            serde_json::from_str(r#"{"min_entry_cost": {"calender": "0.10"}}"#);
        assert!(result.is_err());
    }
}
