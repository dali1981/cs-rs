/// Private helpers for converting polars DataFrames to domain OptionBar / EquityBar types.
///
/// These functions live in the infrastructure layer and are intentionally not public.
/// They handle the impedance mismatch between storage formats (DataFrames, provider DTOs)
/// and the domain types exposed by repository traits.
use polars::prelude::*;

use cs_domain::datetime::{TradingDate, TradingTimestamp};
use cs_domain::repositories::RepositoryError;
use cs_domain::value_objects::{CallPut, EquityBar, OptionBar};

/// A `timestamp` column as nanoseconds since the epoch, converted by dtype:
/// a Datetime of any unit is cast to nanoseconds, a plain Int64 is
/// nanoseconds by contract, and any other dtype is an error. The unit used
/// to be guessed from the first value's size, so a Datetime(us) column
/// (about 1.7e15) was read as nanoseconds and landed in January 1970
/// (RS-6.10).
fn timestamp_nanos(column: &Series) -> Result<ChunkedArray<Int64Type>, RepositoryError> {
    let cast_err =
        |e: PolarsError| RepositoryError::Parse(format!("Failed to cast 'timestamp': {e}"));
    let nanos = match column.dtype() {
        DataType::Datetime(_, tz) => column
            .cast(&DataType::Datetime(TimeUnit::Nanoseconds, tz.clone()))
            .and_then(|c| c.cast(&DataType::Int64))
            .map_err(cast_err)?,
        DataType::Int64 => column.clone(),
        other => {
            return Err(RepositoryError::Parse(format!(
                "'timestamp' must be a Datetime or Int64 nanoseconds, not {other}"
            )))
        }
    };
    Ok(nanos
        .i64()
        .map_err(|e| RepositoryError::Parse(format!("Invalid 'timestamp' type: {e}")))?
        .clone())
}

/// Convert a polars DataFrame with option chain columns to `Vec<OptionBar>`.
///
/// Expected columns:
/// - `strike` (Float64)
/// - `expiration` (Date)
/// - `option_type` (String: call or put, any case, or `C`/`P`; null rows are skipped, any other
///   text is a parse error)
/// - `close` (Float64, nullable)
/// - `timestamp` (Datetime of any unit, or Int64 nanoseconds; optional column)
pub(crate) fn dataframe_to_option_bars(df: &DataFrame) -> Result<Vec<OptionBar>, RepositoryError> {
    let strikes = df
        .column("strike")
        .map_err(|e| RepositoryError::Parse(format!("Missing 'strike' column: {}", e)))?
        .f64()
        .map_err(|e| RepositoryError::Parse(format!("Invalid 'strike' type: {}", e)))?
        .clone();

    let expirations = df
        .column("expiration")
        .map_err(|e| RepositoryError::Parse(format!("Missing 'expiration' column: {}", e)))?
        .date()
        .map_err(|e| RepositoryError::Parse(format!("Invalid 'expiration' type: {}", e)))?
        .clone();

    let option_types = df
        .column("option_type")
        .map_err(|e| RepositoryError::Parse(format!("Missing 'option_type' column: {}", e)))?
        .str()
        .map_err(|e| RepositoryError::Parse(format!("Invalid 'option_type' type: {}", e)))?
        .clone();

    let closes = df
        .column("close")
        .map_err(|e| RepositoryError::Parse(format!("Missing 'close' column: {}", e)))?
        .f64()
        .map_err(|e| RepositoryError::Parse(format!("Invalid 'close' type: {}", e)))?
        .clone();

    // Timestamp column is optional; when present its dtype sets the unit
    let timestamps_raw: Option<ChunkedArray<Int64Type>> = match df.column("timestamp") {
        Ok(column) => Some(timestamp_nanos(column)?),
        Err(_) => None,
    };
    let to_datetime = |nanos: i64| TradingTimestamp::from_nanos(nanos).to_datetime_utc();

    let mut bars = Vec::with_capacity(df.height());
    let mut unknown_types = 0usize;
    let mut first_unknown: Option<String> = None;

    for i in 0..df.height() {
        let strike = match strikes.get(i) {
            Some(s) if s > 0.0 => s,
            _ => continue,
        };

        let expiration = match expirations.get(i) {
            Some(days) => TradingDate::from_polars_date(days).to_naive_date(),
            None => continue,
        };

        let option_type = match option_types.get(i) {
            Some(text) => match text.trim().to_ascii_lowercase().as_str() {
                "call" | "c" => CallPut::Call,
                "put" | "p" => CallPut::Put,
                // a row whose type is not a call or a put is bad data, not an absent row
                _ => {
                    unknown_types += 1;
                    first_unknown.get_or_insert_with(|| text.to_string());
                    continue;
                }
            },
            None => continue,
        };

        let close = closes.get(i).filter(|&c| c > 0.0);

        let timestamp = timestamps_raw
            .as_ref()
            .and_then(|ts| ts.get(i))
            .map(to_datetime);

        bars.push(OptionBar {
            strike,
            expiration,
            option_type,
            close,
            timestamp,
        });
    }

    if let Some(first) = first_unknown {
        return Err(RepositoryError::Parse(format!(
            "'option_type' is neither a call nor a put in {unknown_types} rows (first: '{first}')"
        )));
    }

    Ok(bars)
}

