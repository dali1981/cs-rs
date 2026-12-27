//! Earnings data mappers — translate external provider formats to domain EarningsEvent.
//!
//! Single source of truth for all earnings time string parsing and
//! provider-specific event translation.

use cs_domain::value_objects::EarningsTime;

/// The `market_cap` column as UInt64, whatever its integer or float dtype;
/// `None` without the column. Read only through `.u64()`, an Int64 or
/// Float64 column dropped every cap without a word (RS-6.9).
pub fn market_cap_as_u64(df: &polars::prelude::DataFrame) -> Option<polars::prelude::Series> {
    df.column("market_cap")
        .ok()
        .and_then(|c| c.cast(&polars::prelude::DataType::UInt64).ok())
}

/// Parse any known earnings time string; see [`EarningsTime::from_str`].
pub fn parse_earnings_time(s: &str) -> EarningsTime {
    EarningsTime::parse(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_earnings_time_bmo_variants() {
        for s in &[
            "BMO",
            "bmo",
            "BEFORE_MARKET",
            "before_market",
            "BEFOREMARKET",
            "beforemarket",
            "before_market_open",
            "pre-market",
        ] {
            assert_eq!(
                parse_earnings_time(s),
                EarningsTime::BeforeMarketOpen,
                "expected BeforeMarketOpen for '{s}'"
            );
        }
    }

    #[test]
    fn parse_earnings_time_amc_variants() {
        for s in &[
            "AMC",
            "amc",
            "AFTER_MARKET",
            "after_market",
            "AFTERMARKET",
            "aftermarket",
            "after_market_close",
            "post-market",
        ] {
            assert_eq!(
                parse_earnings_time(s),
                EarningsTime::AfterMarketClose,
                "expected AfterMarketClose for '{s}'"
            );
        }
    }

    #[test]
    fn parse_earnings_time_tolerates_padding() {
        assert_eq!(parse_earnings_time("BMO "), EarningsTime::BeforeMarketOpen);
        assert_eq!(
            parse_earnings_time("after market"),
            EarningsTime::AfterMarketClose
        );
    }

    #[test]
    fn parse_earnings_time_unknown_fallback() {
        for s in &["", "during", "???", "n/a", "DURING_MARKET"] {
            assert_eq!(
                parse_earnings_time(s),
                EarningsTime::Unknown,
                "expected Unknown for '{s}'"
            );
        }
    }
}
