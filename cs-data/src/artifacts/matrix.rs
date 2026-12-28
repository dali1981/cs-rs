//! Matrix artifact writers and the unified Parquet/JSON snapshot reader.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use chrono::{DateTime, NaiveDate, Utc};
use cs_domain::artifacts::{
    DailyMarkRow, MatrixDropRow, StructuredMatrixRow, MATRIX_SCHEMA_VERSION,
};
use cs_domain::datetime::EASTERN;
use cs_domain::investment::TradeUnitSnapshot;
use cs_domain::position::DailyMarkSnapshot;
use cs_domain::{StructureKind, TradeDirection, TradingCalendar};
use polars::prelude::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use super::{
    validate_output_extension, write_atomic, write_parquet_atomic, ArtifactError, Context, Result,
};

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
        .ok_or_else(|| parse_err!("non-representable Decimal for {field}: {d}"))?;
    ensure!(val.is_finite(), "non-finite Decimal for {field}: {d}");
    Ok(val)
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

fn read_parquet(path: &Path, what: &str) -> Result<DataFrame> {
    let file = std::fs::File::open(path)
        .with_context(|| format!("failed to open {what} file {}", path.display()))?;
    ParquetReader::new(file)
        .finish()
        .with_context(|| format!("failed to read {what} Parquet {}", path.display()))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path, what: &str) -> Result<Vec<T>> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("failed to read {what} JSON {}", path.display()))?;
    serde_json::from_slice(&bytes)
        .with_context(|| format!("failed to parse {what} JSON {}", path.display()))
}

fn req<T>(v: Option<T>, field: &str, row: usize) -> Result<T> {
    v.ok_or_else(|| parse_err!("null {field} at row {row}"))
}

fn read_daily_mark_rows_parquet(path: &Path) -> Result<Vec<DailyMarkRow>> {
    let df = read_parquet(path, "daily marks")?;
    let trade_id_col = col_str_required(&df, "trade_id")?;
    let date_col = col_str_required(&df, "date")?;
    let spot_col = col_f64_required(&df, "spot")?;
    let opt_mark_col = col_f64_required(&df, "option_mark_value")?;
    let hedge_cum_col = col_f64_required(&df, "hedge_cum_pnl")?;
    let mtm_col = col_f64_required(&df, "daily_mtm_pnl")?;
    let opt_mtm_col = col_f64_optional(&df, "option_daily_mtm_pnl")?;
    let bpr_col = col_f64_optional(&df, "bpr_required")?;

    (0..df.height())
        .map(|i| {
            Ok(DailyMarkRow {
                trade_id: req(trade_id_col.get(i), "trade_id", i)?.to_string(),
                // the snapshot does not use these two
                vehicle_id: String::new(),
                symbol: String::new(),
                date: req(date_col.get(i), "date", i)?.to_string(),
                spot: req(spot_col.get(i), "spot", i)?,
                option_mark_value: req(opt_mark_col.get(i), "option_mark_value", i)?,
                hedge_cum_pnl: req(hedge_cum_col.get(i), "hedge_cum_pnl", i)?,
                daily_mtm_pnl: req(mtm_col.get(i), "daily_mtm_pnl", i)?,
                option_daily_mtm_pnl: get_opt_f64(&opt_mtm_col, i),
                bpr_required: get_opt_f64(&bpr_col, i),
            })
        })
        .collect()
}

fn read_daily_marks_map(path: &Path) -> Result<BTreeMap<String, Vec<DailyMarkSnapshot>>> {
    let rows: Vec<DailyMarkRow> = if validate_output_extension(path, "--daily-marks")? {
        read_daily_mark_rows_parquet(path)?
    } else {
        read_json(path, "daily marks")?
    };
    let mut map: BTreeMap<String, Vec<DailyMarkSnapshot>> = BTreeMap::new();
    for r in rows {
        let date = NaiveDate::parse_from_str(&r.date, "%Y-%m-%d")
            .with_context(|| format!("invalid date '{}' in daily marks", r.date))?;
        map.entry(r.trade_id).or_default().push(DailyMarkSnapshot {
            date,
            spot: r.spot,
            option_mark_value: f64_to_dec(r.option_mark_value, "option_mark_value")?,
            hedge_cum_pnl: f64_to_dec(r.hedge_cum_pnl, "hedge_cum_pnl")?,
            daily_mtm_pnl: f64_to_dec(r.daily_mtm_pnl, "daily_mtm_pnl")?,
            option_daily_mtm_pnl: opt_f64_to_dec(r.option_daily_mtm_pnl, "option_daily_mtm_pnl")?,
            bpr_required: opt_f64_to_dec(r.bpr_required, "bpr_required")?,
        });
    }
    for marks in map.values_mut() {
        marks.sort_by_key(|m| m.date);
    }
    Ok(map)
}

