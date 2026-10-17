//! Adapter: convert `&[OptionBar]` to a polars `DataFrame` for use inside pricers.
//!
//! This adapter lives at the boundary between the repository layer (which returns
//! domain `OptionBar` slices) and the pricing internals (which filter with polars).
//! Only call this at the top of `price_with_surface` implementations; do not spread
//! DataFrame construction throughout the pricer logic.

use chrono::Duration;
use cs_domain::{CallPut, OptionBar, TradingDate, TradingTimestamp};
use polars::prelude::*;

/// Convert a slice of `OptionBar` to a polars `DataFrame`.
///
/// Produces columns: `strike` (f64), `expiration` (Date), `option_type` (str),
/// `close` (f64, nullable), `closed_ns` (i64 nanoseconds since the epoch at which the bar
/// closed: its timestamp is the start of its minute; null without a timestamp). This matches the schema expected by all pricer internals.
pub fn to_dataframe(chain: &[OptionBar]) -> DataFrame {
    let strikes: Vec<f64> = chain.iter().map(|b| b.strike).collect();
    let expirations: Vec<i32> = chain
        .iter()
        .map(|b| TradingDate::from_naive_date(b.expiration).to_polars_date())
        .collect();
    let option_types: Vec<&str> = chain
        .iter()
        .map(|b| match b.option_type {
            CallPut::Call => "call",
            CallPut::Put => "put",
        })
        .collect();
    let closes: Vec<Option<f64>> = chain.iter().map(|b| b.close).collect();
    let closed_ns: Vec<Option<i64>> = chain
        .iter()
        .map(|b| {
            b.timestamp
                .map(|t| TradingTimestamp::from_datetime_utc(t + Duration::minutes(1)).to_nanos())
        })
        .collect();

    let expiration_series = Series::new("expiration".into(), expirations)
        .cast(&DataType::Date)
        .expect("expiration days cast to a Date column");

    DataFrame::new(vec![
        Series::new("strike".into(), strikes),
        expiration_series,
        Series::new("option_type".into(), option_types),
        Series::new("close".into(), closes),
        Series::new("closed_ns".into(), closed_ns),
    ])
    .expect("every column is built from the same chain, so the lengths agree")
}
