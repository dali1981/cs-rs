//! Parquet/JSON reader for `cs matrix` outputs and tidy writers for Stages 1–3 investment reports.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, NaiveDate, Utc};
use cs_backtest::investment::PortfolioAllocationResult;
use cs_domain::datetime::EASTERN;
use cs_domain::investment::{PureSignalReport, RiskResponseCurve, TradeUnitSnapshot};
use cs_domain::position::DailyMarkSnapshot;
use cs_domain::{StructureKind, TradeDirection, TradingCalendar};
use polars::prelude::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::Serialize;

use super::structured_df::{
    validate_output_extension, write_parquet_atomic, DailyMarkRow, MatrixDropRow,
    StructuredMatrixRow,
};
use super::write_atomic;

fn parse_structure_kind(s: &str) -> Result<StructureKind> {
    match s.trim().to_ascii_lowercase().as_str() {
        "straddle" => Ok(StructureKind::Straddle),
        "strangle" => Ok(StructureKind::Strangle),
        "butterfly" => Ok(StructureKind::Butterfly),
        "iron_butterfly" => Ok(StructureKind::IronButterfly),
        "condor" => Ok(StructureKind::Condor),
        "iron_condor" => Ok(StructureKind::IronCondor),
        "vertical" => Ok(StructureKind::Vertical),
        "calendar" => Ok(StructureKind::Calendar),
        "calendar_straddle" => Ok(StructureKind::CalendarStraddle),
        other => bail!("unknown structure_kind '{other}' in matrix file"),
    }
}

fn parse_direction(s: &str) -> Result<TradeDirection> {
    match s.trim().to_ascii_lowercase().as_str() {
        "long" => Ok(TradeDirection::Long),
        "short" => Ok(TradeDirection::Short),
        other => bail!("unknown direction '{other}' in matrix file"),
    }
}

fn parse_rfc3339_utc(s: &str, field: &str) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .map(|dt| dt.with_timezone(&Utc))
        .with_context(|| format!("invalid RFC3339 timestamp for {field}: '{s}'"))
}

fn f64_to_dec(v: f64, field: &str) -> Result<Decimal> {
    ensure!(v.is_finite(), "non-finite value for {field}: {v}");
    Decimal::try_from(v).with_context(|| format!("cannot represent {field}={v} as Decimal"))
}

fn opt_f64_to_dec(v: Option<f64>, field: &str) -> Result<Option<Decimal>> {
    match v {
        Some(x) if x.is_finite() => Ok(Some(f64_to_dec(x, field)?)),
        Some(x) => bail!("non-finite value for {field}: {x}"),
        None => Ok(None),
    }
}

fn dec_to_f64(d: Decimal, field: &str) -> Result<f64> {
    let val = d
        .to_f64()
        .ok_or_else(|| anyhow::anyhow!("non-representable Decimal for {field}: {d}"))?;
    ensure!(val.is_finite(), "non-finite Decimal for {field}: {d}");
    Ok(val)
}

fn opt_dec_to_f64(d: Option<Decimal>, field: &str) -> Result<Option<f64>> {
    match d {
        Some(v) => Ok(Some(dec_to_f64(v, field)?)),
        None => Ok(None),
    }
}

fn normalize_signal_name(s: &str) -> String {
    if s.trim().is_empty() {
        "unnamed_signal".to_string()
    } else {
        s.to_string()
    }
}

fn combine_capital_required(
    cap_req: Option<Decimal>,
    bpr_peak_opt: Option<Decimal>,
) -> Option<Decimal> {
    match (cap_req, bpr_peak_opt.filter(|v| *v > Decimal::ZERO)) {
        (Some(c), Some(b)) => Some(c.max(b)),
        (Some(c), None) => Some(c),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn derived_sibling_path(base: &Path, suffix: &str) -> Result<PathBuf> {
    let stem = base.file_stem().and_then(|s| s.to_str()).ok_or_else(|| {
        anyhow::anyhow!("output path '{}' has no valid file stem", base.display())
    })?;
    let ext = base
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("parquet");
    Ok(base.with_file_name(format!("{stem}_{suffix}.{ext}")))
}

fn col_str_required<'a>(df: &'a DataFrame, name: &str) -> Result<&'a StringChunked> {
    df.column(name)
        .with_context(|| format!("missing required column '{name}' in Parquet file"))?
        .str()
        .with_context(|| format!("column '{name}' is not a string column"))
}

fn col_f64_required<'a>(df: &'a DataFrame, name: &str) -> Result<&'a Float64Chunked> {
    df.column(name)
        .with_context(|| format!("missing required column '{name}' in Parquet file"))?
        .f64()
        .with_context(|| format!("column '{name}' is not a float64 column"))
}

fn col_bool_required<'a>(df: &'a DataFrame, name: &str) -> Result<&'a BooleanChunked> {
    df.column(name)
        .with_context(|| format!("missing required column '{name}' in Parquet file"))?
        .bool()
        .with_context(|| format!("column '{name}' is not a boolean column"))
}

fn col_u32_required(df: &DataFrame, name: &str) -> Result<Series> {
    df.column(name)
        .with_context(|| format!("missing required column '{name}' in Parquet file"))?
        .cast(&DataType::UInt32)
        .with_context(|| format!("column '{name}' cannot be cast to u32"))
}

fn col_f64_optional(df: &DataFrame, name: &str) -> Result<Option<Series>> {
    match df.column(name) {
        Ok(col) => {
            if matches!(col.dtype(), DataType::Null) {
                return Ok(None);
            }
            Ok(Some(col.cast(&DataType::Float64).with_context(|| {
                format!("column '{name}' cannot be cast to float64")
            })?))
        }
        Err(_) => Ok(None),
    }
}

fn col_u32_optional(df: &DataFrame, name: &str) -> Result<Option<Series>> {
    match df.column(name) {
        Ok(col) => {
            if matches!(col.dtype(), DataType::Null) {
                return Ok(None);
            }
            Ok(Some(col.cast(&DataType::UInt32).with_context(|| {
                format!("column '{name}' cannot be cast to u32")
            })?))
        }
        Err(_) => Ok(None),
    }
}

fn col_bool_optional<'a>(df: &'a DataFrame, name: &str) -> Result<Option<&'a BooleanChunked>> {
    match df.column(name) {
        Ok(col) => Ok(Some(col.bool().with_context(|| {
            format!("column '{name}' is not a boolean column")
        })?)),
        Err(_) => Ok(None),
    }
}

fn col_str_optional<'a>(df: &'a DataFrame, name: &str) -> Result<Option<&'a StringChunked>> {
    match df.column(name) {
        Ok(col) => {
            Ok(Some(col.str().with_context(|| {
                format!("column '{name}' is not a string column")
            })?))
        }
        Err(_) => Ok(None),
    }
}

fn get_opt_f64(series: &Option<Series>, idx: usize) -> Option<f64> {
    series.as_ref().and_then(|s| s.f64().ok()?.get(idx))
}