/// Parse a matrix Parquet file into rows. Columns the snapshot needs are required; the rest
/// default. Fields the snapshot never reads are left at their `Default`.
fn read_matrix_rows_parquet(
    path: &Path,
    filter: Option<&HashSet<&str>>,
) -> Result<Vec<StructuredMatrixRow>> {
    let df = read_parquet(path, "matrix")?;

    let version_col = col_u32_optional(&df, "schema_version")?;
    let has_version = df.column("schema_version").is_ok();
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
            path.display()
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

    let mut rows = Vec::with_capacity(df.height());
    for i in 0..df.height() {
        let vehicle_id = req(vehicle_col.get(i), "vehicle_id", i)?;
        if filter.is_some_and(|set| !set.contains(vehicle_id)) {
            continue;
        }
        let schema_version = if has_version {
            let found = version_col
                .as_ref()
                .and_then(|s| s.u32().ok()?.get(i))
                .unwrap_or(0);
            if found != MATRIX_SCHEMA_VERSION {
                return Err(ArtifactError::UnsupportedSchemaVersion {
                    found,
                    supported: MATRIX_SCHEMA_VERSION,
                });
            }
            found
        } else {
            0
        };
        let signal_name = req(signal_col.get(i), "signal_name", i)?;
        let symbol = req(sym_col.get(i), "symbol", i)?;
        let entry_time = req(entry_time_col.get(i), "entry_time", i)?;
        let exit_time = req(exit_time_col.get(i), "exit_time", i)?;
        let trade_id = match trade_id_col.and_then(|c| c.get(i)) {
            Some(id) => id.to_string(),
            None => format!(
                "{}|{}|{}|{}|{}",
                signal_name,
                vehicle_id,
                symbol,
                parse_rfc3339_utc(entry_time, "entry_time")?.timestamp(),
                parse_rfc3339_utc(exit_time, "exit_time")?.timestamp()
            ),
        };
        let option_pnl = req(opt_pnl_col.get(i), "option_pnl", i)?;
        let hedge_pnl = get_opt_f64(&hedge_pnl_col, i);
        let total_pnl = match get_opt_f64(&total_pnl_col, i) {
            Some(t) => t,
            None => dec_to_f64(
                f64_to_dec(option_pnl, "option_pnl")?
                    + opt_f64_to_dec(hedge_pnl, "hedge_pnl")?.unwrap_or_default(),
                "total_pnl",
            )?,
        };
        rows.push(StructuredMatrixRow {
            schema_version,
            trade_id,
            signal_name: signal_name.to_string(),
            vehicle_id: vehicle_id.to_string(),
            symbol: symbol.to_string(),
            structure_kind: req(kind_col.get(i), "structure_kind", i)?.to_string(),
            direction: req(dir_col.get(i), "direction", i)?.to_string(),
            entry_time: entry_time.to_string(),
            exit_time: exit_time.to_string(),
            n_legs: req(n_legs_col.get(i), "n_legs", i)?,
            spot_entry: req(spot_entry_col.get(i), "spot_entry", i)?,
            entry_net_cost: req(entry_cost_col.get(i), "entry_net_cost", i)?,
            gross_pnl: req(gross_pnl_col.get(i), "gross_pnl", i)?,
            trading_costs: req(costs_col.get(i), "trading_costs", i)?,
            option_pnl,
            hedge_pnl,
            total_pnl,
            has_static_arb_violation: arb_col.get(i).unwrap_or(false),
            entry_static_arb_violation: entry_arb_col.and_then(|c| c.get(i)).unwrap_or(false),
            is_0dte_exit: dte0_col.get(i).unwrap_or(false),
            all_print: all_print_col.and_then(|c| c.get(i)).unwrap_or(false),
            atm_iv_front: get_opt_f64(&atm_iv_col, i),
            iv_entry: get_opt_f64(&iv_entry_col, i),
            capital_required: get_opt_f64(&cap_req_col, i),
            bpr_peak_option: get_opt_f64(&bpr_peak_col, i),
            hedge_capital: get_opt_f64(&hedge_cap_col, i),
            entry_initial_margin: get_opt_f64(&entry_margin_col, i),
            theoretical_max_loss: get_opt_f64(&max_loss_col, i),
            gross_leg_premium_entry: get_opt_f64(&gross_prem_en_col, i),
            gross_leg_premium_exit: get_opt_f64(&gross_prem_ex_col, i),
            ex_ante_stress_loss: get_opt_f64(&stress_col, i),
            iv_term_ratio: get_opt_f64(&iv_ratio_col, i),
            hold_trading_days: hold_days_col
                .as_ref()
                .and_then(|s| s.u32().ok()?.get(i))
                .unwrap_or(0),
            ..StructuredMatrixRow::default()
        });
    }
    Ok(rows)
}

