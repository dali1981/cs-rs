//! Earnings data mappers — translate external provider formats to domain EarningsEvent.
//!
//! Single source of truth for all earnings time string parsing and
//! provider-specific event translation.

use cs_domain::datetime::TradingDate;
use cs_domain::entities::EarningsEvent;
use cs_domain::repositories::RepositoryError;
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
    let parsed = EarningsTime::parse(s);
    if parsed == EarningsTime::Unknown && !s.trim().is_empty() {
        tracing::warn!(text = s, "unrecognised earnings time, treated as Unknown");
    }
    parsed
}

/// Whether `symbol` passes an optional symbol filter, ignoring ASCII case.
pub fn matches_symbol_filter(symbol: &str, filter: Option<&[String]>) -> bool {
    filter.is_none_or(|wanted| wanted.iter().any(|w| w.eq_ignore_ascii_case(symbol)))
}

/// The rows of an earnings frame (symbol, earnings_date, earnings_time, and
/// optionally company_name and market_cap) that pass `symbols`, in row order.
/// A row with a missing required value is an error.
pub fn dataframe_to_earnings_events(
    df: &polars::prelude::DataFrame,
    symbols: Option<&[String]>,
) -> Result<Vec<EarningsEvent>, RepositoryError> {
    // Extract columns
    let symbols_col = df
        .column("symbol")
        .map_err(|e| RepositoryError::Parse(format!("Missing symbol column: {}", e)))?
        .str()
        .map_err(|e| RepositoryError::Parse(format!("Invalid symbol type: {}", e)))?;

    let dates_col = df
        .column("earnings_date")
        .map_err(|e| RepositoryError::Parse(format!("Missing earnings_date column: {}", e)))?
        .date()
        .map_err(|e| RepositoryError::Parse(format!("Invalid earnings_date type: {}", e)))?;

    let times_col = df
        .column("earnings_time")
        .map_err(|e| RepositoryError::Parse(format!("Missing earnings_time column: {}", e)))?
        .str()
        .map_err(|e| RepositoryError::Parse(format!("Invalid earnings_time type: {}", e)))?;

    let company_col = df.column("company_name").ok().and_then(|c| c.str().ok());

    let market_cap_owned = market_cap_as_u64(&df);
    let market_cap_col = market_cap_owned.as_ref().and_then(|c| c.u64().ok());

    // Convert rows to events
    let mut events = Vec::new();
    for i in 0..df.height() {
        let symbol = symbols_col
            .get(i)
            .ok_or_else(|| RepositoryError::Parse("Missing symbol value".into()))?
            .to_string();

        if !matches_symbol_filter(&symbol, symbols) {
            continue;
        }

        let earnings_date = dates_col
            .get(i)
            .map(|days| TradingDate::from_polars_date(days).to_naive_date())
            .ok_or_else(|| RepositoryError::Parse("Invalid earnings date".into()))?;

        let earnings_time_str = times_col
            .get(i)
            .ok_or_else(|| RepositoryError::Parse("Missing earnings_time value".into()))?;
        let earnings_time = parse_earnings_time(earnings_time_str);

        let company_name = company_col.and_then(|c| c.get(i).map(|s| s.to_string()));
        let market_cap = market_cap_col.and_then(|c| c.get(i));

        let mut event = EarningsEvent::new(symbol, earnings_date, earnings_time);
        if let Some(name) = company_name {
            event = event.with_company_name(name);
        }
        if let Some(cap) = market_cap {
            event = event.with_market_cap(cap);
        }

        events.push(event);
    }

    Ok(events)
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