fn read_daily_marks_map(path: &Path) -> Result<BTreeMap<String, Vec<DailyMarkSnapshot>>> {
    let is_parquet = validate_output_extension(path, "--daily-marks")?;
    let mut map: BTreeMap<String, Vec<DailyMarkSnapshot>> = BTreeMap::new();

    if is_parquet {
        let file = std::fs::File::open(path)
            .with_context(|| format!("failed to open daily marks file {}", path.display()))?;
        let df = ParquetReader::new(file)
            .finish()
            .with_context(|| format!("failed to read daily marks Parquet {}", path.display()))?;
        let trade_id_col = col_str_required(&df, "trade_id")?;
        let date_col = col_str_required(&df, "date")?;
        let spot_col = col_f64_required(&df, "spot")?;
        let opt_mark_col = col_f64_required(&df, "option_mark_value")?;
        let hedge_cum_col = col_f64_required(&df, "hedge_cum_pnl")?;
        let mtm_col = col_f64_required(&df, "daily_mtm_pnl")?;
        let opt_mtm_col = col_f64_optional(&df, "option_daily_mtm_pnl")?;
        let bpr_col = col_f64_optional(&df, "bpr_required")?;

        for i in 0..df.height() {
            let tid = trade_id_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null trade_id in daily marks row {i}"))?;
            let date_str = date_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null date in daily marks row {i}"))?;
            let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
                .with_context(|| format!("invalid date '{date_str}' in daily marks row {i}"))?;
            let spot = spot_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null spot in daily marks row {i}"))?;
            let opt_mark = opt_mark_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null option_mark_value in daily marks row {i}"))?;
            let hedge_cum = hedge_cum_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null hedge_cum_pnl in daily marks row {i}"))?;
            let mtm = mtm_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null daily_mtm_pnl in daily marks row {i}"))?;
            let snap = DailyMarkSnapshot {
                date,
                spot,
                option_mark_value: f64_to_dec(opt_mark, "option_mark_value")?,
                hedge_cum_pnl: f64_to_dec(hedge_cum, "hedge_cum_pnl")?,
                daily_mtm_pnl: f64_to_dec(mtm, "daily_mtm_pnl")?,
                option_daily_mtm_pnl: opt_f64_to_dec(
                    get_opt_f64(&opt_mtm_col, i),
                    "option_daily_mtm_pnl",
                )?,
                bpr_required: opt_f64_to_dec(get_opt_f64(&bpr_col, i), "bpr_required")?,
            };
            map.entry(tid.to_string()).or_default().push(snap);
        }
    } else {
        let bytes = std::fs::read(path)
            .with_context(|| format!("failed to read daily marks JSON {}", path.display()))?;
        let rows: Vec<DailyMarkRow> = serde_json::from_slice(&bytes)
            .with_context(|| format!("failed to parse daily marks JSON {}", path.display()))?;
        for r in rows {
            let date = NaiveDate::parse_from_str(&r.date, "%Y-%m-%d")
                .with_context(|| format!("invalid date '{}' in daily marks JSON", r.date))?;
            map.entry(r.trade_id).or_default().push(DailyMarkSnapshot {
                date,
                spot: r.spot,
                option_mark_value: f64_to_dec(r.option_mark_value, "option_mark_value")?,
                hedge_cum_pnl: f64_to_dec(r.hedge_cum_pnl, "hedge_cum_pnl")?,
                daily_mtm_pnl: f64_to_dec(r.daily_mtm_pnl, "daily_mtm_pnl")?,
                option_daily_mtm_pnl: opt_f64_to_dec(
                    r.option_daily_mtm_pnl,
                    "option_daily_mtm_pnl",
                )?,
                bpr_required: opt_f64_to_dec(r.bpr_required, "bpr_required")?,
            });
        }
    }

    for marks in map.values_mut() {
        marks.sort_by_key(|m| m.date);
    }
    Ok(map)
}