fn read_matrix_rows_json(
    path: &Path,
    filter: Option<&HashSet<&str>>,
) -> Result<Vec<StructuredMatrixRow>> {
    let mut rows: Vec<StructuredMatrixRow> = read_json(path, "matrix")?;
    if let Some(found) = rows
        .iter()
        .map(|r| r.schema_version)
        .find(|v| *v > MATRIX_SCHEMA_VERSION)
    {
        return Err(ArtifactError::UnsupportedSchemaVersion {
            found,
            supported: MATRIX_SCHEMA_VERSION,
        });
    }
    if let Some(set) = filter {
        rows.retain(|r| set.contains(r.vehicle_id.as_str()));
    }
    Ok(rows)
}

fn matrix_row_to_snapshot(
    r: StructuredMatrixRow,
    daily_marks: Option<Vec<DailyMarkSnapshot>>,
) -> Result<TradeUnitSnapshot> {
    let entry_time = parse_rfc3339_utc(&r.entry_time, "entry_time")?;
    let exit_time = parse_rfc3339_utc(&r.exit_time, "exit_time")?;
    let entry_date = entry_time.with_timezone(&EASTERN).date_naive();
    let exit_date = exit_time.with_timezone(&EASTERN).date_naive();
    let hold_trading_days = if r.hold_trading_days >= 1 {
        r.hold_trading_days
    } else {
        TradingCalendar::trading_days_count(entry_date, exit_date).max(1) as u32
    };
    let hedge_pnl = opt_f64_to_dec(r.hedge_pnl, "hedge_pnl")?;
    let net_pnl = f64_to_dec(r.option_pnl, "option_pnl")?;
    let cap_req = opt_f64_to_dec(r.capital_required, "capital_required")?;
    let bpr_peak = opt_f64_to_dec(r.bpr_peak_option, "bpr_peak_option")?;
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
        hold_trading_days,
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
        gross_leg_premium_exit: opt_f64_to_dec(r.gross_leg_premium_exit, "gross_leg_premium_exit")?,
        capital_required_val: combine_capital_required(cap_req, bpr_peak),
        entry_initial_margin: opt_f64_to_dec(r.entry_initial_margin, "entry_initial_margin")?,
        theoretical_max_loss: opt_f64_to_dec(r.theoretical_max_loss, "theoretical_max_loss")?,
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
        ex_ante_stress_loss: r.ex_ante_stress_loss.filter(|v| v.is_finite() && *v >= 0.0),
        entry_score: r.iv_term_ratio.filter(|v| v.is_finite()),
        daily_marks,
    };
    snap.validate()
        .map_err(|e| ArtifactError::Validation(e.to_string()))?;
    Ok(snap)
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

    let rows = if is_parquet {
        read_matrix_rows_parquet(matrix_path, filter_set.as_ref())?
    } else {
        read_matrix_rows_json(matrix_path, filter_set.as_ref())?
    };
    if rows.iter().any(|r| r.schema_version == 0) {
        tracing::warn!(
            "Matrix file '{}' has no schema_version; reading it as a legacy unversioned artifact.",
            matrix_path.display()
        );
    }

    let total_mark_trades = marks_map.len();
    let mut matched_mark_trades = 0usize;
    let mut snapshots = Vec::with_capacity(rows.len());
    for row in rows {
        let daily_marks = marks_map.remove(&row.trade_id);
        if daily_marks.is_some() {
            matched_mark_trades += 1;
        }
        snapshots.push(matrix_row_to_snapshot(row, daily_marks)?);
    }

    if daily_marks_path.is_some() && matched_mark_trades == 0 && !snapshots.is_empty() {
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
                .ok_or_else(|| parse_err!("null vehicle_id in drops row {i}"))?;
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

/// Build a typed Polars [`DataFrame`] from flat matrix rows.
pub fn rows_to_dataframe(rows: &[StructuredMatrixRow]) -> Result<DataFrame> {
    let df = DataFrame::new(vec![
        Series::new(
            "schema_version",
            rows.iter().map(|r| r.schema_version).collect::<Vec<_>>(),
        ),
        Series::new(
            "trade_id",
            rows.iter().map(|r| r.trade_id.as_str()).collect::<Vec<_>>(),
        ),
        Series::new(
            "signal_name",
            rows.iter()
                .map(|r| r.signal_name.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "vehicle_id",
            rows.iter()
                .map(|r| r.vehicle_id.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "structure_kind",
            rows.iter()
                .map(|r| r.structure_kind.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "direction",
            rows.iter()
                .map(|r| r.direction.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "option_type",
            rows.iter()
                .map(|r| r.option_type.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "symbol",
            rows.iter().map(|r| r.symbol.as_str()).collect::<Vec<_>>(),
        ),
        Series::new(
            "earnings_date",
            rows.iter()
                .map(|r| r.earnings_date.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "earnings_time",
            rows.iter()
                .map(|r| r.earnings_time.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_time",
            rows.iter()
                .map(|r| r.entry_time.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_time",
            rows.iter()
                .map(|r| r.exit_time.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new("n_legs", rows.iter().map(|r| r.n_legs).collect::<Vec<_>>()),
        Series::new(
            "center_strike",
            rows.iter().map(|r| r.center_strike).collect::<Vec<_>>(),
        ),
        Series::new(
            "lower_strike",
            rows.iter().map(|r| r.lower_strike).collect::<Vec<_>>(),
        ),
        Series::new(
            "upper_strike",
            rows.iter().map(|r| r.upper_strike).collect::<Vec<_>>(),
        ),
        Series::new(
            "front_expiry",
            rows.iter()
                .map(|r| r.front_expiry.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "back_expiry",
            rows.iter()
                .map(|r| r.back_expiry.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "wing_width_abs",
            rows.iter().map(|r| r.wing_width_abs).collect::<Vec<_>>(),
        ),
        Series::new(
            "wing_width_pct_spot",
            rows.iter()
                .map(|r| r.wing_width_pct_spot)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "is_asymmetric_wings",
            rows.iter()
                .map(|r| r.is_asymmetric_wings)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "spot_entry",
            rows.iter().map(|r| r.spot_entry).collect::<Vec<_>>(),
        ),
        Series::new(
            "spot_exit",
            rows.iter().map(|r| r.spot_exit).collect::<Vec<_>>(),
        ),
        Series::new(
            "spot_ret_pct",
            rows.iter().map(|r| r.spot_ret_pct).collect::<Vec<_>>(),
        ),
        Series::new(
            "dte_front",
            rows.iter().map(|r| r.dte_front).collect::<Vec<_>>(),
        ),
        Series::new(
            "dte_back",
            rows.iter().map(|r| r.dte_back).collect::<Vec<_>>(),
        ),
        Series::new(
            "days_to_earnings",
            rows.iter().map(|r| r.days_to_earnings).collect::<Vec<_>>(),
        ),
        Series::new(
            "atm_iv_front",
            rows.iter().map(|r| r.atm_iv_front).collect::<Vec<_>>(),
        ),
        Series::new(
            "atm_iv_back",
            rows.iter().map(|r| r.atm_iv_back).collect::<Vec<_>>(),
        ),
        Series::new(
            "iv_term_ratio",
            rows.iter().map(|r| r.iv_term_ratio).collect::<Vec<_>>(),
        ),
        Series::new(
            "iv_term_diff",
            rows.iter().map(|r| r.iv_term_diff).collect::<Vec<_>>(),
        ),
        Series::new(
            "skew_25d_front",
            rows.iter().map(|r| r.skew_25d_front).collect::<Vec<_>>(),
        ),
        Series::new(
            "butterfly_25d_front",
            rows.iter()
                .map(|r| r.butterfly_25d_front)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "surface_point_count",
            rows.iter()
                .map(|r| r.surface_point_count)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "iv_entry",
            rows.iter().map(|r| r.iv_entry).collect::<Vec<_>>(),
        ),
        Series::new(
            "iv_exit",
            rows.iter().map(|r| r.iv_exit).collect::<Vec<_>>(),
        ),
        Series::new(
            "iv_change",
            rows.iter().map(|r| r.iv_change).collect::<Vec<_>>(),
        ),
        Series::new(
            "net_delta",
            rows.iter().map(|r| r.net_delta).collect::<Vec<_>>(),
        ),
        Series::new(
            "net_gamma",
            rows.iter().map(|r| r.net_gamma).collect::<Vec<_>>(),
        ),
        Series::new(
            "net_theta",
            rows.iter().map(|r| r.net_theta).collect::<Vec<_>>(),
        ),
        Series::new(
            "net_vega",
            rows.iter().map(|r| r.net_vega).collect::<Vec<_>>(),
        ),
        Series::new(
            "front_vega",
            rows.iter().map(|r| r.front_vega).collect::<Vec<_>>(),
        ),
        Series::new(
            "back_vega",
            rows.iter().map(|r| r.back_vega).collect::<Vec<_>>(),
        ),
        Series::new(
            "weighted_vega",
            rows.iter().map(|r| r.weighted_vega).collect::<Vec<_>>(),
        ),
        Series::new(
            "gamma_1pct_delta_drift",
            rows.iter()
                .map(|r| r.gamma_1pct_delta_drift)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "vega_pct_spot",
            rows.iter().map(|r| r.vega_pct_spot).collect::<Vec<_>>(),
        ),
        Series::new(
            "theta_pct_spot",
            rows.iter().map(|r| r.theta_pct_spot).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_net_cost",
            rows.iter().map(|r| r.entry_net_cost).collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_net_cost",
            rows.iter().map(|r| r.exit_net_cost).collect::<Vec<_>>(),
        ),
        Series::new(
            "capital_required",
            rows.iter().map(|r| r.capital_required).collect::<Vec<_>>(),
        ),
        Series::new(
            "bpr_peak_option",
            rows.iter().map(|r| r.bpr_peak_option).collect::<Vec<_>>(),
        ),
        Series::new(
            "hedge_capital",
            rows.iter().map(|r| r.hedge_capital).collect::<Vec<_>>(),
        ),
        Series::new(
            "min_capital_floor",
            rows.iter().map(|r| r.min_capital_floor).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_initial_margin",
            rows.iter()
                .map(|r| r.entry_initial_margin)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "notional_100x",
            rows.iter().map(|r| r.notional_100x).collect::<Vec<_>>(),
        ),
        Series::new(
            "expected_move_100x",
            rows.iter()
                .map(|r| r.expected_move_100x)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "hold_trading_days",
            rows.iter().map(|r| r.hold_trading_days).collect::<Vec<_>>(),
        ),
        Series::new(
            "ex_ante_stress_loss",
            rows.iter()
                .map(|r| r.ex_ante_stress_loss)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "gross_leg_premium_entry",
            rows.iter()
                .map(|r| r.gross_leg_premium_entry)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "gross_leg_premium_exit",
            rows.iter()
                .map(|r| r.gross_leg_premium_exit)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "theoretical_max_loss",
            rows.iter()
                .map(|r| r.theoretical_max_loss)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "has_static_arb_violation",
            rows.iter()
                .map(|r| r.has_static_arb_violation)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_static_arb_violation",
            rows.iter()
                .map(|r| r.entry_static_arb_violation)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "is_0dte_exit",
            rows.iter().map(|r| r.is_0dte_exit).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_print_legs",
            rows.iter().map(|r| r.entry_print_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_parity_legs",
            rows.iter().map(|r| r.entry_parity_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_surface_legs",
            rows.iter()
                .map(|r| r.entry_surface_legs)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_stale_legs",
            rows.iter().map(|r| r.entry_stale_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_print_legs",
            rows.iter().map(|r| r.exit_print_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_parity_legs",
            rows.iter().map(|r| r.exit_parity_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_surface_legs",
            rows.iter().map(|r| r.exit_surface_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_stale_legs",
            rows.iter().map(|r| r.exit_stale_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "all_entry_print",
            rows.iter().map(|r| r.all_entry_print).collect::<Vec<_>>(),
        ),
        Series::new(
            "all_exit_print",
            rows.iter().map(|r| r.all_exit_print).collect::<Vec<_>>(),
        ),
        Series::new(
            "all_print",
            rows.iter().map(|r| r.all_print).collect::<Vec<_>>(),
        ),
        Series::new(
            "any_surface",
            rows.iter().map(|r| r.any_surface).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_pricing_conditions",
            rows.iter()
                .map(|r| r.entry_pricing_conditions.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_pricing_conditions",
            rows.iter()
                .map(|r| r.exit_pricing_conditions.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "gross_pnl",
            rows.iter().map(|r| r.gross_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "trading_costs",
            rows.iter().map(|r| r.trading_costs).collect::<Vec<_>>(),
        ),
        Series::new(
            "option_pnl",
            rows.iter().map(|r| r.option_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "hedge_pnl",
            rows.iter().map(|r| r.hedge_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "total_pnl",
            rows.iter().map(|r| r.total_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "option_ret_on_capital_pct",
            rows.iter()
                .map(|r| r.option_ret_on_capital_pct)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "ret_on_capital_pct",
            rows.iter()
                .map(|r| r.ret_on_capital_pct)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "ret_on_max_loss_pct",
            rows.iter()
                .map(|r| r.ret_on_max_loss_pct)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "rehedge_count",
            rows.iter().map(|r| r.rehedge_count).collect::<Vec<_>>(),
        ),
        Series::new(
            "realized_vol",
            rows.iter().map(|r| r.realized_vol).collect::<Vec<_>>(),
        ),
        Series::new(
            "delta_pnl",
            rows.iter().map(|r| r.delta_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "gamma_pnl",
            rows.iter().map(|r| r.gamma_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "theta_pnl",
            rows.iter().map(|r| r.theta_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "vega_pnl",
            rows.iter().map(|r| r.vega_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "unexplained_pnl",
            rows.iter().map(|r| r.unexplained_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "has_daily_attr",
            rows.iter().map(|r| r.has_daily_attr).collect::<Vec<_>>(),
        ),
        Series::new(
            "degraded_enrichments",
            rows.iter()
                .map(|r| r.degraded_enrichments.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "success",
            rows.iter().map(|r| r.success).collect::<Vec<_>>(),
        ),
    ])?;
    Ok(df)
}

/// Write matrix rows to `.parquet` (Polars) or `.json`.
pub fn write_matrix_rows(rows: &[StructuredMatrixRow], output_path: &Path) -> Result<()> {
    if validate_output_extension(output_path, "--output")? {
        let mut df = rows_to_dataframe(rows)?;
        write_parquet_atomic(&mut df, output_path)
    } else {
        let json = serde_json::to_vec_pretty(rows)?;
        write_atomic(output_path, json)?;
        Ok(())
    }
}

/// Write the daily MTM sidecar to `.parquet` or `.json`.
pub fn write_daily_mark_rows(rows: &[DailyMarkRow], output_path: &Path) -> Result<()> {
    let is_parquet = validate_output_extension(output_path, "--daily-marks-output")?;
    if is_parquet {
        let mut df = DataFrame::new(vec![
            Series::new(
                "trade_id",
                rows.iter().map(|r| r.trade_id.as_str()).collect::<Vec<_>>(),
            ),
            Series::new(
                "vehicle_id",
                rows.iter()
                    .map(|r| r.vehicle_id.as_str())
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "symbol",
                rows.iter().map(|r| r.symbol.as_str()).collect::<Vec<_>>(),
            ),
            Series::new(
                "date",
                rows.iter().map(|r| r.date.as_str()).collect::<Vec<_>>(),
            ),
            Series::new("spot", rows.iter().map(|r| r.spot).collect::<Vec<_>>()),
            Series::new(
                "option_mark_value",
                rows.iter().map(|r| r.option_mark_value).collect::<Vec<_>>(),
            ),
            Series::new(
                "hedge_cum_pnl",
                rows.iter().map(|r| r.hedge_cum_pnl).collect::<Vec<_>>(),
            ),
            Series::new(
                "daily_mtm_pnl",
                rows.iter().map(|r| r.daily_mtm_pnl).collect::<Vec<_>>(),
            ),
            Series::new(
                "option_daily_mtm_pnl",
                rows.iter()
                    .map(|r| r.option_daily_mtm_pnl)
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "bpr_required",
                rows.iter().map(|r| r.bpr_required).collect::<Vec<_>>(),
            ),
        ])?;
        write_parquet_atomic(&mut df, output_path)
    } else {
        let json = serde_json::to_vec_pretty(&rows)?;
        write_atomic(output_path, json)?;
        Ok(())
    }
}

/// Write dropped opportunities to `.parquet` or `.json`.
pub fn write_matrix_drop_rows(rows: &[MatrixDropRow], output_path: &Path) -> Result<()> {
    let is_parquet = validate_output_extension(output_path, "--drops-output")?;
    if is_parquet {
        let mut df = DataFrame::new(vec![
            Series::new(
                "vehicle_id",
                rows.iter()
                    .map(|r| r.vehicle_id.as_str())
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "symbol",
                rows.iter().map(|r| r.symbol.as_str()).collect::<Vec<_>>(),
            ),
            Series::new(
                "earnings_date",
                rows.iter()
                    .map(|r| r.earnings_date.as_str())
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "earnings_time",
                rows.iter()
                    .map(|r| r.earnings_time.as_str())
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "reason",
                rows.iter().map(|r| r.reason.as_str()).collect::<Vec<_>>(),
            ),
            Series::new(
                "details",
                rows.iter()
                    .map(|r| r.details.as_deref())
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "phase",
                rows.iter().map(|r| r.phase.as_str()).collect::<Vec<_>>(),
            ),
        ])?;
        write_parquet_atomic(&mut df, output_path)
    } else {
        let json = serde_json::to_vec_pretty(&rows)?;
        write_atomic(output_path, json)?;
        Ok(())
    }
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
            schema_version: MATRIX_SCHEMA_VERSION,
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

    fn temp_file(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("cs_art_{}_{name}", std::process::id()))
    }

    fn write_frame(df: &mut DataFrame, path: &Path) {
        ParquetWriter::new(std::fs::File::create(path).unwrap())
            .finish(df)
            .unwrap();
    }

    #[test]
    fn schema_version_round_trips_and_unknown_versions_fail_loud() {
        for name in ["ver.json", "ver.parquet"] {
            let path = temp_file(name);
            let mut row = sample_row("t1", "v", "condor", "short");
            write_matrix_rows(&[row.clone()], &path).unwrap();
            assert_eq!(read_matrix_snapshots(&path, None, None).unwrap().len(), 1);

            row.schema_version = 99;
            write_matrix_rows(&[row], &path).unwrap();
            let err = read_matrix_snapshots(&path, None, None).unwrap_err();
            assert!(
                matches!(
                    err,
                    ArtifactError::UnsupportedSchemaVersion {
                        found: 99,
                        supported: 1
                    }
                ),
                "{name}: {err}"
            );
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn legacy_unversioned_files_read_the_same_as_current_ones() {
        let row = sample_row("t1", "v", "condor", "short");
        let current = temp_file("cur.parquet");
        write_matrix_rows(std::slice::from_ref(&row), &current).unwrap();
        let expected = read_matrix_snapshots(&current, None, None).unwrap();

        let pq = temp_file("legacy.parquet");
        let df = rows_to_dataframe(std::slice::from_ref(&row)).unwrap();
        write_frame(&mut df.drop("schema_version").unwrap(), &pq);
        assert_eq!(read_matrix_snapshots(&pq, None, None).unwrap(), expected);

        let json = temp_file("legacy.json");
        let mut v = serde_json::to_value([&row]).unwrap();
        v[0].as_object_mut().unwrap().remove("schema_version");
        std::fs::write(&json, serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(read_matrix_snapshots(&json, None, None).unwrap(), expected);

        for p in [current, pq, json] {
            let _ = std::fs::remove_file(p);
        }
    }
}
