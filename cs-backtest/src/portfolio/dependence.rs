//! Calendar-series alignment and the shrinkage dependence matrix.

use super::error::PortfolioError;
use chrono::NaiveDate;
use cs_domain::portfolio::{CalendarSeriesMode, DependenceMatrix, PureSignalReport};
use cs_portfolio_math::{downside_correlation_matrix, ledoit_wolf_constant_corr};
use std::collections::{BTreeMap, BTreeSet};

const MIN_VARIANCE_EPS: f64 = 1e-18;

#[derive(Debug, Clone)]
pub(super) struct AlignedSeries {
    pub(super) strategy_ids: Vec<String>,
    pub(super) dates: Vec<NaiveDate>,
    pub(super) matrix: Vec<Vec<f64>>,
    pub(super) series_mode: CalendarSeriesMode,
}

pub(super) fn align_calendar_series(
    reports: &[(&str, &PureSignalReport)],
) -> Option<AlignedSeries> {
    if reports.is_empty() {
        return None;
    }

    let mut strategy_ids = Vec::with_capacity(reports.len());
    let mut maps: Vec<BTreeMap<NaiveDate, f64>> = Vec::with_capacity(reports.len());
    let mut union_dates: BTreeSet<NaiveDate> = BTreeSet::new();
    let mut mode_acc: Option<CalendarSeriesMode> = None;

    for &(strategy_id, report) in reports {
        let Some(cb) = report.calendar_book.as_ref() else {
            continue;
        };
        if cb.series.is_empty() {
            continue;
        }
        strategy_ids.push(strategy_id.to_string());
        mode_acc = Some(match mode_acc {
            None => cb.series_mode,
            Some(prev) if prev == cb.series_mode => prev,
            Some(_) => CalendarSeriesMode::Mixed,
        });
        let mut day_map = BTreeMap::new();
        for pt in &cb.series {
            if pt.slot_capacity_return.is_finite() {
                day_map.insert(pt.date, pt.slot_capacity_return);
                union_dates.insert(pt.date);
            }
        }
        maps.push(day_map);
    }

    if strategy_ids.is_empty() || union_dates.is_empty() {
        return None;
    }

    let series_mode = mode_acc.unwrap_or(CalendarSeriesMode::Mixed);
    let dates: Vec<NaiveDate> = union_dates.into_iter().collect();
    let mut matrix = Vec::with_capacity(dates.len());
    for &d in &dates {
        let row: Vec<f64> = maps
            .iter()
            .map(|m| m.get(&d).copied().unwrap_or(0.0))
            .collect();
        matrix.push(row);
    }

    Some(AlignedSeries {
        strategy_ids,
        dates,
        matrix,
        series_mode,
    })
}

pub(super) fn filter_nonzero_variance_series(
    aligned: &AlignedSeries,
    context_label: &str,
) -> (Option<AlignedSeries>, Vec<String>) {
    let t = aligned.matrix.len();
    if t < 2 {
        return (None, Vec::new());
    }
    let m = aligned.strategy_ids.len();
    let mut keep_indices = Vec::new();
    let mut warnings = Vec::new();

    for j in 0..m {
        let col: Vec<f64> = aligned.matrix.iter().map(|row| row[j]).collect();
        let mu = col.iter().sum::<f64>() / t as f64;
        let mle_var = col.iter().map(|v| (v - mu) * (v - mu)).sum::<f64>() / t as f64;
        if mle_var > MIN_VARIANCE_EPS {
            keep_indices.push(j);
        } else {
            warnings.push(format!(
                "{context_label}: strategy '{}' has zero variance ({mle_var:.3e}); excluded from covariance estimation (weight 0.0).",
                aligned.strategy_ids[j]
            ));
        }
    }

    if keep_indices.is_empty() {
        return (None, warnings);
    }

    let strategy_ids: Vec<String> = keep_indices
        .iter()
        .map(|&j| aligned.strategy_ids[j].clone())
        .collect();
    let matrix: Vec<Vec<f64>> = aligned
        .matrix
        .iter()
        .map(|row| keep_indices.iter().map(|&j| row[j]).collect())
        .collect();

    (
        Some(AlignedSeries {
            strategy_ids,
            dates: aligned.dates.clone(),
            matrix,
            series_mode: aligned.series_mode,
        }),
        warnings,
    )
}

pub(super) fn compute_dependence_matrix(
    aligned: &AlignedSeries,
) -> Result<(DependenceMatrix, Vec<Vec<f64>>), PortfolioError> {
    let lw = ledoit_wolf_constant_corr(&aligned.matrix)?;
    let downside = downside_correlation_matrix(&aligned.matrix)?;
    let shrunk = lw.shrunk_covariance.clone();
    Ok((
        DependenceMatrix {
            strategy_ids: aligned.strategy_ids.clone(),
            n_observations: aligned.dates.len(),
            shrinkage_intensity: lw.shrinkage_intensity,
            sample_covariance: lw.sample_covariance,
            shrunk_covariance: lw.shrunk_covariance,
            correlation: lw.correlation,
            downside_correlation: downside,
        },
        shrunk,
    ))
}
