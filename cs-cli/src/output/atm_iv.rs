//! Parquet persistence for ATM IV study results.

use anyhow::Result;
use chrono::NaiveDate;
use cs_studies::{IvTimeSeriesResult, MinuteAlignedIvResult};
use polars::prelude::*;
use std::path::Path;

/// Write EOD ATM IV observations to a Parquet file.
pub fn write_atm_iv_parquet(result: &IvTimeSeriesResult, output_path: &Path) -> Result<()> {
    let symbols: Vec<String> = result
        .observations
        .iter()
        .map(|o| o.symbol.clone())
        .collect();
    let dates: Vec<i32> = result
        .observations
        .iter()
        .map(|o| {
            o.date
                .signed_duration_since(NaiveDate::from_ymd_opt(1970, 1, 1).unwrap())
                .num_days() as i32
        })
        .collect();
    let spots: Vec<f64> = result
        .observations
        .iter()
        .map(|o| o.spot.to_string().parse::<f64>().unwrap_or(0.0))
        .collect();

    let iv_nearest: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.atm_iv_nearest)
        .collect();
    let nearest_dte: Vec<Option<i64>> = result.observations.iter().map(|o| o.nearest_dte).collect();
    let iv_30d: Vec<Option<f64>> = result.observations.iter().map(|o| o.atm_iv_30d).collect();
    let iv_60d: Vec<Option<f64>> = result.observations.iter().map(|o| o.atm_iv_60d).collect();
    let iv_90d: Vec<Option<f64>> = result.observations.iter().map(|o| o.atm_iv_90d).collect();
    let spread_30_60: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.term_spread_30_60)
        .collect();
    let spread_30_90: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.term_spread_30_90)
        .collect();

    let cm_iv_7d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_7d).collect();
    let cm_iv_14d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_14d).collect();
    let cm_iv_21d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_21d).collect();
    let cm_iv_30d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_30d).collect();
    let cm_iv_60d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_60d).collect();
    let cm_iv_90d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_90d).collect();
    let cm_interpolated: Vec<Option<bool>> = result
        .observations
        .iter()
        .map(|o| o.cm_interpolated)
        .collect();
    let cm_num_expirations: Vec<Option<u32>> = result
        .observations
        .iter()
        .map(|o| o.cm_num_expirations.map(|n| n as u32))
        .collect();
    let cm_spread_7_30: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.cm_spread_7_30)
        .collect();
    let cm_spread_30_60: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.cm_spread_30_60)
        .collect();
    let cm_spread_30_90: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.cm_spread_30_90)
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
    ])?;

    let mut file = std::fs::File::create(output_path)?;
    ParquetWriter::new(&mut file).finish(&mut df)?;
    Ok(())
}

/// Write minute-aligned ATM IV observations to a Parquet file.
pub fn write_minute_aligned_iv_parquet(
    result: &MinuteAlignedIvResult,
    output_path: &Path,
) -> Result<()> {
    let symbols: Vec<String> = result
        .observations
        .iter()
        .map(|o| o.symbol.clone())
        .collect();
    let dates: Vec<i32> = result
        .observations
        .iter()
        .map(|o| {
            o.date
                .signed_duration_since(NaiveDate::from_ymd_opt(1970, 1, 1).unwrap())
                .num_days() as i32
        })
        .collect();
    let spots: Vec<f64> = result
        .observations
        .iter()
        .map(|o| o.spot.to_string().parse::<f64>().unwrap_or(0.0))
        .collect();

    let iv_nearest: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.atm_iv_nearest)
        .collect();
    let nearest_dte: Vec<Option<i64>> = result.observations.iter().map(|o| o.nearest_dte).collect();
    let iv_30d: Vec<Option<f64>> = result.observations.iter().map(|o| o.atm_iv_30d).collect();
    let iv_60d: Vec<Option<f64>> = result.observations.iter().map(|o| o.atm_iv_60d).collect();
    let iv_90d: Vec<Option<f64>> = result.observations.iter().map(|o| o.atm_iv_90d).collect();
    let spread_30_60: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.term_spread_30_60)
        .collect();
    let spread_30_90: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.term_spread_30_90)
        .collect();

    let cm_iv_7d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_7d).collect();
    let cm_iv_14d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_14d).collect();
    let cm_iv_21d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_21d).collect();
    let cm_iv_30d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_30d).collect();
    let cm_iv_60d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_60d).collect();
    let cm_iv_90d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_90d).collect();
    let cm_interpolated: Vec<Option<bool>> = result
        .observations
        .iter()
        .map(|o| o.cm_interpolated)
        .collect();
    let cm_num_expirations: Vec<Option<u32>> = result
        .observations
        .iter()
        .map(|o| o.cm_num_expirations.map(|n| n as u32))
        .collect();
    let cm_spread_7_30: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.cm_spread_7_30)
        .collect();
    let cm_spread_30_60: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.cm_spread_30_60)
        .collect();
    let cm_spread_30_90: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.cm_spread_30_90)
        .collect();

    let hv_10d: Vec<Option<f64>> = result.observations.iter().map(|o| o.hv_10d).collect();
    let hv_20d: Vec<Option<f64>> = result.observations.iter().map(|o| o.hv_20d).collect();
    let hv_30d: Vec<Option<f64>> = result.observations.iter().map(|o| o.hv_30d).collect();
    let hv_60d: Vec<Option<f64>> = result.observations.iter().map(|o| o.hv_60d).collect();
    let iv_hv_spread_30d: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.iv_hv_spread_30d)
        .collect();

    let straddle_nearest: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.straddle_price_nearest)
        .collect();
    let expected_move_pct: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.expected_move_pct)
        .collect();
    let expected_move_85_pct: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.expected_move_85_pct)
        .collect();
    let straddle_30d: Vec<Option<f64>> = result
        .observations
        .iter()
        .map(|o| o.straddle_price_30d)
        .collect();
    let expected_move_30d_pct: Vec<Option<f64>> = result
        .observations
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

    let mut file = std::fs::File::create(output_path)?;
    ParquetWriter::new(&mut file).finish(&mut df)?;
    Ok(())
}