/// Convert a polars DataFrame with equity bar columns to `Vec<EquityBar>`.
///
/// Expected columns:
/// - `close` (Float64)
/// - `timestamp` (Datetime of any unit, or Int64 nanoseconds)
pub(crate) fn dataframe_to_equity_bars(df: &DataFrame) -> Result<Vec<EquityBar>, RepositoryError> {
    let closes = df
        .column("close")
        .map_err(|e| RepositoryError::Parse(format!("Missing 'close' column: {}", e)))?
        .f64()
        .map_err(|e| RepositoryError::Parse(format!("Invalid 'close' type: {}", e)))?
        .clone();

    let timestamps_i64 = timestamp_nanos(
        df.column("timestamp")
            .map_err(|e| RepositoryError::Parse(format!("Missing 'timestamp' column: {}", e)))?,
    )?;
    let to_datetime = |nanos: i64| TradingTimestamp::from_nanos(nanos).to_datetime_utc();

    let mut bars = Vec::with_capacity(df.height());

    for i in 0..df.height() {
        let close = match closes.get(i) {
            Some(c) => c,
            None => continue,
        };
        let ts_raw = match timestamps_i64.get(i) {
            Some(t) => t,
            None => continue,
        };
        bars.push(EquityBar {
            close,
            timestamp: to_datetime(ts_raw),
        });
    }

    Ok(bars)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, NaiveDate, TimeZone, Utc};

    /// One call bar at 2025-02-25 14:35 UTC with the given timestamp column
    fn frame(timestamp: Series) -> DataFrame {
        let expiration = (NaiveDate::from_ymd_opt(2025, 3, 21).unwrap()
            - NaiveDate::from_ymd_opt(1970, 1, 1).unwrap())
        .num_days() as i32;
        DataFrame::new(vec![
            Series::new("strike", &[100.0f64]),
            Series::new("expiration", &[expiration])
                .cast(&DataType::Date)
                .unwrap(),
            Series::new("option_type", &["call"]),
            Series::new("close", &[1.25f64]),
            timestamp,
        ])
        .unwrap()
    }

    fn at() -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 2, 25, 14, 35, 0).unwrap()
    }

    fn column(unit: TimeUnit, value: i64) -> Series {
        Series::new("timestamp", &[value])
            .cast(&DataType::Datetime(unit, Some("UTC".into())))
            .unwrap()
    }

    fn typed(types: &[&str]) -> DataFrame {
        let n = types.len();
        let expiration = (NaiveDate::from_ymd_opt(2025, 3, 21).unwrap()
            - NaiveDate::from_ymd_opt(1970, 1, 1).unwrap())
        .num_days() as i32;
        DataFrame::new(vec![
            Series::new("strike", vec![100.0f64; n]),
            Series::new("expiration", vec![expiration; n])
                .cast(&DataType::Date)
                .unwrap(),
            Series::new("option_type", types),
            Series::new("close", vec![1.25f64; n]),
        ])
        .unwrap()
    }

    /// "CALL" or "C" used to drop the row, and a chain with no rows came back as Ok
    #[test]
    fn option_type_spellings_parse_and_an_unknown_one_is_an_error() {
        let bars = dataframe_to_option_bars(&typed(&["call", "CALL", "c", "Put", "P"])).unwrap();
        let types: Vec<_> = bars.iter().map(|b| b.option_type).collect();
        assert_eq!(
            types,
            vec![
                CallPut::Call,
                CallPut::Call,
                CallPut::Call,
                CallPut::Put,
                CallPut::Put
            ]
        );

        let err = dataframe_to_option_bars(&typed(&["call", "straddle", "put", "straddle"]))
            .unwrap_err()
            .to_string();
        assert!(err.contains("straddle") && err.contains("2 rows"), "{err}");
    }

    /// A Datetime(us) value is about 1.7e15, which the magnitude guess
    /// read as nanoseconds: January 1970 (RS-6.10)
    #[test]
    fn option_bars_accept_microsecond_datetime() {
        let micros = at().timestamp_micros();
        let bars =
            dataframe_to_option_bars(&frame(column(TimeUnit::Microseconds, micros))).unwrap();
        assert_eq!(bars[0].timestamp, Some(at()));
        assert_eq!(bars[0].timestamp.unwrap().year(), 2025);
    }

    #[test]
    fn timestamps_convert_by_dtype() {
        let millis = column(TimeUnit::Milliseconds, at().timestamp_millis());
        let nanos = Series::new("timestamp", &[at().timestamp_nanos_opt().unwrap()]);
        for ts in [millis, nanos] {
            let bars = dataframe_to_option_bars(&frame(ts)).unwrap();
            assert_eq!(bars[0].timestamp, Some(at()));
        }

        let text = Series::new("timestamp", &["2025-02-25T14:35:00Z"]);
        assert!(dataframe_to_option_bars(&frame(text)).is_err());
    }
}