/// Read `cs matrix` Parquet/JSON (+ optional daily marks sidecar) into validated [`TradeUnitSnapshot`]s.
pub fn read_matrix_snapshots(
    matrix_path: &Path,
    daily_marks_path: Option<&Path>,
    vehicle_filter: Option<&[String]>,
) -> Result<Vec<TradeUnitSnapshot>> {
    let is_parquet = validate_output_extension(matrix_path, "--matrix")?;
    let mut marks_map = match daily_marks_path {
        Some(p) => read_daily_marks_map(p)?,
        None => BTreeMap::new(),
    };
    let filter_set: Option<HashSet<&str>> =
        vehicle_filter.map(|vs| vs.iter().map(String::as_str).collect());

    let has_daily_marks_file = daily_marks_path.is_some();
    let total_mark_trades = marks_map.len();
    let mut matched_mark_trades = 0usize;
    let mut snapshots = Vec::new();
    if is_parquet {
        let file = std::fs::File::open(matrix_path)
            .with_context(|| format!("failed to open matrix file {}", matrix_path.display()))?;
        let df = ParquetReader::new(file)
            .finish()
            .with_context(|| format!("failed to read matrix Parquet {}", matrix_path.display()))?;

        let trade_id_col = col_str_optional(&df, "trade_id")?;
        let signal_col = col_str_required(&df, "signal_name")?;
        let vehicle_col = col_str_required(&df, "vehicle_id")?;
        let kind_col = col_str_required(&df, "structure_kind")?;
        let dir_col = col_str_required(&df, "direction")?;
        let sym_col = col_str_required(&df, "symbol")?;
        let entry_time_col = col_str_required(&df, "entry_time")?;
        let exit_time_col = col_str_required(&df, "exit_time")?;
        let n_legs_series = col_u32_required(&df, "n_legs")?;
        let n_legs_col = n_legs_series.u32()?;
        let spot_entry_col = col_f64_required(&df, "spot_entry")?;
        let entry_cost_col = col_f64_required(&df, "entry_net_cost")?;
        let gross_pnl_col = col_f64_required(&df, "gross_pnl")?;
        let costs_col = col_f64_required(&df, "trading_costs")?;
        let opt_pnl_col = col_f64_required(&df, "option_pnl")?;
        let arb_col = col_bool_required(&df, "has_static_arb_violation")?;
        let dte0_col = col_bool_required(&df, "is_0dte_exit")?;

        let atm_iv_col = col_f64_optional(&df, "atm_iv_front")?;
        let iv_entry_col = col_f64_optional(&df, "iv_entry")?;
        let cap_req_col = col_f64_optional(&df, "capital_required")?;
        let bpr_peak_col = col_f64_optional(&df, "bpr_peak_option")?;
        let hedge_cap_col = col_f64_optional(&df, "hedge_capital")?;
        let entry_margin_col = col_f64_optional(&df, "entry_initial_margin")?;
        if df.column("entry_initial_margin").is_err() {
            tracing::warn!(
                "Matrix Parquet '{}' lacks column 'entry_initial_margin'; \
                 Stage 2/3 strictly skips trades with MissingMinCapital.",
                matrix_path.display()
            );
        }
        let max_loss_col = col_f64_optional(&df, "theoretical_max_loss")?;
        let gross_prem_en_col = col_f64_optional(&df, "gross_leg_premium_entry")?;
        let gross_prem_ex_col = col_f64_optional(&df, "gross_leg_premium_exit")?;
        let hedge_pnl_col = col_f64_optional(&df, "hedge_pnl")?;
        let total_pnl_col = col_f64_optional(&df, "total_pnl")?;
        let stress_col = col_f64_optional(&df, "ex_ante_stress_loss")?;
        let iv_ratio_col = col_f64_optional(&df, "iv_term_ratio")?;
        let hold_days_col = col_u32_optional(&df, "hold_trading_days")?;
        let entry_arb_col = col_bool_optional(&df, "entry_static_arb_violation")?;
        let all_print_col = col_bool_optional(&df, "all_print")?;

        for i in 0..df.height() {
            let vehicle_id = vehicle_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null vehicle_id at row {i}"))?;
            if let Some(ref set) = filter_set {
                if !set.contains(vehicle_id) {
                    continue;
                }
            }
            let signal_name = signal_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null signal_name at row {i}"))?;
            let symbol = sym_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null symbol at row {i}"))?;
            let structure_kind = parse_structure_kind(
                kind_col
                    .get(i)
                    .ok_or_else(|| anyhow::anyhow!("null structure_kind at row {i}"))?,
            )?;
            let direction = parse_direction(
                dir_col
                    .get(i)
                    .ok_or_else(|| anyhow::anyhow!("null direction at row {i}"))?,
            )?;
            let entry_time = parse_rfc3339_utc(
                entry_time_col
                    .get(i)
                    .ok_or_else(|| anyhow::anyhow!("null entry_time at row {i}"))?,
                "entry_time",
            )?;
            let exit_time = parse_rfc3339_utc(
                exit_time_col
                    .get(i)
                    .ok_or_else(|| anyhow::anyhow!("null exit_time at row {i}"))?,
                "exit_time",
            )?;
            let entry_date = entry_time.with_timezone(&EASTERN).date_naive();
            let exit_date = exit_time.with_timezone(&EASTERN).date_naive();
            let hold_trading_days = hold_days_col
                .as_ref()
                .and_then(|s| s.u32().ok()?.get(i))
                .filter(|&d| d >= 1)
                .unwrap_or_else(|| {
                    TradingCalendar::trading_days_count(entry_date, exit_date).max(1) as u32
                });
            let trade_id = trade_id_col
                .and_then(|c| c.get(i))
                .map(str::to_string)
                .unwrap_or_else(|| {
                    format!(
                        "{}|{}|{}|{}|{}",
                        signal_name,
                        vehicle_id,
                        symbol,
                        entry_time.timestamp(),
                        exit_time.timestamp()
                    )
                });
            let n_legs = n_legs_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null n_legs at row {i}"))?
                as usize;
            let spot_at_entry = spot_entry_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null spot_entry at row {i}"))?;
            let atm_iv_front = get_opt_f64(&atm_iv_col, i)
                .or_else(|| get_opt_f64(&iv_entry_col, i))
                .filter(|v| v.is_finite() && *v > 0.0);
            let entry_net_cost = f64_to_dec(
                entry_cost_col
                    .get(i)
                    .ok_or_else(|| anyhow::anyhow!("null entry_net_cost at row {i}"))?,
                "entry_net_cost",
            )?;
            let gross_pnl = f64_to_dec(
                gross_pnl_col
                    .get(i)
                    .ok_or_else(|| anyhow::anyhow!("null gross_pnl at row {i}"))?,
                "gross_pnl",
            )?;
            let trading_costs = f64_to_dec(
                costs_col
                    .get(i)
                    .ok_or_else(|| anyhow::anyhow!("null trading_costs at row {i}"))?,
                "trading_costs",
            )?;
            let net_pnl = f64_to_dec(
                opt_pnl_col
                    .get(i)
                    .ok_or_else(|| anyhow::anyhow!("null option_pnl at row {i}"))?,
                "option_pnl",
            )?;
            let hedge_pnl = opt_f64_to_dec(get_opt_f64(&hedge_pnl_col, i), "hedge_pnl")?;
            let total_pnl_with_hedge = match (hedge_pnl, get_opt_f64(&total_pnl_col, i)) {
                (Some(_), Some(t)) => Some(f64_to_dec(t, "total_pnl")?),
                (Some(h), None) => Some(net_pnl + h),
                (None, _) => None,
            };
            let has_static_arb_violation = arb_col.get(i).unwrap_or(false);
            let entry_static_arb_violation = entry_arb_col.and_then(|c| c.get(i)).unwrap_or(false);
            let is_0dte_exit = dte0_col.get(i).unwrap_or(false);
            let is_pure_print = all_print_col.and_then(|c| c.get(i)).unwrap_or(false);
            let ex_ante_stress_loss =
                get_opt_f64(&stress_col, i).filter(|v| v.is_finite() && *v >= 0.0);
            let entry_score = get_opt_f64(&iv_ratio_col, i).filter(|v| v.is_finite());

            let daily_marks = marks_map.remove(&trade_id);
            if daily_marks.is_some() {
                matched_mark_trades += 1;
            }
            let cap_req_dec = opt_f64_to_dec(get_opt_f64(&cap_req_col, i), "capital_required")?;
            let bpr_peak_dec = opt_f64_to_dec(get_opt_f64(&bpr_peak_col, i), "bpr_peak_option")?;
            let hedge_capital = match hedge_cap_col {
                Some(_) => opt_f64_to_dec(get_opt_f64(&hedge_cap_col, i), "hedge_capital")?,
                None => hedge_pnl.is_none().then_some(Decimal::ZERO),
            };
            let snap = TradeUnitSnapshot {
                trade_id,
                signal_name: normalize_signal_name(signal_name),
                vehicle_id: vehicle_id.to_string(),
                symbol: symbol.to_string(),
                structure_kind,
                direction,
                entry_time,
                exit_time,
                entry_date,
                exit_date,
                hold_trading_days,
                n_legs,
                spot_at_entry,
                atm_iv_front,
                entry_net_cost,
                gross_leg_premium_entry: opt_f64_to_dec(
                    get_opt_f64(&gross_prem_en_col, i),
                    "gross_leg_premium_entry",
                )?,
                gross_leg_premium_exit: opt_f64_to_dec(
                    get_opt_f64(&gross_prem_ex_col, i),
                    "gross_leg_premium_exit",
                )?,
                capital_required_val: combine_capital_required(cap_req_dec, bpr_peak_dec),
                entry_initial_margin: opt_f64_to_dec(
                    get_opt_f64(&entry_margin_col, i),
                    "entry_initial_margin",
                )?,
                theoretical_max_loss: opt_f64_to_dec(
                    get_opt_f64(&max_loss_col, i),
                    "theoretical_max_loss",
                )?,
                hedge_capital,
                gross_pnl,
                trading_costs,
                net_pnl,
                hedge_pnl,
                total_pnl_with_hedge,
                has_static_arb_violation,
                entry_static_arb_violation,
                is_0dte_exit,
                is_pure_print,
                ex_ante_stress_loss,
                entry_score,
                daily_marks,
            };
            snap.validate().map_err(anyhow::Error::msg)?;
            snapshots.push(snap);
        }
    } else {
        let bytes = std::fs::read(matrix_path)
            .with_context(|| format!("failed to read matrix JSON {}", matrix_path.display()))?;
        let rows: Vec<StructuredMatrixRow> = serde_json::from_slice(&bytes)
            .with_context(|| format!("failed to parse matrix JSON {}", matrix_path.display()))?;
        for r in rows {
            if let Some(ref set) = filter_set {
                if !set.contains(r.vehicle_id.as_str()) {
                    continue;
                }
            }
            let entry_time = parse_rfc3339_utc(&r.entry_time, "entry_time")?;
            let exit_time = parse_rfc3339_utc(&r.exit_time, "exit_time")?;
            let entry_date = entry_time.with_timezone(&EASTERN).date_naive();
            let exit_date = exit_time.with_timezone(&EASTERN).date_naive();
            let hedge_pnl = opt_f64_to_dec(r.hedge_pnl, "hedge_pnl")?;
            let net_pnl = f64_to_dec(r.option_pnl, "option_pnl")?;
            let daily_marks = marks_map.remove(&r.trade_id);
            if daily_marks.is_some() {
                matched_mark_trades += 1;
            }
            let cap_req_dec = opt_f64_to_dec(r.capital_required, "capital_required")?;
            let bpr_peak_dec = opt_f64_to_dec(r.bpr_peak_option, "bpr_peak_option")?;
            let hedge_capital = match r.hedge_capital {
                Some(h) => Some(f64_to_dec(h, "hedge_capital")?),
                None => hedge_pnl.is_none().then_some(Decimal::ZERO),
            };
            let snap = TradeUnitSnapshot {
                trade_id: r.trade_id,
                signal_name: normalize_signal_name(&r.signal_name),
                vehicle_id: r.vehicle_id,
                symbol: r.symbol,
                structure_kind: parse_structure_kind(&r.structure_kind)?,
                direction: parse_direction(&r.direction)?,
                entry_time,
                exit_time,
                entry_date,
                exit_date,
                hold_trading_days: r.hold_trading_days.max(1),
                n_legs: r.n_legs as usize,
                spot_at_entry: r.spot_entry,
                atm_iv_front: r
                    .atm_iv_front
                    .or(r.iv_entry)
                    .filter(|v| v.is_finite() && *v > 0.0),
                entry_net_cost: f64_to_dec(r.entry_net_cost, "entry_net_cost")?,
                gross_leg_premium_entry: opt_f64_to_dec(
                    r.gross_leg_premium_entry,
                    "gross_leg_premium_entry",
                )?,
                gross_leg_premium_exit: opt_f64_to_dec(
                    r.gross_leg_premium_exit,
                    "gross_leg_premium_exit",
                )?,
                capital_required_val: combine_capital_required(cap_req_dec, bpr_peak_dec),
                entry_initial_margin: opt_f64_to_dec(
                    r.entry_initial_margin,
                    "entry_initial_margin",
                )?,
                theoretical_max_loss: opt_f64_to_dec(
                    r.theoretical_max_loss,
                    "theoretical_max_loss",
                )?,
                hedge_capital,
                gross_pnl: f64_to_dec(r.gross_pnl, "gross_pnl")?,
                trading_costs: f64_to_dec(r.trading_costs, "trading_costs")?,
                net_pnl,
                hedge_pnl,
                total_pnl_with_hedge: hedge_pnl
                    .map(|_| f64_to_dec(r.total_pnl, "total_pnl"))
                    .transpose()?,
                has_static_arb_violation: r.has_static_arb_violation,
                entry_static_arb_violation: r.entry_static_arb_violation,
                is_0dte_exit: r.is_0dte_exit,
                is_pure_print: r.all_print,
                ex_ante_stress_loss: r.ex_ante_stress_loss,
                entry_score: r.iv_term_ratio,
                daily_marks,
            };
            snap.validate().map_err(anyhow::Error::msg)?;
            snapshots.push(snap);
        }
    }

    if has_daily_marks_file && matched_mark_trades == 0 && !snapshots.is_empty() {
        tracing::warn!(
            "--daily-marks file ({} trade_ids) matched 0 of {} matrix trades; falling back to cohort_realized.",
            total_mark_trades,
            snapshots.len()
        );
    }

    Ok(snapshots)
}

