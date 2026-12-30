//! Parquet persistence for ATM IV study observations.

use std::path::Path;

use chrono::DateTime;
use cs_domain::AtmIvObservation;
use polars::prelude::*;

use super::{write_parquet_atomic, ArtifactError, Result};

/// A spot that cannot become an `f64` fails the write; a substituted price would be silent.
fn spot_column(observations: &[AtmIvObservation]) -> Result<Vec<f64>> {
    observations
        .iter()
        .map(|o| {
            o.spot
                .to_string()
                .parse::<f64>()
                .map_err(|e| ArtifactError::Parse(format!("spot {} for {}: {e}", o.spot, o.symbol)))
        })
        .collect()
}

/// Write EOD ATM IV observations to a Parquet file.
pub fn write_atm_iv_parquet(observations: &[AtmIvObservation], output_path: &Path) -> Result<()> {
    let symbols: Vec<String> = observations.iter().map(|o| o.symbol.clone()).collect();
    let dates: Vec<i32> = observations
        .iter()
        .map(|o| {
            o.date
                .signed_duration_since(DateTime::UNIX_EPOCH.date_naive())
                .num_days() as i32
        })
        .collect();
    let spots = spot_column(observations)?;

    let iv_nearest: Vec<Option<f64>> = observations.iter().map(|o| o.atm_iv_nearest).collect();
    let nearest_dte: Vec<Option<i64>> = observations.iter().map(|o| o.nearest_dte).collect();
    let iv_30d: Vec<Option<f64>> = observations.iter().map(|o| o.atm_iv_30d).collect();
    let iv_60d: Vec<Option<f64>> = observations.iter().map(|o| o.atm_iv_60d).collect();
    let iv_90d: Vec<Option<f64>> = observations.iter().map(|o| o.atm_iv_90d).collect();
    let spread_30_60: Vec<Option<f64>> = observations.iter().map(|o| o.term_spread_30_60).collect();
    let spread_30_90: Vec<Option<f64>> = observations.iter().map(|o| o.term_spread_30_90).collect();

    let cm_iv_7d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_7d).collect();
    let cm_iv_14d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_14d).collect();
    let cm_iv_21d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_21d).collect();
    let cm_iv_30d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_30d).collect();
    let cm_iv_60d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_60d).collect();
    let cm_iv_90d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_90d).collect();
    let cm_interpolated: Vec<Option<bool>> =
        observations.iter().map(|o| o.cm_interpolated).collect();
    let cm_num_expirations: Vec<Option<u32>> = observations
        .iter()
        .map(|o| o.cm_num_expirations.map(|n| n as u32))
        .collect();
    let cm_spread_7_30: Vec<Option<f64>> = observations.iter().map(|o| o.cm_spread_7_30).collect();
    let cm_spread_30_60: Vec<Option<f64>> =
        observations.iter().map(|o| o.cm_spread_30_60).collect();
    let cm_spread_30_90: Vec<Option<f64>> =
        observations.iter().map(|o| o.cm_spread_30_90).collect();

    let mut df = DataFrame::new(vec![
        Series::new("symbol", symbols),
        Series::new("date", dates),
        Series::new("spot", spots),
        Series::new("atm_iv_nearest", iv_nearest),
        Series::new("nearest_dte", nearest_dte),
        Series::new("atm_iv_30d", iv_30d),
        Series::new("atm_iv_60d", iv_60d),
        Series::new("atm_iv_90d", iv_90d),
        Series::new("term_spread_30_60", spread_30_60),
        Series::new("term_spread_30_90", spread_30_90),
        Series::new("cm_iv_7d", cm_iv_7d),
        Series::new("cm_iv_14d", cm_iv_14d),
        Series::new("cm_iv_21d", cm_iv_21d),
        Series::new("cm_iv_30d", cm_iv_30d),
        Series::new("cm_iv_60d", cm_iv_60d),
        Series::new("cm_iv_90d", cm_iv_90d),
        Series::new("cm_interpolated", cm_interpolated),
        Series::new("cm_num_expirations", cm_num_expirations),
        Series::new("cm_spread_7_30", cm_spread_7_30),
        Series::new("cm_spread_30_60", cm_spread_30_60),
        Series::new("cm_spread_30_90", cm_spread_30_90),
    ])?;

    write_parquet_atomic(&mut df, output_path)
}

