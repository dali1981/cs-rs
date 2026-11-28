use rust_decimal::Decimal;

use super::SpreadType;
pub use cs_position::settlement::{EntryChecks, MinEntryCost};

/// Extension trait mapping `SpreadType` to its `MinEntryCost` threshold.
pub trait MinEntryCostExt {
    fn for_spread(&self, spread: SpreadType) -> Decimal;
}

impl MinEntryCostExt for MinEntryCost {
    fn for_spread(&self, spread: SpreadType) -> Decimal {
        match spread {
            SpreadType::Calendar => self.calendar,
            SpreadType::CalendarStraddle => self.calendar_straddle,
            SpreadType::Straddle | SpreadType::ShortStraddle | SpreadType::PostEarningsStraddle => {
                self.straddle
            }
            SpreadType::IronButterfly | SpreadType::LongIronButterfly => self.iron_butterfly,
        }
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