/// Read a `cs matrix --drops-output` JSON or Parquet file and count drops per `vehicle_id`.
pub fn read_matrix_drop_counts(path: &Path) -> Result<BTreeMap<String, usize>> {
    let is_parquet = validate_output_extension(path, "--drops")?;
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    if is_parquet {
        let file = std::fs::File::open(path)
            .with_context(|| format!("failed to open drops file {}", path.display()))?;
        let df = ParquetReader::new(file)
            .finish()
            .with_context(|| format!("failed to read drops Parquet {}", path.display()))?;
        let vehicle_col = col_str_required(&df, "vehicle_id")?;
        for i in 0..df.height() {
            let vid = vehicle_col
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("null vehicle_id in drops row {i}"))?;
            *counts.entry(vid.to_string()).or_insert(0) += 1;
        }
    } else {
        let bytes = std::fs::read(path)
            .with_context(|| format!("failed to read drops JSON {}", path.display()))?;
        let rows: Vec<MatrixDropRow> = serde_json::from_slice(&bytes)
            .with_context(|| format!("failed to parse drops JSON {}", path.display()))?;
        for row in rows {
            *counts.entry(row.vehicle_id).or_insert(0) += 1;
        }
    }
    Ok(counts)
}

/// Write Stage 1 pure signal reports to Parquet (plus `_cost_ladder` & `_calendar_series` sidecars) or JSON.
pub fn write_pure_signal_reports(
    reports: &[PureSignalReport],
    output_path: &Path,
    drop_counts: Option<&BTreeMap<String, usize>>,
) -> Result<()> {
    let is_parquet = validate_output_extension(output_path, "--output")?;
    if let Some(drops) = drop_counts {
        let unique_signals: HashSet<&str> =
            reports.iter().map(|r| r.signal_name.as_str()).collect();
        ensure!(
            unique_signals.len() <= 1,
            "--drops cannot be attributed per signal when evaluating multiple signals ({} found); \
             MatrixDropRow has no signal_name column",
            unique_signals.len()
        );
        if !drops.is_empty() && !reports.is_empty() {
            let matched = reports
                .iter()
                .filter(|r| drops.contains_key(&r.vehicle_id))
                .count();
            if matched == 0 {
                tracing::warn!(
                    "--drops file ({} vehicle_id entries) matched 0 of {} evaluated vehicles",
                    drops.len(),
                    reports.len()
                );
            }
        }
    }
    let fill_stats: Vec<(Option<u64>, Option<u64>, Option<f64>)> = reports
        .iter()
        .map(|r| match drop_counts {
            Some(drops) => {
                let dropped = *drops.get(&r.vehicle_id).unwrap_or(&0) as u64;
                let executed = r.hygiene_audit.total_trades as u64;
                let opportunities = executed + dropped;
                let fill_rate_pct =
                    (opportunities > 0).then(|| 100.0 * executed as f64 / opportunities as f64);
                (Some(dropped), Some(opportunities), fill_rate_pct)
            }
            None => (None, None, None),
        })
        .collect();

    if !is_parquet {
        let json = match drop_counts {
            None => serde_json::to_vec_pretty(reports)?,
            Some(_) => {
                let mut enriched = Vec::with_capacity(reports.len());
                for (rep, &(dropped_n, opportunities_n, fill_rate_pct)) in
                    reports.iter().zip(fill_stats.iter())
                {
                    let mut obj = serde_json::to_value(rep)?;
                    if let Some(map) = obj.as_object_mut() {
                        map.insert("dropped_n".to_string(), serde_json::json!(dropped_n));
                        map.insert(
                            "opportunities_n".to_string(),
                            serde_json::json!(opportunities_n),
                        );
                        map.insert(
                            "fill_rate_pct".to_string(),
                            serde_json::json!(fill_rate_pct),
                        );
                    }
                    enriched.push(obj);
                }
                serde_json::to_vec_pretty(&enriched)?
            }
        };
        write_atomic(output_path, json)?;
        return Ok(());
    }

    let mut summary_df = DataFrame::new(vec![
        Series::new(
            "signal_name",
            reports
                .iter()
                .map(|r| r.signal_name.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "vehicle_id",
            reports
                .iter()
                .map(|r| r.vehicle_id.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "min_capital_floor_threshold",
            reports
                .iter()
                .map(|r| dec_to_f64(r.min_capital_floor_threshold, "min_capital_floor_threshold"))
                .collect::<Result<Vec<_>>>()?,
        ),
        Series::new(
            "total_trades",
            reports
                .iter()
                .map(|r| r.hygiene_audit.total_trades as u64)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "dropped_n",
            fill_stats.iter().map(|s| s.0).collect::<Vec<_>>(),
        ),
        Series::new(
            "opportunities_n",
            fill_stats.iter().map(|s| s.1).collect::<Vec<_>>(),
        ),
        Series::new(
            "fill_rate_pct",
            fill_stats.iter().map(|s| s.2).collect::<Vec<_>>(),
        ),
        Series::new(
            "clean_trades",
            reports
                .iter()
                .map(|r| r.hygiene_audit.clean_trades as u64)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "excluded_trades",
            reports
                .iter()
                .map(|r| r.hygiene_audit.excluded_trades as u64)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_clean_trades",
            reports
                .iter()
                .map(|r| r.hygiene_audit.pure_print_clean_trades as u64)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "win_n",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.win_n as u64))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "loss_n",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.loss_n as u64))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "flat_n",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.flat_n as u64))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "mean_ret",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.mean))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "median_ret",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.median))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "win_rate",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.win_rate))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "loss_rate",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.loss_rate))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "mean_win",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.mean_win))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "mean_loss",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.mean_loss))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "median_win",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.median_win))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "median_loss",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.median_loss))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "payoff_ratio",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.payoff_ratio))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "gain_to_pain",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.gain_to_pain))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "std_ret",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.std))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "skewness",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.skewness))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "excess_kurtosis",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.excess_kurtosis))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "cvar_95",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.cvar_95))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "per_trade_sharpe",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.per_trade_sharpe))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_mean_ret",
            reports
                .iter()
                .map(|r| r.pure_print_min_capital_dist.as_ref().map(|d| d.mean))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_median_ret",
            reports
                .iter()
                .map(|r| r.pure_print_min_capital_dist.as_ref().map(|d| d.median))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_win_n",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .map(|d| d.win_n as u64)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_loss_n",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .map(|d| d.loss_n as u64)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_flat_n",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .map(|d| d.flat_n as u64)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_win_rate",
            reports
                .iter()
                .map(|r| r.pure_print_min_capital_dist.as_ref().map(|d| d.win_rate))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_loss_rate",
            reports
                .iter()
                .map(|r| r.pure_print_min_capital_dist.as_ref().map(|d| d.loss_rate))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_mean_win",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.mean_win)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_mean_loss",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.mean_loss)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_median_win",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.median_win)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_median_loss",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.median_loss)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_payoff_ratio",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.payoff_ratio)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_gain_to_pain",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.gain_to_pain)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "date_clustered_t_stat",
            reports
                .iter()
                .map(|r| r.inference.date_clustered_t_stat)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "psr_vs_zero",
            reports
                .iter()
                .map(|r| r.inference.psr_vs_zero)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "dsr",
            reports.iter().map(|r| r.inference.dsr).collect::<Vec<_>>(),
        ),
        Series::new(
            "calendar_series_mode",
            reports
                .iter()
                .map(|r| r.calendar_book.as_ref().map(|c| c.series_mode.as_str()))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "active_days",
            reports
                .iter()
                .map(|r| r.calendar_book.as_ref().map(|c| c.active_days as u64))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "slot_capacity_ann_sharpe",
            reports
                .iter()
                .map(|r| {
                    r.calendar_book
                        .as_ref()
                        .and_then(|c| c.slot_capacity_ann_sharpe)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "newey_west_t_stat",
            reports
                .iter()
                .map(|r| r.calendar_book.as_ref().and_then(|c| c.newey_west_t_stat))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "breakeven_half_spread_pct",
            reports
                .iter()
                .map(|r| r.breakeven_half_spread_pct)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "breakeven_dollars_per_leg_side",
            reports
                .iter()
                .map(|r| r.breakeven_dollars_per_leg_side)
                .collect::<Vec<_>>(),
        ),
    ])?;
    write_parquet_atomic(&mut summary_df, output_path)?;

    // Sidecar 1: cost ladder
    let mut cl_signal = Vec::new();
    let mut cl_vehicle = Vec::new();
    let mut cl_label = Vec::new();
    let mut cl_comm = Vec::new();
    let mut cl_hs = Vec::new();
    let mut cl_n = Vec::new();
    let mut cl_mean = Vec::new();
    let mut cl_median = Vec::new();
    let mut cl_sharpe = Vec::new();
    let mut cl_win = Vec::new();
    for r in reports {
        for o in &r.cost_stress_outcomes {
            cl_signal.push(r.signal_name.as_str());
            cl_vehicle.push(r.vehicle_id.as_str());
            cl_label.push(o.spec.label.as_str());
            cl_comm.push(dec_to_f64(
                o.spec.commission_per_leg_side,
                "commission_per_leg_side",
            )?);
            cl_hs.push(o.spec.half_spread_pct);
            cl_n.push(o.n_clean as u64);
            cl_mean.push(o.mean_min_capital_return);
            cl_median.push(o.median_min_capital_return);
            cl_sharpe.push(o.per_trade_sharpe);
            cl_win.push(o.win_rate);
        }
    }
    let mut cost_df = DataFrame::new(vec![
        Series::new("signal_name", cl_signal),
        Series::new("vehicle_id", cl_vehicle),
        Series::new("label", cl_label),
        Series::new("commission_per_leg_side", cl_comm),
        Series::new("half_spread_pct", cl_hs),
        Series::new("n_clean", cl_n),
        Series::new("mean_min_capital_return", cl_mean),
        Series::new("median_min_capital_return", cl_median),
        Series::new("per_trade_sharpe", cl_sharpe),
        Series::new("win_rate", cl_win),
    ])?;
    write_parquet_atomic(
        &mut cost_df,
        &derived_sibling_path(output_path, "cost_ladder")?,
    )?;

    // Sidecar 2: calendar series
    let mut cal_signal = Vec::new();
    let mut cal_vehicle = Vec::new();
    let mut cal_mode = Vec::new();
    let mut cal_date = Vec::new();
    let mut cal_active = Vec::new();
    let mut cal_ew = Vec::new();
    let mut cal_slot = Vec::new();
    for r in reports {
        if let Some(cb) = &r.calendar_book {
            for pt in &cb.series {
                cal_signal.push(r.signal_name.as_str());
                cal_vehicle.push(r.vehicle_id.as_str());
                cal_mode.push(cb.series_mode.as_str());
                cal_date.push(pt.date.format("%Y-%m-%d").to_string());
                cal_active.push(pt.active_count as u64);
                cal_ew.push(pt.active_ew_return);
                cal_slot.push(pt.slot_capacity_return);
            }
        }
    }
    let mut cal_df = DataFrame::new(vec![
        Series::new("signal_name", cal_signal),
        Series::new("vehicle_id", cal_vehicle),
        Series::new("series_mode", cal_mode),
        Series::new("date", cal_date),
        Series::new("active_count", cal_active),
        Series::new("active_ew_return", cal_ew),
        Series::new("slot_capacity_return", cal_slot),
    ])?;
    write_parquet_atomic(
        &mut cal_df,
        &derived_sibling_path(output_path, "calendar_series")?,
    )?;

    Ok(())
}

