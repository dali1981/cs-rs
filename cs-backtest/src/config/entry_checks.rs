pub use cs_position::settlement::{EntryChecks, MinEntryCost};

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    #[test]
    fn defaults_are_the_former_constants() {
        let min = MinEntryCost::default();
        assert_eq!(min.calendar, Decimal::new(5, 2));
        assert_eq!(min.calendar_straddle, Decimal::new(50, 2));
        assert_eq!(min.straddle, Decimal::new(50, 2));
        assert_eq!(min.iron_butterfly, Decimal::new(10, 2));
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