/// Write minute-aligned ATM IV observations to a Parquet file.
pub fn write_minute_aligned_iv_parquet(
    observations: &[AtmIvObservation],
    output_path: &Path,
) -> Result<()> {
    let symbols: Vec<String> = observations.iter().map(|o| o.symbol.clone()).collect();
    let dates: Vec<i32> = observations
        .iter()
        .map(|o| {
            o.date
                .signed_duration_since(DateTime::UNIX_EPOCH.date_naive())
                .num_days() as i32
        })
        .collect();
    let spots = spot_column(observations)?;

    let iv_nearest: Vec<Option<f64>> = observations.iter().map(|o| o.atm_iv_nearest).collect();
    let nearest_dte: Vec<Option<i64>> = observations.iter().map(|o| o.nearest_dte).collect();
    let iv_30d: Vec<Option<f64>> = observations.iter().map(|o| o.atm_iv_30d).collect();
    let iv_60d: Vec<Option<f64>> = observations.iter().map(|o| o.atm_iv_60d).collect();
    let iv_90d: Vec<Option<f64>> = observations.iter().map(|o| o.atm_iv_90d).collect();
    let spread_30_60: Vec<Option<f64>> = observations.iter().map(|o| o.term_spread_30_60).collect();
    let spread_30_90: Vec<Option<f64>> = observations.iter().map(|o| o.term_spread_30_90).collect();

    let cm_iv_7d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_7d).collect();
    let cm_iv_14d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_14d).collect();
    let cm_iv_21d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_21d).collect();
    let cm_iv_30d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_30d).collect();
    let cm_iv_60d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_60d).collect();
    let cm_iv_90d: Vec<Option<f64>> = observations.iter().map(|o| o.cm_iv_90d).collect();
    let cm_interpolated: Vec<Option<bool>> =
        observations.iter().map(|o| o.cm_interpolated).collect();
    let cm_num_expirations: Vec<Option<u32>> = observations
        .iter()
        .map(|o| o.cm_num_expirations.map(|n| n as u32))
        .collect();
    let cm_spread_7_30: Vec<Option<f64>> = observations.iter().map(|o| o.cm_spread_7_30).collect();
    let cm_spread_30_60: Vec<Option<f64>> =
        observations.iter().map(|o| o.cm_spread_30_60).collect();
    let cm_spread_30_90: Vec<Option<f64>> =
        observations.iter().map(|o| o.cm_spread_30_90).collect();

    let hv_10d: Vec<Option<f64>> = observations.iter().map(|o| o.hv_10d).collect();
    let hv_20d: Vec<Option<f64>> = observations.iter().map(|o| o.hv_20d).collect();
    let hv_30d: Vec<Option<f64>> = observations.iter().map(|o| o.hv_30d).collect();
    let hv_60d: Vec<Option<f64>> = observations.iter().map(|o| o.hv_60d).collect();
    let iv_hv_spread_30d: Vec<Option<f64>> =
        observations.iter().map(|o| o.iv_hv_spread_30d).collect();

    let straddle_nearest: Vec<Option<f64>> = observations
        .iter()
        .map(|o| o.straddle_price_nearest)
        .collect();
    let expected_move_pct: Vec<Option<f64>> =
        observations.iter().map(|o| o.expected_move_pct).collect();
    let expected_move_85_pct: Vec<Option<f64>> = observations
        .iter()
        .map(|o| o.expected_move_85_pct)
        .collect();
    let straddle_30d: Vec<Option<f64>> =
        observations.iter().map(|o| o.straddle_price_30d).collect();
    let expected_move_30d_pct: Vec<Option<f64>> = observations
        .iter()
        .map(|o| o.expected_move_30d_pct)
        .collect();

    let mut df = DataFrame::new(vec![
        Series::new("symbol", symbols),
        Series::new("date", dates),
        Series::new("spot", spots),
        Series::new("atm_iv_nearest", iv_nearest),
        Series::new("nearest_dte", nearest_dte),
        Series::new("atm_iv_30d", iv_30d),
        Series::new("atm_iv_60d", iv_60d),
        Series::new("atm_iv_90d", iv_90d),
        Series::new("term_spread_30_60", spread_30_60),
        Series::new("term_spread_30_90", spread_30_90),
        Series::new("cm_iv_7d", cm_iv_7d),
        Series::new("cm_iv_14d", cm_iv_14d),
        Series::new("cm_iv_21d", cm_iv_21d),
        Series::new("cm_iv_30d", cm_iv_30d),
        Series::new("cm_iv_60d", cm_iv_60d),
        Series::new("cm_iv_90d", cm_iv_90d),
        Series::new("cm_interpolated", cm_interpolated),
        Series::new("cm_num_expirations", cm_num_expirations),
        Series::new("cm_spread_7_30", cm_spread_7_30),
        Series::new("cm_spread_30_60", cm_spread_30_60),
        Series::new("cm_spread_30_90", cm_spread_30_90),
        Series::new("hv_10d", hv_10d),
        Series::new("hv_20d", hv_20d),
        Series::new("hv_30d", hv_30d),
        Series::new("hv_60d", hv_60d),
        Series::new("iv_hv_spread_30d", iv_hv_spread_30d),
        Series::new("straddle_price_nearest", straddle_nearest),
        Series::new("expected_move_pct", expected_move_pct),
        Series::new("expected_move_85_pct", expected_move_85_pct),
        Series::new("straddle_price_30d", straddle_30d),
        Series::new("expected_move_30d_pct", expected_move_30d_pct),
    ])?;

    write_parquet_atomic(&mut df, output_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_writers_keep_the_spot_and_the_date() {
        let date = chrono::NaiveDate::from_ymd_opt(1970, 1, 3).unwrap();
        let obs = [AtmIvObservation::new(
            "TEST".into(),
            date,
            rust_decimal::Decimal::new(12345, 2),
        )];
        for (name, write) in [
            (
                "eod",
                write_atm_iv_parquet as fn(&[AtmIvObservation], &Path) -> Result<()>,
            ),
            ("minute", write_minute_aligned_iv_parquet),
        ] {
            let path =
                std::env::temp_dir().join(format!("cs_atm_{}_{name}.parquet", std::process::id()));
            write(&obs, &path).unwrap();
            let df = ParquetReader::new(std::fs::File::open(&path).unwrap())
                .finish()
                .unwrap();
            let spot = df.column("spot").unwrap().f64().unwrap();
            assert_eq!(spot.get(0), Some(123.45), "{name}");
            let days = df.column("date").unwrap().cast(&DataType::Int32).unwrap();
            assert_eq!(days.i32().unwrap().get(0), Some(2), "{name}");
            let _ = std::fs::remove_file(path);
        }
    }
}