/// Write Stage 2 risk-response curves (2D grid + `min_viable_equity_90pct`) to Parquet or JSON.
pub fn write_risk_response_curves(curves: &[RiskResponseCurve], output_path: &Path) -> Result<()> {
    let is_parquet = validate_output_extension(output_path, "--output")?;
    if !is_parquet {
        let json = serde_json::to_vec_pretty(curves)?;
        write_atomic(output_path, json)?;
        return Ok(());
    }

    let mut signal_name = Vec::new();
    let mut vehicle_id = Vec::new();
    let mut policy = Vec::new();
    let mut target_risk = Vec::new();
    let mut initial_equity = Vec::new();
    let mut final_equity = Vec::new();
    let mut realized_ann_vol = Vec::new();
    let mut vol_tracking_ratio = Vec::new();
    let mut cagr = Vec::new();
    let mut total_return_pct = Vec::new();
    let mut ann_sharpe = Vec::new();
    let mut sortino = Vec::new();
    let mut calmar = Vec::new();
    let mut max_drawdown_pct = Vec::new();
    let mut worst_day_pct = Vec::new();
    let mut trades_evaluated = Vec::new();
    let mut trades_executed = Vec::new();
    let mut skip_rate_min_lot_pct = Vec::new();
    let mut skip_rate_bpr_pct = Vec::new();
    let mut mean_contracts = Vec::new();
    let mut mean_bpr_util_pct = Vec::new();
    let mut peak_bpr_util_pct = Vec::new();
    let mut binding_regime = Vec::new();
    let mut series_mode = Vec::new();
    let mut min_viable_equity_90pct = Vec::new();

    for c in curves {
        for p in &c.points {
            let mve = c
                .min_viable_equity_90pct
                .iter()
                .find(|(t, _)| (*t - p.target_risk).abs() <= 1e-12)
                .map(|(_, eq)| opt_dec_to_f64(*eq, "min_viable_equity_90pct"))
                .transpose()?
                .flatten();
            signal_name.push(c.signal_name.as_str());
            vehicle_id.push(c.vehicle_id.as_str());
            policy.push(c.policy_label.as_str());
            target_risk.push(p.target_risk);
            initial_equity.push(dec_to_f64(p.initial_equity, "initial_equity")?);
            final_equity.push(dec_to_f64(p.final_equity, "final_equity")?);
            realized_ann_vol.push(p.realized_ann_vol);
            vol_tracking_ratio.push(p.vol_tracking_ratio);
            cagr.push(p.cagr);
            total_return_pct.push(p.total_return_pct);
            ann_sharpe.push(p.ann_sharpe);
            sortino.push(p.sortino);
            calmar.push(p.calmar);
            max_drawdown_pct.push(p.max_drawdown_pct);
            worst_day_pct.push(p.worst_day_pct);
            trades_evaluated.push(p.trades_evaluated as u64);
            trades_executed.push(p.trades_executed as u64);
            skip_rate_min_lot_pct.push(p.skip_rate_min_lot_pct);
            skip_rate_bpr_pct.push(p.skip_rate_bpr_pct);
            mean_contracts.push(p.mean_contracts);
            mean_bpr_util_pct.push(p.mean_bpr_util_pct);
            peak_bpr_util_pct.push(p.peak_bpr_util_pct);
            binding_regime.push(format!("{:?}", p.binding_regime));
            series_mode.push(p.series_mode.as_str());
            min_viable_equity_90pct.push(mve);
        }
    }

    let mut df = DataFrame::new(vec![
        Series::new("signal_name", signal_name),
        Series::new("vehicle_id", vehicle_id),
        Series::new("policy", policy),
        Series::new("target_risk", target_risk),
        Series::new("initial_equity", initial_equity),
        Series::new("final_equity", final_equity),
        Series::new("realized_ann_vol", realized_ann_vol),
        Series::new("vol_tracking_ratio", vol_tracking_ratio),
        Series::new("cagr", cagr),
        Series::new("total_return_pct", total_return_pct),
        Series::new("ann_sharpe", ann_sharpe),
        Series::new("sortino", sortino),
        Series::new("calmar", calmar),
        Series::new("max_drawdown_pct", max_drawdown_pct),
        Series::new("worst_day_pct", worst_day_pct),
        Series::new("trades_evaluated", trades_evaluated),
        Series::new("trades_executed", trades_executed),
        Series::new("skip_rate_min_lot_pct", skip_rate_min_lot_pct),
        Series::new("skip_rate_bpr_pct", skip_rate_bpr_pct),
        Series::new("mean_contracts", mean_contracts),
        Series::new("mean_bpr_util_pct", mean_bpr_util_pct),
        Series::new("peak_bpr_util_pct", peak_bpr_util_pct),
        Series::new("binding_regime", binding_regime),
        Series::new("series_mode", series_mode),
        Series::new("min_viable_equity_90pct", min_viable_equity_90pct),
    ])?;
    write_parquet_atomic(&mut df, output_path)
}

#[derive(Serialize)]
struct RebalanceWeightJsonRow {
    rebalance_date: String,
    window_end_exclusive: Option<String>,
    n_observations: usize,
    diversification_ratio: Option<f64>,
    cash_weight: f64,
    weights: Vec<cs_domain::investment::SleeveWeight>,
}

#[derive(Serialize)]
struct RealizedMetricsJson {
    total_return_pct: f64,
    cagr: Option<f64>,
    ann_vol: Option<f64>,
    ann_sharpe: Option<f64>,
    sortino: Option<f64>,
    calmar: Option<f64>,
    max_drawdown_pct: f64,
    worst_day_pct: Option<f64>,
    mean_bpr_util_pct: f64,
    peak_bpr_util_pct: f64,
}

#[derive(Serialize)]
struct PortfolioAllocationJson<'a> {
    report: &'a cs_domain::investment::PortfolioAllocationReport,
    rebalance_history: Vec<RebalanceWeightJsonRow>,
    realized_metrics: RealizedMetricsJson,
}

/// Write Stage 3 portfolio allocation report to Parquet (with `_sleeves`, `_correlations`,
/// `_weights`, and `_equity_curve` sidecars) or JSON.
pub fn write_portfolio_allocation_result(
    result: &PortfolioAllocationResult,
    output_path: &Path,
) -> Result<()> {
    let is_parquet = validate_output_extension(output_path, "--output")?;
    let rep = &result.report;
    let rm = &result.realized_metrics;

    if !is_parquet {
        let payload = PortfolioAllocationJson {
            report: rep,
            rebalance_history: result
                .rebalance_history
                .iter()
                .map(|r| RebalanceWeightJsonRow {
                    rebalance_date: r.rebalance_date.format("%Y-%m-%d").to_string(),
                    window_end_exclusive: r
                        .window_end_exclusive
                        .map(|d| d.format("%Y-%m-%d").to_string()),
                    n_observations: r.n_observations,
                    diversification_ratio: r.diversification_ratio,
                    cash_weight: r.cash_weight,
                    weights: r.weights.clone(),
                })
                .collect(),
            realized_metrics: RealizedMetricsJson {
                total_return_pct: rm.total_return_pct,
                cagr: rm.cagr,
                ann_vol: rm.ann_vol,
                ann_sharpe: rm.ann_sharpe,
                sortino: rm.sortino,
                calmar: rm.calmar,
                max_drawdown_pct: rm.max_drawdown_pct,
                worst_day_pct: rm.worst_day_pct,
                mean_bpr_util_pct: rm.mean_bpr_util_pct,
                peak_bpr_util_pct: rm.peak_bpr_util_pct,
            },
        };
        let json = serde_json::to_vec_pretty(&payload)?;
        write_atomic(output_path, json)?;
        return Ok(());
    }

    let policy_str = format!("{:?}", rep.policy);
    let cadence_str = format!("{:?}", rep.rebalance_cadence);
    let warnings_joined = if rep.warnings.is_empty() {
        None
    } else {
        Some(rep.warnings.join(" | "))
    };
    let mut summary_df = DataFrame::new(vec![
        Series::new("policy", vec![policy_str.as_str()]),
        Series::new("rebalance_cadence", vec![cadence_str.as_str()]),
        Series::new("is_in_sample_only", vec![rep.is_in_sample_only]),
        Series::new("series_mode", vec![rep.series_mode.as_str()]),
        Series::new(
            "initial_equity",
            vec![dec_to_f64(rep.initial_equity, "initial_equity")?],
        ),
        Series::new(
            "final_equity",
            vec![dec_to_f64(rep.final_equity, "final_equity")?],
        ),
        Series::new("target_ann_vol", vec![rep.target_ann_vol]),
        Series::new("diversification_ratio", vec![rep.diversification_ratio]),
        Series::new("cash_weight", vec![rep.cash_weight]),
        Series::new(
            "start_date",
            vec![rep.start_date.map(|d| d.format("%Y-%m-%d").to_string())],
        ),
        Series::new(
            "end_date",
            vec![rep.end_date.map(|d| d.format("%Y-%m-%d").to_string())],
        ),
        Series::new("total_return_pct", vec![rm.total_return_pct]),
        Series::new("cagr", vec![rm.cagr]),
        Series::new("ann_vol", vec![rm.ann_vol]),
        Series::new("ann_sharpe", vec![rm.ann_sharpe]),
        Series::new("sortino", vec![rm.sortino]),
        Series::new("calmar", vec![rm.calmar]),
        Series::new("max_drawdown_pct", vec![rm.max_drawdown_pct]),
        Series::new("worst_day_pct", vec![rm.worst_day_pct]),
        Series::new("mean_bpr_util_pct", vec![rm.mean_bpr_util_pct]),
        Series::new("peak_bpr_util_pct", vec![rm.peak_bpr_util_pct]),
        Series::new("warnings", vec![warnings_joined]),
    ])?;
    write_parquet_atomic(&mut summary_df, output_path)?;

    // Sidecar 1: sleeves (screening + latest weights + attribution)
    let mut sl_id = Vec::new();
    let mut sl_veh = Vec::new();
    let mut sl_qual = Vec::new();
    let mut sl_reasons = Vec::new();
    let mut sl_n_clean = Vec::new();
    let mut sl_net_mean = Vec::new();
    let mut sl_weight = Vec::new();
    let mut sl_alloc_eq = Vec::new();
    let mut sl_ann_vol = Vec::new();
    let mut sl_rc_pct = Vec::new();
    let mut sl_pnl = Vec::new();
    let mut sl_contrib = Vec::new();
    let mut sl_exec = Vec::new();
    let mut sl_skip_lot = Vec::new();
    let mut sl_skip_bpr = Vec::new();
    for s in &rep.screening_outcomes {
        let w = rep
            .weights
            .iter()
            .find(|x| x.sleeve_id == s.sleeve.sleeve_id);
        let a = rep
            .attributions
            .iter()
            .find(|x| x.sleeve_id == s.sleeve.sleeve_id);
        sl_id.push(s.sleeve.sleeve_id.as_str());
        sl_veh.push(s.sleeve.vehicle_id.as_str());
        sl_qual.push(s.qualified);
        sl_reasons.push((!s.reasons.is_empty()).then(|| s.reasons.join("; ")));
        sl_n_clean.push(s.n_clean as u64);
        sl_net_mean.push(s.net_mean_return);
        sl_weight.push(w.map_or(0.0, |x| x.weight));
        sl_alloc_eq.push(match w {
            Some(x) => dec_to_f64(x.allocated_equity, "allocated_equity")?,
            None => 0.0,
        });
        sl_ann_vol.push(w.and_then(|x| x.standalone_ann_vol));
        sl_rc_pct.push(w.and_then(|x| x.risk_contribution_pct));
        sl_pnl.push(match a {
            Some(x) => dec_to_f64(x.realized_pnl, "realized_pnl")?,
            None => 0.0,
        });
        sl_contrib.push(a.map_or(0.0, |x| x.contribution_to_return_pct));
        sl_exec.push(a.map_or(0, |x| x.trades_executed as u64));
        sl_skip_lot.push(a.map_or(0, |x| x.trades_skipped_min_lot as u64));
        sl_skip_bpr.push(a.map_or(0, |x| x.trades_skipped_bpr as u64));
    }
    let mut sleeves_df = DataFrame::new(vec![
        Series::new("sleeve_id", sl_id),
        Series::new("vehicle_id", sl_veh),
        Series::new("qualified", sl_qual),
        Series::new("reasons", sl_reasons),
        Series::new("n_clean", sl_n_clean),
        Series::new("net_mean_return", sl_net_mean),
        Series::new("weight", sl_weight),
        Series::new("allocated_equity", sl_alloc_eq),
        Series::new("standalone_ann_vol", sl_ann_vol),
        Series::new("risk_contribution_pct", sl_rc_pct),
        Series::new("realized_pnl", sl_pnl),
        Series::new("contribution_to_return_pct", sl_contrib),
        Series::new("trades_executed", sl_exec),
        Series::new("trades_skipped_min_lot", sl_skip_lot),
        Series::new("trades_skipped_bpr", sl_skip_bpr),
    ])?;
    write_parquet_atomic(
        &mut sleeves_df,
        &derived_sibling_path(output_path, "sleeves")?,
    )?;

    // Sidecar 2: correlations (full & downside)
    let mut c_a = Vec::new();
    let mut c_b = Vec::new();
    let mut c_sample_cov = Vec::new();
    let mut c_shrunk_cov = Vec::new();
    let mut c_corr = Vec::new();
    let mut c_down = Vec::new();
    if let Some(dm) = &rep.dependence_matrix {
        for (i, id_i) in dm.sleeve_ids.iter().enumerate() {
            for (j, id_j) in dm.sleeve_ids.iter().enumerate() {
                c_a.push(id_i.as_str());
                c_b.push(id_j.as_str());
                c_sample_cov.push(dm.sample_covariance[i][j]);
                c_shrunk_cov.push(dm.shrunk_covariance[i][j]);
                c_corr.push(dm.correlation[i][j]);
                c_down.push(dm.downside_correlation[i][j]);
            }
        }
    }
    let mut corr_df = DataFrame::new(vec![
        Series::new("sleeve_a", c_a),
        Series::new("sleeve_b", c_b),
        Series::new("sample_cov", c_sample_cov),
        Series::new("shrunk_cov", c_shrunk_cov),
        Series::new("correlation", c_corr),
        Series::new("downside_correlation", c_down),
    ])?;
    write_parquet_atomic(
        &mut corr_df,
        &derived_sibling_path(output_path, "correlations")?,
    )?;

    // Sidecar 3: rebalance weights history
    let mut w_date = Vec::new();
    let mut w_end_excl = Vec::new();
    let mut w_nobs = Vec::new();
    let mut w_id = Vec::new();
    let mut w_wt = Vec::new();
    let mut w_eq = Vec::new();
    let mut w_vol = Vec::new();
    let mut w_rc = Vec::new();
    let mut w_dr = Vec::new();
    let mut w_cash = Vec::new();
    for rec in &result.rebalance_history {
        let d_str = rec.rebalance_date.format("%Y-%m-%d").to_string();
        let ex_str = rec
            .window_end_exclusive
            .map(|d| d.format("%Y-%m-%d").to_string());
        for sw in &rec.weights {
            w_date.push(d_str.clone());
            w_end_excl.push(ex_str.clone());
            w_nobs.push(rec.n_observations as u64);
            w_id.push(sw.sleeve_id.as_str());
            w_wt.push(sw.weight);
            w_eq.push(dec_to_f64(sw.allocated_equity, "allocated_equity")?);
            w_vol.push(sw.standalone_ann_vol);
            w_rc.push(sw.risk_contribution_pct);
            w_dr.push(rec.diversification_ratio);
            w_cash.push(rec.cash_weight);
        }
    }
    let mut weights_df = DataFrame::new(vec![
        Series::new("rebalance_date", w_date),
        Series::new("window_end_exclusive", w_end_excl),
        Series::new("n_observations", w_nobs),
        Series::new("sleeve_id", w_id),
        Series::new("weight", w_wt),
        Series::new("allocated_equity", w_eq),
        Series::new("standalone_ann_vol", w_vol),
        Series::new("risk_contribution_pct", w_rc),
        Series::new("diversification_ratio", w_dr),
        Series::new("cash_weight", w_cash),
    ])?;
    write_parquet_atomic(
        &mut weights_df,
        &derived_sibling_path(output_path, "weights")?,
    )?;

    // Sidecar 4: daily equity & BPR curve
    let mut eq_date = Vec::new();
    let mut eq_val = Vec::new();
    let mut eq_ret = Vec::new();
    let mut eq_dd = Vec::new();
    let mut eq_open = Vec::new();
    let mut eq_bpr = Vec::new();
    let mut eq_bpr_pct = Vec::new();
    for pt in &rep.equity_curve {
        eq_date.push(pt.date.format("%Y-%m-%d").to_string());
        eq_val.push(dec_to_f64(pt.equity, "equity")?);
        eq_ret.push(pt.daily_return);
        eq_dd.push(pt.drawdown_pct);
        eq_open.push(pt.open_positions as u64);
        eq_bpr.push(dec_to_f64(pt.bpr_used, "bpr_used")?);
        eq_bpr_pct.push(pt.bpr_utilization_pct);
    }
    let mut eq_df = DataFrame::new(vec![
        Series::new("date", eq_date),
        Series::new("equity", eq_val),
        Series::new("daily_return", eq_ret),
        Series::new("drawdown_pct", eq_dd),
        Series::new("open_positions", eq_open),
        Series::new("bpr_used", eq_bpr),
        Series::new("bpr_utilization_pct", eq_bpr_pct),
    ])?;
    write_parquet_atomic(
        &mut eq_df,
        &derived_sibling_path(output_path, "equity_curve")?,
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_row(
        trade_id: &str,
        vehicle_id: &str,
        kind: &str,
        direction: &str,
    ) -> StructuredMatrixRow {
        StructuredMatrixRow {
            trade_id: trade_id.to_string(),
            signal_name: "organic".to_string(),
            vehicle_id: vehicle_id.to_string(),
            structure_kind: kind.to_string(),
            direction: direction.to_string(),
            option_type: "call".to_string(),
            symbol: "TEST".to_string(),
            earnings_date: Some("2025-02-11".to_string()),
            earnings_time: Some("amc".to_string()),
            entry_time: "2025-02-10T20:55:00Z".to_string(),
            exit_time: "2025-02-12T15:30:00Z".to_string(),
            n_legs: 4,
            center_strike: None,
            lower_strike: Some(90.0),
            upper_strike: Some(110.0),
            front_expiry: Some("2025-03-21".to_string()),
            back_expiry: None,
            wing_width_abs: Some(5.0),
            wing_width_pct_spot: Some(5.0),
            is_asymmetric_wings: false,
            spot_entry: 100.0,
            spot_exit: 100.0,
            spot_ret_pct: Some(0.0),
            dte_front: Some(39),
            dte_back: None,
            days_to_earnings: Some(1),
            atm_iv_front: Some(0.35),
            atm_iv_back: None,
            iv_term_ratio: None,
            iv_term_diff: None,
            skew_25d_front: None,
            butterfly_25d_front: None,
            surface_point_count: 10,
            iv_entry: Some(0.35),
            iv_exit: Some(0.30),
            iv_change: Some(-0.05),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            front_vega: None,
            back_vega: None,
            weighted_vega: None,
            gamma_1pct_delta_drift: None,
            vega_pct_spot: None,
            theta_pct_spot: None,
            entry_net_cost: -200.0,
            exit_net_cost: -100.0,
            capital_required: Some(300.0),
            bpr_peak_option: Some(300.0),
            hedge_capital: Some(0.0),
            min_capital_floor: Some(300.0),
            entry_initial_margin: Some(300.0),
            notional_100x: 10_000.0,
            expected_move_100x: Some(500.0),
            hold_trading_days: 2,
            ex_ante_stress_loss: Some(300.0),
            gross_leg_premium_entry: Some(600.0),
            gross_leg_premium_exit: Some(300.0),
            theoretical_max_loss: Some(300.0),
            has_static_arb_violation: false,
            entry_static_arb_violation: false,
            is_0dte_exit: false,
            entry_print_legs: 4,
            entry_parity_legs: 0,
            entry_surface_legs: 0,
            entry_stale_legs: 0,
            exit_print_legs: 4,
            exit_parity_legs: 0,
            exit_surface_legs: 0,
            exit_stale_legs: 0,
            all_entry_print: true,
            all_exit_print: true,
            all_print: true,
            any_surface: false,
            entry_pricing_conditions: None,
            exit_pricing_conditions: None,
            gross_pnl: 100.0,
            trading_costs: 0.0,
            option_pnl: 100.0,
            hedge_pnl: None,
            total_pnl: 100.0,
            option_ret_on_capital_pct: Some(33.33),
            ret_on_capital_pct: Some(33.33),
            ret_on_max_loss_pct: Some(33.33),
            rehedge_count: 0,
            realized_vol: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            has_daily_attr: false,
            degraded_enrichments: None,
            success: true,
        }
    }

    #[test]
    fn read_matrix_snapshots_parses_condor_and_iron_condor() {
        let dir = std::env::temp_dir().join(format!("cs_inv_io_condor_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("matrix.json");
        let rows = vec![
            sample_row("t1", "condor-call-short", "condor", "short"),
            sample_row("t2", "iron-condor-short", "iron_condor", "short"),
        ];
        std::fs::write(&path, serde_json::to_vec(&rows).unwrap()).unwrap();

        let snaps = read_matrix_snapshots(&path, None, None).expect("parse condor and iron_condor");
        assert_eq!(snaps.len(), 2);
        assert_eq!(snaps[0].structure_kind, StructureKind::Condor);
        assert_eq!(snaps[1].structure_kind, StructureKind::IronCondor);
        let _ = std::fs::remove_dir_all(dir);
    }
}
