//! Pure statistical distribution, tail-risk, cluster-SE, HAC, and PSR/DSR kernels.

use crate::InvestmentMathError;
use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use statrs::distribution::{ContinuousCDF, Normal};

const ZERO_TOL_SCALE: f64 = 1e-12;

/// Standard normal quantile summary mirroring `cs-domain`'s pure return distribution contract.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuantileSummary {
    pub p1: f64,
    pub p5: f64,
    pub p10: f64,
    pub p25: f64,
    pub p50: f64,
    pub p75: f64,
    pub p90: f64,
    pub p95: f64,
    pub p99: f64,
}

/// Complete empirical return distribution summary.
///
/// Sign convention for `var_*` and `cvar_*`:
/// - Reported as **signed loss magnitudes** (`-quantile(1 - confidence)` and mean of `-r` for
///   observations `r <= quantile(1 - confidence)`). Positive values denote losses; negative values
///   denote gains even in the left tail.
#[derive(Debug, Clone, PartialEq)]
pub struct ReturnDistributionSummary {
    pub n: usize,
    pub win_n: usize,
    pub loss_n: usize,
    pub flat_n: usize,
    pub win_rate: f64,
    pub loss_rate: f64,
    pub mean: f64,
    pub median: f64,
    pub mean_win: Option<f64>,
    pub mean_loss: Option<f64>,
    pub median_win: Option<f64>,
    pub median_loss: Option<f64>,
    pub payoff_ratio: Option<f64>,
    pub trimmed_mean_5pct: f64,
    pub std: Option<f64>,
    pub mad: f64,
    pub downside_dev: Option<f64>,
    pub skewness: Option<f64>,
    pub excess_kurtosis: Option<f64>,
    pub quantiles: QuantileSummary,
    pub var_95: f64,
    pub cvar_95: f64,
    pub var_99: f64,
    pub cvar_99: f64,
    pub worst_trade: f64,
    pub best_trade: f64,
    pub gain_to_pain: Option<f64>,
    pub tail_ratio: Option<f64>,
    pub losses_beyond_min_capital_n: usize,
    pub per_trade_sharpe: Option<f64>,
    pub per_trade_sortino: Option<f64>,
    pub naive_t_stat: Option<f64>,
}

/// Empirical distribution of an underlying market mechanism metric relative to a threshold.
#[derive(Debug, Clone, PartialEq)]
pub struct MechanismDistributionSummary {
    pub n: usize,
    pub threshold: f64,
    pub above_n: usize,
    pub below_n: usize,
    pub equal_n: usize,
    pub pct_above: f64,
    pub pct_below: f64,
    pub mean: f64,
    pub median: f64,
    pub mean_above: Option<f64>,
    pub mean_below: Option<f64>,
    pub median_above: Option<f64>,
    pub median_below: Option<f64>,
    pub std: Option<f64>,
    pub mad: f64,
    pub skewness: Option<f64>,
    pub excess_kurtosis: Option<f64>,
    pub quantiles: QuantileSummary,
    pub min: f64,
    pub max: f64,
}

/// Overlapping-event and multiple-testing statistical inference summary.
#[derive(Debug, Clone, PartialEq)]
pub struct DateClusteredInferenceSummary {
    pub entry_cluster_count: usize,
    pub exit_cluster_count: usize,
    pub entry_clustered_se: Option<f64>,
    pub exit_clustered_se: Option<f64>,
    pub date_clustered_t_stat: Option<f64>,
    pub effective_sample_size: usize,
    pub trial_count: usize,
    pub psr_vs_zero: Option<f64>,
    pub dsr: Option<f64>,
}

/// Hypothesis-first evaluation pairing a market mechanism distribution with conditional payoffs.
///
/// When `expect_above == true`, the mechanism fires strictly above `threshold` (`v > threshold`);
/// when `expect_above == false`, it fires strictly below `threshold` (`v < threshold`).
/// Observations equal to `threshold` are classified as failed.
#[derive(Debug, Clone, PartialEq)]
pub struct HypothesisEvaluationSummary {
    pub threshold: f64,
    pub expect_above: bool,
    pub mechanism_dist: MechanismDistributionSummary,
    pub payoff_dist: ReturnDistributionSummary,
    pub fired_n: usize,
    pub failed_n: usize,
    pub fired_rate: f64,
    pub payoff_when_fired: Option<ReturnDistributionSummary>,
    pub payoff_when_failed: Option<ReturnDistributionSummary>,
    pub inference: DateClusteredInferenceSummary,
}

/// Result of conservative dual-date cluster-robust inference (`entry_date` vs. `exit_date`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConservativeClusterInference {
    pub entry_cluster_count: usize,
    pub exit_cluster_count: usize,
    pub entry_clustered_se: Option<f64>,
    pub exit_clustered_se: Option<f64>,
    pub conservative_se: Option<f64>,
    pub conservative_t_stat: Option<f64>,
}

fn all_finite(values: &[f64]) -> bool {
    !values.is_empty() && values.iter().all(|v| v.is_finite())
}

fn max_abs(values: &[f64]) -> f64 {
    values.iter().map(|v| v.abs()).fold(0.0_f64, f64::max)
}

fn is_effectively_zero(val: f64, scale: f64) -> bool {
    val <= ZERO_TOL_SCALE * (1.0 + scale)
}

fn sorted_finite(values: &[f64]) -> Option<Vec<f64>> {
    if !all_finite(values) {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    Some(sorted)
}

fn quantile_sorted(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() || !p.is_finite() || !(0.0..=1.0).contains(&p) {
        return None;
    }
    if sorted.len() == 1 {
        return Some(sorted[0]);
    }
    let pos = p * (sorted.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        Some(sorted[lo])
    } else {
        let w = pos - lo as f64;
        Some(sorted[lo] + w * (sorted[hi] - sorted[lo]))
    }
}

/// Arithmetic mean over finite non-empty samples.
pub fn mean(values: &[f64]) -> Option<f64> {
    if !all_finite(values) {
        return None;
    }
    Some(values.iter().sum::<f64>() / values.len() as f64)
}

/// Linearly interpolated empirical quantile (`p in [0, 1]`).
pub fn quantile(values: &[f64], p: f64) -> Option<f64> {
    let sorted = sorted_finite(values)?;
    quantile_sorted(&sorted, p)
}

/// Sample median (`p = 0.5`).
pub fn median(values: &[f64]) -> Option<f64> {
    quantile(values, 0.5)
}

/// Symmetric trimmed mean dropping `floor(n * trim_frac)` observations from each tail.
pub fn trimmed_mean(values: &[f64], trim_frac: f64) -> Option<f64> {
    if !trim_frac.is_finite() || !(0.0..0.5).contains(&trim_frac) {
        return None;
    }
    let sorted = sorted_finite(values)?;
    let n = sorted.len();
    let k = (n as f64 * trim_frac).floor() as usize;
    if 2 * k >= n {
        return None;
    }
    let slice = &sorted[k..(n - k)];
    Some(slice.iter().sum::<f64>() / slice.len() as f64)
}

/// Unbiased sample standard deviation (`n - 1` denominator).
pub fn sample_std(values: &[f64]) -> Option<f64> {
    if values.len() < 2 || !all_finite(values) {
        return None;
    }
    let mu = values.iter().sum::<f64>() / values.len() as f64;
    let var = values.iter().map(|v| (v - mu).powi(2)).sum::<f64>() / (values.len() - 1) as f64;
    (var.is_finite() && var >= 0.0).then(|| var.sqrt())
}

/// Unscaled median absolute deviation around the sample median (`median(|x_i - median(x)|)`).
pub fn mad(values: &[f64]) -> Option<f64> {
    let sorted = sorted_finite(values)?;
    let med = quantile_sorted(&sorted, 0.5)?;
    let mut abs_devs: Vec<f64> = sorted.iter().map(|v| (v - med).abs()).collect();
    abs_devs.sort_by(f64::total_cmp);
    quantile_sorted(&abs_devs, 0.5)
}

/// Lower semi-deviation below `target`: `sqrt((1/n) * sum(min(0, x_i - target)^2))`.
pub fn downside_deviation(values: &[f64], target: f64) -> Option<f64> {
    if !target.is_finite() || !all_finite(values) {
        return None;
    }
    let sq_sum = values
        .iter()
        .map(|&v| {
            let d = (v - target).min(0.0);
            d * d
        })
        .sum::<f64>();
    let dv = (sq_sum / values.len() as f64).sqrt();
    dv.is_finite().then_some(dv)
}

/// Bias-adjusted Fisher-Pearson sample skewness (`G1`, requires `n >= 3` and non-degenerate `std`).
pub fn sample_skewness(values: &[f64]) -> Option<f64> {
    let n = values.len();
    if n < 3 || !all_finite(values) {
        return None;
    }
    let mu = values.iter().sum::<f64>() / n as f64;
    let s = sample_std(values)?;
    if is_effectively_zero(s, max_abs(values)) {
        return None;
    }
    let m3 = values.iter().map(|v| ((v - mu) / s).powi(3)).sum::<f64>();
    let nf = n as f64;
    let g1 = (nf / ((nf - 1.0) * (nf - 2.0))) * m3;
    g1.is_finite().then_some(g1)
}

/// Bias-adjusted Fisher sample excess kurtosis (`G2`, `0` for Gaussian; requires `n >= 4` and non-degenerate `std`).
pub fn excess_kurtosis(values: &[f64]) -> Option<f64> {
    let n = values.len();
    if n < 4 || !all_finite(values) {
        return None;
    }
    let mu = values.iter().sum::<f64>() / n as f64;
    let s = sample_std(values)?;
    if is_effectively_zero(s, max_abs(values)) {
        return None;
    }
    let m4 = values.iter().map(|v| ((v - mu) / s).powi(4)).sum::<f64>();
    let nf = n as f64;
    let term1 = (nf * (nf + 1.0)) / ((nf - 1.0) * (nf - 2.0) * (nf - 3.0)) * m4;
    let term2 = 3.0 * (nf - 1.0).powi(2) / ((nf - 2.0) * (nf - 3.0));
    let g2 = term1 - term2;
    g2.is_finite().then_some(g2)
}

/// Empirical Value-at-Risk at `confidence in (0, 1)` reported as signed loss magnitude (`-quantile(1 - confidence)`).
///
/// Positive values indicate losses (e.g., `-12%` 5th percentile return yields `VaR_95 = +0.12`).
pub fn empirical_var(values: &[f64], confidence: f64) -> Option<f64> {
    if !confidence.is_finite() || !(0.0 < confidence && confidence < 1.0) {
        return None;
    }
    let q = quantile(values, 1.0 - confidence)?;
    Some(-q)
}

/// Empirical Conditional Value-at-Risk (Expected Shortfall) at `confidence in (0, 1)`.
///
/// Reported as signed loss magnitude: mean of `-r` over all observations `r <= quantile(1 - confidence)`.
/// Always satisfies `empirical_cvar >= empirical_var` for the same sample and confidence level.
pub fn empirical_cvar(values: &[f64], confidence: f64) -> Option<f64> {
    if !confidence.is_finite() || !(0.0 < confidence && confidence < 1.0) {
        return None;
    }
    let sorted = sorted_finite(values)?;
    let q = quantile_sorted(&sorted, 1.0 - confidence)?;
    // Guard against 1-ULP interpolation underflow below sorted[0] when left-tail values are tied
    // (e.g., defined-risk options spreads hitting identical max loss across >= 5% of trades).
    let cutoff = q.max(sorted[0]);
    let mut sum_loss = 0.0;
    let mut count = 0usize;
    for &v in &sorted {
        if v <= cutoff {
            sum_loss += -v;
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    Some(sum_loss / count as f64)
}

/// Gain-to-pain ratio: `sum(r > 0) / sum(|r < 0|)`. Returns `None` if there are no losses.
pub fn gain_to_pain(values: &[f64]) -> Option<f64> {
    if !all_finite(values) {
        return None;
    }
    let gains: f64 = values.iter().filter(|&&v| v > 0.0).sum();
    let losses: f64 = values.iter().filter(|&&v| v < 0.0).map(|v| v.abs()).sum();
    if is_effectively_zero(losses, max_abs(values)) {
        return None;
    }
    let ratio = gains / losses;
    ratio.is_finite().then_some(ratio)
}

/// Tail ratio: `p95 / |p5|`. Returns `None` unless the 5th percentile represents a genuine loss (`p5 < -1e-15`).
pub fn tail_ratio(values: &[f64]) -> Option<f64> {
    let sorted = sorted_finite(values)?;
    let p5 = quantile_sorted(&sorted, 0.05)?;
    let p95 = quantile_sorted(&sorted, 0.95)?;
    if p5 >= -1e-15 {
        return None;
    }
    let ratio = p95 / p5.abs();
    ratio.is_finite().then_some(ratio)
}

fn quantiles_from_sorted(sorted: &[f64]) -> Option<QuantileSummary> {
    Some(QuantileSummary {
        p1: quantile_sorted(sorted, 0.01)?,
        p5: quantile_sorted(sorted, 0.05)?,
        p10: quantile_sorted(sorted, 0.10)?,
        p25: quantile_sorted(sorted, 0.25)?,
        p50: quantile_sorted(sorted, 0.50)?,
        p75: quantile_sorted(sorted, 0.75)?,
        p90: quantile_sorted(sorted, 0.90)?,
        p95: quantile_sorted(sorted, 0.95)?,
        p99: quantile_sorted(sorted, 0.99)?,
    })
}

fn epoch_day(date: NaiveDate) -> i64 {
    i64::from(date.num_days_from_ce())
}

fn validate_trial_params(
    trial_count: usize,
    sr_variance_across_trials: Option<f64>,
) -> Result<(), InvestmentMathError> {
    if trial_count == 0 {
        return Err(InvestmentMathError::InvalidInput(
            "trial_count must be >= 1".to_string(),
        ));
    }
    if let Some(var) = sr_variance_across_trials {
        if !var.is_finite() || var < 0.0 {
            return Err(InvestmentMathError::InvalidInput(format!(
                "sr_variance_across_trials must be finite and >= 0, got {var}"
            )));
        }
    }
    Ok(())
}

/// Compute the full return distribution summary without dropping `r < -1.0` observations.
///
/// Rejects empty slices or any non-finite observation by returning `None`.
pub fn compute_return_distribution(values: &[f64]) -> Option<ReturnDistributionSummary> {
    let sorted = sorted_finite(values)?;
    let n = sorted.len();
    let scale = max_abs(values);
    let mu = values.iter().sum::<f64>() / n as f64;

    let wins: Vec<f64> = sorted.iter().copied().filter(|&v| v > 0.0).collect();
    let losses: Vec<f64> = sorted.iter().copied().filter(|&v| v < 0.0).collect();
    let win_n = wins.len();
    let loss_n = losses.len();
    let flat_n = n - win_n - loss_n;
    let win_rate = win_n as f64 / n as f64;
    let loss_rate = loss_n as f64 / n as f64;
    let mean_win = mean(&wins);
    let mean_loss = mean(&losses);
    let median_win = quantile_sorted(&wins, 0.5);
    let median_loss = quantile_sorted(&losses, 0.5);
    let payoff_ratio = match (mean_win, mean_loss) {
        (Some(mw), Some(ml)) if !is_effectively_zero(ml.abs(), scale) => {
            let ratio = mw / ml.abs();
            ratio.is_finite().then_some(ratio)
        }
        _ => None,
    };

    let quantiles = quantiles_from_sorted(&sorted)?;
    let med = quantiles.p50;
    let trimmed_mean_5pct = trimmed_mean(values, 0.05)?;
    let std = sample_std(values);
    let mad_val = mad(values)?;
    let dd = downside_deviation(values, 0.0);
    let skewness = sample_skewness(values);
    let ex_kurt = excess_kurtosis(values);

    let var_95 = empirical_var(values, 0.95)?;
    let cvar_95 = empirical_cvar(values, 0.95)?;
    let var_99 = empirical_var(values, 0.99)?;
    let cvar_99 = empirical_cvar(values, 0.99)?;
    let worst_trade = sorted[0];
    let best_trade = sorted[n - 1];
    let gtp = gain_to_pain(values);
    let tr = tail_ratio(values);
    let losses_beyond_min_capital_n = values.iter().filter(|&&v| v < -1.0).count();

    let per_trade_sharpe = std
        .filter(|&s| !is_effectively_zero(s, scale))
        .map(|s| mu / s);
    let per_trade_sortino = dd
        .filter(|&d| !is_effectively_zero(d, scale))
        .map(|d| mu / d);
    let naive_t_stat = std
        .filter(|&s| !is_effectively_zero(s, scale))
        .map(|s| mu / (s / (n as f64).sqrt()));

    Some(ReturnDistributionSummary {
        n,
        win_n,
        loss_n,
        flat_n,
        win_rate,
        loss_rate,
        mean: mu,
        median: med,
        mean_win,
        mean_loss,
        median_win,
        median_loss,
        payoff_ratio,
        trimmed_mean_5pct,
        std,
        mad: mad_val,
        downside_dev: dd,
        skewness,
        excess_kurtosis: ex_kurt,
        quantiles,
        var_95,
        cvar_95,
        var_99,
        cvar_99,
        worst_trade,
        best_trade,
        gain_to_pain: gtp,
        tail_ratio: tr,
        losses_beyond_min_capital_n,
        per_trade_sharpe,
        per_trade_sortino,
        naive_t_stat,
    })
}

/// Compute the empirical distribution of a market mechanism metric around `threshold`.
///
/// Rejects empty slices, non-finite `threshold`, or any non-finite value by returning `None`.
pub fn compute_mechanism_distribution(
    values: &[f64],
    threshold: f64,
) -> Option<MechanismDistributionSummary> {
    if !threshold.is_finite() {
        return None;
    }
    let sorted = sorted_finite(values)?;
    let n = sorted.len();

    let above: Vec<f64> = sorted.iter().copied().filter(|&v| v > threshold).collect();
    let below: Vec<f64> = sorted.iter().copied().filter(|&v| v < threshold).collect();
    let above_n = above.len();
    let below_n = below.len();
    let equal_n = n - above_n - below_n;
    let pct_above = above_n as f64 / n as f64;
    let pct_below = below_n as f64 / n as f64;

    let mu = values.iter().sum::<f64>() / n as f64;
    let quantiles = quantiles_from_sorted(&sorted)?;
    let med = quantiles.p50;

    Some(MechanismDistributionSummary {
        n,
        threshold,
        above_n,
        below_n,
        equal_n,
        pct_above,
        pct_below,
        mean: mu,
        median: med,
        mean_above: mean(&above),
        mean_below: mean(&below),
        median_above: quantile_sorted(&above, 0.5),
        median_below: quantile_sorted(&below, 0.5),
        std: sample_std(values),
        mad: mad(values)?,
        skewness: sample_skewness(values),
        excess_kurtosis: excess_kurtosis(values),
        quantiles,
        min: sorted[0],
        max: sorted[n - 1],
    })
}

/// Build overlapping-event and multiple-testing inference from precomputed integer date clusters.
pub fn compute_inference_summary(
    returns: &[f64],
    entry_clusters: &[i64],
    exit_clusters: &[i64],
    dist: Option<&ReturnDistributionSummary>,
    trial_count: usize,
    sr_variance_across_trials: Option<f64>,
) -> DateClusteredInferenceSummary {
    let entry_unique: BTreeSet<i64> = entry_clusters.iter().copied().collect();
    let exit_unique: BTreeSet<i64> = exit_clusters.iter().copied().collect();
    let cluster_inf = conservative_date_clustered_t_stat(returns, entry_clusters, exit_clusters);

    let effective_sample_size = if !entry_unique.is_empty() && !exit_unique.is_empty() {
        entry_unique.len().min(exit_unique.len())
    } else {
        returns.len()
    };

    let (psr_vs_zero, dsr) = match dist
        .and_then(|d| Some((d.per_trade_sharpe?, d.skewness?, d.excess_kurtosis? + 3.0)))
    {
        Some((sr, skew, raw_kurt)) => (
            probabilistic_sharpe_ratio(sr, 0.0, effective_sample_size, skew, raw_kurt),
            deflated_sharpe_ratio(
                sr,
                effective_sample_size,
                skew,
                raw_kurt,
                trial_count,
                sr_variance_across_trials,
            ),
        ),
        None => (None, None),
    };

    DateClusteredInferenceSummary {
        entry_cluster_count: entry_unique.len(),
        exit_cluster_count: exit_unique.len(),
        entry_clustered_se: cluster_inf.and_then(|c| c.entry_clustered_se),
        exit_clustered_se: cluster_inf.and_then(|c| c.exit_clustered_se),
        date_clustered_t_stat: cluster_inf.and_then(|c| c.conservative_t_stat),
        effective_sample_size,
        trial_count,
        psr_vs_zero,
        dsr,
    }
}

fn validate_date_order(
    entry_dates: &[NaiveDate],
    exit_dates: &[NaiveDate],
) -> Result<(), InvestmentMathError> {
    for (i, (&entry, &exit)) in entry_dates.iter().zip(exit_dates.iter()).enumerate() {
        if exit < entry {
            return Err(InvestmentMathError::InvalidInput(format!(
                "exit_dates[{i}] ({exit}) < entry_dates[{i}] ({entry})"
            )));
        }
    }
    Ok(())
}

/// Compute dual-date cluster-robust inference and PSR/DSR directly from aligned return and date slices.
pub fn compute_date_clustered_inference(
    returns: &[f64],
    entry_dates: &[NaiveDate],
    exit_dates: &[NaiveDate],
    trial_count: usize,
    sr_variance_across_trials: Option<f64>,
) -> Result<DateClusteredInferenceSummary, InvestmentMathError> {
    if returns.is_empty() {
        return Err(InvestmentMathError::InvalidInput(
            "returns must be non-empty".to_string(),
        ));
    }
    if returns.len() != entry_dates.len() || returns.len() != exit_dates.len() {
        return Err(InvestmentMathError::DimensionMismatch(format!(
            "mismatched slice lengths: returns={}, entry_dates={}, exit_dates={}",
            returns.len(),
            entry_dates.len(),
            exit_dates.len()
        )));
    }
    if !all_finite(returns) {
        return Err(InvestmentMathError::NonFinite(
            "returns contains non-finite value".to_string(),
        ));
    }
    validate_date_order(entry_dates, exit_dates)?;
    validate_trial_params(trial_count, sr_variance_across_trials)?;

    let entry_clusters: Vec<i64> = entry_dates.iter().copied().map(epoch_day).collect();
    let exit_clusters: Vec<i64> = exit_dates.iter().copied().map(epoch_day).collect();
    let dist = compute_return_distribution(returns);
    Ok(compute_inference_summary(
        returns,
        &entry_clusters,
        &exit_clusters,
        dist.as_ref(),
        trial_count,
        sr_variance_across_trials,
    ))
}

/// Evaluate a market hypothesis by pairing its mechanism distribution with conditional payoffs.
///
/// When `expect_above == true`, the mechanism fires strictly above `threshold` (`v > threshold`).
/// When `expect_above == false`, the mechanism fires strictly below `threshold` (`v < threshold`).
/// Values exactly equal to `threshold` are classified into `failed`.
pub fn evaluate_hypothesis_mechanism(
    mechanism_values: &[f64],
    returns: &[f64],
    entry_dates: &[NaiveDate],
    exit_dates: &[NaiveDate],
    threshold: f64,
    expect_above: bool,
    trial_count: usize,
    sr_variance_across_trials: Option<f64>,
) -> Result<HypothesisEvaluationSummary, InvestmentMathError> {
    if mechanism_values.is_empty() {
        return Err(InvestmentMathError::InvalidInput(
            "mechanism_values and returns must be non-empty".to_string(),
        ));
    }
    if mechanism_values.len() != returns.len()
        || mechanism_values.len() != entry_dates.len()
        || mechanism_values.len() != exit_dates.len()
    {
        return Err(InvestmentMathError::DimensionMismatch(format!(
            "mismatched slice lengths: mechanism_values={}, returns={}, entry_dates={}, exit_dates={}",
            mechanism_values.len(),
            returns.len(),
            entry_dates.len(),
            exit_dates.len()
        )));
    }
    if !threshold.is_finite() {
        return Err(InvestmentMathError::NonFinite(format!(
            "threshold must be finite, got {threshold}"
        )));
    }
    if !all_finite(mechanism_values) {
        return Err(InvestmentMathError::NonFinite(
            "mechanism_values contains non-finite value".to_string(),
        ));
    }
    if !all_finite(returns) {
        return Err(InvestmentMathError::NonFinite(
            "returns contains non-finite value".to_string(),
        ));
    }
    validate_date_order(entry_dates, exit_dates)?;
    validate_trial_params(trial_count, sr_variance_across_trials)?;

    let mechanism_dist =
        compute_mechanism_distribution(mechanism_values, threshold).ok_or_else(|| {
            InvestmentMathError::NumericalFailure(
                "failed to compute mechanism distribution".to_string(),
            )
        })?;
    let payoff_dist = compute_return_distribution(returns).ok_or_else(|| {
        InvestmentMathError::NumericalFailure("failed to compute payoff distribution".to_string())
    })?;

    let mut fired_returns = Vec::new();
    let mut failed_returns = Vec::new();
    for (&m, &r) in mechanism_values.iter().zip(returns.iter()) {
        let fired = if expect_above {
            m > threshold
        } else {
            m < threshold
        };
        if fired {
            fired_returns.push(r);
        } else {
            failed_returns.push(r);
        }
    }

    let fired_n = fired_returns.len();
    let failed_n = failed_returns.len();
    let fired_rate = fired_n as f64 / returns.len() as f64;
    let payoff_when_fired = compute_return_distribution(&fired_returns);
    let payoff_when_failed = compute_return_distribution(&failed_returns);

    let entry_clusters: Vec<i64> = entry_dates.iter().copied().map(epoch_day).collect();
    let exit_clusters: Vec<i64> = exit_dates.iter().copied().map(epoch_day).collect();
    let inference = compute_inference_summary(
        returns,
        &entry_clusters,
        &exit_clusters,
        Some(&payoff_dist),
        trial_count,
        sr_variance_across_trials,
    );

    Ok(HypothesisEvaluationSummary {
        threshold,
        expect_above,
        mechanism_dist,
        payoff_dist,
        fired_n,
        failed_n,
        fired_rate,
        payoff_when_fired,
        payoff_when_failed,
        inference,
    })
}

/// One-way Cameron-Gelbach-Miller cluster-robust standard error of the sample mean.
///
/// Uses `BTreeMap` for deterministic summation order and finite-sample adjustment `G / (G - 1)`.
/// Reduces identically to `sample_std / sqrt(n)` when every observation belongs to a distinct cluster.
pub fn date_clustered_se(values: &[f64], cluster_ids: &[i64]) -> Option<(f64, usize)> {
    let n = values.len();
    if n < 2 || cluster_ids.len() != n || !all_finite(values) {
        return None;
    }
    let mu = values.iter().sum::<f64>() / n as f64;
    let mut cluster_sums = BTreeMap::<i64, f64>::new();
    for (&v, &cid) in values.iter().zip(cluster_ids.iter()) {
        *cluster_sums.entry(cid).or_insert(0.0) += v - mu;
    }
    let g = cluster_sums.len();
    if g < 2 {
        return None;
    }
    let sum_sq: f64 = cluster_sums.values().map(|s| s * s).sum();
    let nf = n as f64;
    let gf = g as f64;
    let var_mean = (gf / (gf - 1.0)) * sum_sq / (nf * nf);
    if !var_mean.is_finite() || var_mean < 0.0 {
        return None;
    }
    Some((var_mean.sqrt(), g))
}

/// Cluster-robust t-statistic for `H0: mean == 0`.
pub fn date_clustered_t_stat(values: &[f64], cluster_ids: &[i64]) -> Option<f64> {
    let mu = mean(values)?;
    let (se, _) = date_clustered_se(values, cluster_ids)?;
    if is_effectively_zero(se, max_abs(values)) {
        return None;
    }
    let t = mu / se;
    t.is_finite().then_some(t)
}

/// Conservative cluster-robust inference taking `max(entry_date_SE, exit_date_SE)`.
///
/// Returns `None` if either `entry_clusters` or `exit_clusters` contains fewer than 2 distinct clusters.
pub fn conservative_date_clustered_t_stat(
    values: &[f64],
    entry_clusters: &[i64],
    exit_clusters: &[i64],
) -> Option<ConservativeClusterInference> {
    if values.len() != entry_clusters.len() || values.len() != exit_clusters.len() {
        return None;
    }
    let mu = mean(values)?;
    let entry_unique: BTreeSet<i64> = entry_clusters.iter().copied().collect();
    let exit_unique: BTreeSet<i64> = exit_clusters.iter().copied().collect();
    if entry_unique.len() < 2 || exit_unique.len() < 2 {
        return None;
    }

    let (entry_se, entry_cluster_count) = date_clustered_se(values, entry_clusters)?;
    let (exit_se, exit_cluster_count) = date_clustered_se(values, exit_clusters)?;
    let conservative_se = entry_se.max(exit_se);
    let conservative_t_stat = if is_effectively_zero(conservative_se, max_abs(values)) {
        None
    } else {
        let t = mu / conservative_se;
        t.is_finite().then_some(t)
    };

    Some(ConservativeClusterInference {
        entry_cluster_count,
        exit_cluster_count,
        entry_clustered_se: Some(entry_se),
        exit_clustered_se: Some(exit_se),
        conservative_se: Some(conservative_se),
        conservative_t_stat,
    })
}

/// Newey-West HAC standard error of the sample mean using a Bartlett kernel.
///
/// At `max_lag == 0`, equals `std_pop / sqrt(T)`. Returns `None` if fewer than 2 observations,
/// any non-finite value, or if the estimated long-run variance is negative.
pub fn newey_west_se(series: &[f64], max_lag: usize) -> Option<f64> {
    let t = series.len();
    if t < 2 || !all_finite(series) {
        return None;
    }
    let mu = series.iter().sum::<f64>() / t as f64;
    let tf = t as f64;
    let gamma_0 = series.iter().map(|x| (x - mu).powi(2)).sum::<f64>() / tf;
    let lags = max_lag.min(t - 1);
    let mut omega = gamma_0;
    for l in 1..=lags {
        let weight = 1.0 - (l as f64) / ((lags + 1) as f64);
        let mut cov = 0.0;
        for i in l..t {
            cov += (series[i] - mu) * (series[i - l] - mu);
        }
        omega += 2.0 * weight * (cov / tf);
    }
    if !omega.is_finite() || omega < 0.0 {
        return None;
    }
    let se = (omega / tf).sqrt();
    se.is_finite().then_some(se)
}

/// Probabilistic Sharpe Ratio (Bailey & López de Prado, 2012).
///
/// Uses raw kurtosis (`raw_kurtosis = 3.0` for Gaussian, i.e. `excess_kurtosis + 3.0`) and
/// enforces Pearson's inequality `raw_kurtosis >= 1.0 + skewness^2`.
pub fn probabilistic_sharpe_ratio(
    sr: f64,
    sr_benchmark: f64,
    n_eff: usize,
    skewness: f64,
    raw_kurtosis: f64,
) -> Option<f64> {
    if n_eff < 2
        || !sr.is_finite()
        || !sr_benchmark.is_finite()
        || !skewness.is_finite()
        || !raw_kurtosis.is_finite()
    {
        return None;
    }
    // Pearson's inequality guarantees variance_factor >= 0 for all valid distributions.
    if raw_kurtosis < 1.0 + skewness * skewness - 1e-12 {
        return None;
    }
    let variance_factor = 1.0 - skewness * sr + ((raw_kurtosis - 1.0) / 4.0) * sr * sr;
    if !variance_factor.is_finite() || variance_factor <= 0.0 {
        return None;
    }
    let denom = (variance_factor / (n_eff as f64 - 1.0)).sqrt();
    if !denom.is_finite() || denom <= 0.0 {
        return None;
    }
    let z = (sr - sr_benchmark) / denom;
    let norm = Normal::new(0.0, 1.0).ok()?;
    let psr = norm.cdf(z);
    psr.is_finite().then_some(psr)
}

/// Deflated Sharpe Ratio (Bailey & López de Prado, 2014).
///
/// When `n_trials >= 2`, `sr_variance_across_trials` must be explicitly provided (`Some(v)` with
/// `v >= 0.0`); otherwise returns `None` rather than inventing a cross-trial variance.
pub fn deflated_sharpe_ratio(
    sr: f64,
    n_eff: usize,
    skewness: f64,
    raw_kurtosis: f64,
    n_trials: usize,
    sr_variance_across_trials: Option<f64>,
) -> Option<f64> {
    if n_trials == 0 {
        return None;
    }
    if n_trials == 1 {
        return probabilistic_sharpe_ratio(sr, 0.0, n_eff, skewness, raw_kurtosis);
    }
    let sr_var = sr_variance_across_trials?;
    if !sr_var.is_finite() || sr_var < 0.0 {
        return None;
    }
    const EULER_GAMMA: f64 = 0.5772156649015329;
    let norm = Normal::new(0.0, 1.0).ok()?;
    let m = n_trials as f64;
    let z1 = norm.inverse_cdf(1.0 - 1.0 / m);
    let z2 = norm.inverse_cdf(1.0 - 1.0 / (m * std::f64::consts::E));
    let sr_benchmark = sr_var.sqrt() * ((1.0 - EULER_GAMMA) * z1 + EULER_GAMMA * z2);
    probabilistic_sharpe_ratio(sr, sr_benchmark, n_eff, skewness, raw_kurtosis)
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn moments_quantiles_and_tail_metrics_exact_cases() {
        let data = [-2.0, -0.5, 0.0, 0.2, 0.4, 0.6, 0.8, 1.0, 1.2, 1.5];
        let dist = compute_return_distribution(&data).unwrap();
        assert_eq!(dist.n, 10);
        assert_relative_eq!(dist.win_rate, 0.7, epsilon = 1e-12);
        assert_relative_eq!(dist.mean, 0.32, epsilon = 1e-12);
        assert_relative_eq!(dist.median, 0.5, epsilon = 1e-12);
        assert_eq!(dist.losses_beyond_min_capital_n, 1);
        assert!(dist.skewness.unwrap() < 0.0);
        assert!(dist.cvar_95 >= dist.var_95);
        assert!(dist.cvar_99 >= dist.var_99);
        assert_relative_eq!(dist.worst_trade, -2.0, epsilon = 1e-12);
        assert_relative_eq!(dist.best_trade, 1.5, epsilon = 1e-12);
        assert!(dist.gain_to_pain.unwrap() > 0.0);
        assert!(dist.tail_ratio.unwrap() > 0.0);

        // Golden VaR/CVaR check on [-10, -5, 0, 5, 10]:
        // q_0.25 = -5.0 => VaR_75 = +5.0; tail <= -5.0 is {-10, -5} => CVaR_75 = +7.5.
        let sym = [-10.0, -5.0, 0.0, 5.0, 10.0];
        assert_relative_eq!(empirical_var(&sym, 0.75).unwrap(), 5.0, epsilon = 1e-12);
        assert_relative_eq!(empirical_cvar(&sym, 0.75).unwrap(), 7.5, epsilon = 1e-12);
    }

    #[test]
    fn empirical_cvar_handles_tied_left_tail_without_ulp_underflow() {
        let mut vals = vec![-0.0613; 12];
        vals.extend((0..24).map(|i| 0.10 + (i as f64) * 0.0075));
        let dist = compute_return_distribution(&vals).expect("tied left tail must succeed");
        assert!((dist.cvar_95 - 0.0613).abs() < 1e-12);
        assert!(dist.cvar_95 + 1e-12 >= dist.var_95);
    }

    #[test]
    fn rejects_empty_nan_constant_floats_and_non_loss_tail_ratio() {
        assert!(compute_return_distribution(&[]).is_none());
        assert!(compute_return_distribution(&[0.1, f64::NAN]).is_none());
        assert!(compute_return_distribution(&[0.1, f64::INFINITY]).is_none());

        let single = compute_return_distribution(&[0.05]).unwrap();
        assert!(single.std.is_none());
        assert!(single.skewness.is_none());
        assert!(single.excess_kurtosis.is_none());
        assert!(single.per_trade_sharpe.is_none());
        assert!(single.naive_t_stat.is_none());

        // [0.1, 0.1, 0.1] suffers binary-float rounding residual in (x - mu)^2
        let flat3 = compute_return_distribution(&[0.1, 0.1, 0.1]).unwrap();
        assert!(flat3.skewness.is_none());
        assert!(flat3.per_trade_sharpe.is_none());
        assert!(flat3.naive_t_stat.is_none());
        assert!(flat3.tail_ratio.is_none());

        let flat5 = compute_return_distribution(&[0.1, 0.1, 0.1, 0.1, 0.1]).unwrap();
        assert!(flat5.skewness.is_none());
        assert!(flat5.excess_kurtosis.is_none());
        assert!(flat5.per_trade_sharpe.is_none());
        assert!(flat5.per_trade_sortino.is_none());
        assert!(flat5.gain_to_pain.is_none());
        assert!(flat5.tail_ratio.is_none());

        // All-positive distribution has p5 > 0 -> tail_ratio must be None
        assert!(tail_ratio(&[0.01, 0.02, 0.03, 0.04, 0.05]).is_none());
        assert!(tail_ratio(&[0.0, 0.01, 0.02, 0.03]).is_none());
    }

    #[test]
    fn date_clustered_se_matches_iid_when_singleton_and_rejects_single_cluster() {
        let vals = [1.0, 1.0, 1.0, 1.0, 3.0, 3.0, 3.0, 3.0];
        let unique_clusters: Vec<i64> = (0..vals.len() as i64).collect();
        let (se_singleton, g_single) = date_clustered_se(&vals, &unique_clusters).unwrap();
        let se_iid = sample_std(&vals).unwrap() / (vals.len() as f64).sqrt();
        assert_eq!(g_single, vals.len());
        assert_relative_eq!(se_singleton, se_iid, epsilon = 1e-12);

        let two_clusters = [1, 1, 1, 1, 2, 2, 2, 2];
        let (se_clustered, g_two) = date_clustered_se(&vals, &two_clusters).unwrap();
        assert_eq!(g_two, 2);
        assert!(se_clustered > se_singleton * 2.0);

        let cons =
            conservative_date_clustered_t_stat(&vals, &unique_clusters, &two_clusters).unwrap();
        assert_relative_eq!(cons.conservative_se.unwrap(), se_clustered, epsilon = 1e-12);
        assert!(
            cons.conservative_t_stat.unwrap()
                < date_clustered_t_stat(&vals, &unique_clusters).unwrap()
        );

        // Single cluster in either axis must return None (cannot bound SE conservatively)
        let one_cluster = [7; 8];
        assert!(date_clustered_se(&vals, &one_cluster).is_none());
        assert!(conservative_date_clustered_t_stat(&vals, &one_cluster, &two_clusters).is_none());
        assert!(conservative_date_clustered_t_stat(&vals, &two_clusters, &one_cluster).is_none());

        // Constant series returns None for clustered t-stat
        assert!(date_clustered_t_stat(&[0.1, 0.1, 0.1, 0.1], &[1, 1, 2, 2]).is_none());
    }

    #[test]
    fn newey_west_se_lag0_exact_golden_mle_se() {
        let ar_pos = [1.0, 1.1, 1.2, 1.1, 0.9, -0.8, -1.0, -1.1, -0.9, -0.5];
        let n = ar_pos.len() as f64;
        let mu = ar_pos.iter().sum::<f64>() / n;
        let pop_var = ar_pos.iter().map(|x| (x - mu).powi(2)).sum::<f64>() / n;
        let expected_se0 = (pop_var / n).sqrt();

        let se0 = newey_west_se(&ar_pos, 0).unwrap();
        assert_relative_eq!(se0, expected_se0, epsilon = 1e-12);

        let se3 = newey_west_se(&ar_pos, 3).unwrap();
        assert!(se3 > se0);
        assert!(newey_west_se(&[1.0], 2).is_none());
    }

    #[test]
    fn psr_and_dsr_golden_values_and_pearson_bound() {
        // Golden Gaussian PSR: sr = 0.2, bench = 0.0, n = 101 => z = 0.2 / sqrt((1 + 0.02)/100)
        let psr_norm = probabilistic_sharpe_ratio(0.2, 0.0, 101, 0.0, 3.0).unwrap();
        let expected_z = 0.2 / (1.02_f64 / 100.0).sqrt();
        let expected_psr = Normal::new(0.0, 1.0).unwrap().cdf(expected_z);
        assert_relative_eq!(psr_norm, expected_psr, epsilon = 1e-12);

        // Negative skewness and fat tails lower PSR for positive SR
        let psr_fat = probabilistic_sharpe_ratio(0.2, 0.0, 101, -1.5, 9.0).unwrap();
        assert!(psr_fat < psr_norm);

        // Pearson's inequality violation (e.g. passing excess kurtosis 0.0 instead of raw 3.0 with skew 2.0)
        assert!(probabilistic_sharpe_ratio(0.2, 0.0, 100, 2.0, 3.0).is_none());
        assert!(probabilistic_sharpe_ratio(0.2, 0.0, 100, 0.0, 0.5).is_none());

        // Golden DSR: n_trials = 1 equals PSR vs 0
        let dsr1 = deflated_sharpe_ratio(0.2, 101, 0.0, 3.0, 1, None).unwrap();
        assert_relative_eq!(dsr1, psr_norm, epsilon = 1e-12);

        // Multiple trials require explicit sr variance
        assert!(deflated_sharpe_ratio(0.2, 101, 0.0, 3.0, 10, None).is_none());

        const GAMMA: f64 = 0.5772156649015329;
        let norm = Normal::new(0.0, 1.0).unwrap();
        let sr_var = 0.02_f64;
        let bench = sr_var.sqrt()
            * ((1.0 - GAMMA) * norm.inverse_cdf(1.0 - 1.0 / 10.0)
                + GAMMA * norm.inverse_cdf(1.0 - 1.0 / (10.0 * std::f64::consts::E)));
        let expected_dsr10 = probabilistic_sharpe_ratio(0.2, bench, 101, 0.0, 3.0).unwrap();
        let dsr10 = deflated_sharpe_ratio(0.2, 101, 0.0, 3.0, 10, Some(sr_var)).unwrap();
        assert_relative_eq!(dsr10, expected_dsr10, epsilon = 1e-12);
        assert!(dsr10 < psr_norm);
        assert!(probabilistic_sharpe_ratio(0.2, 0.0, 1, 0.0, 3.0).is_none());
    }

    #[test]
    fn win_loss_partitions_and_gain_to_pain_identity() {
        let data = [-0.40, -0.10, -0.10, 0.0, 0.20, 0.40, 0.60];
        let dist = compute_return_distribution(&data).unwrap();
        assert_eq!(dist.win_n, 3);
        assert_eq!(dist.loss_n, 3);
        assert_eq!(dist.flat_n, 1);
        assert_eq!(dist.win_n + dist.loss_n + dist.flat_n, dist.n);
        assert_relative_eq!(dist.win_rate, 3.0 / 7.0, epsilon = 1e-12);
        assert_relative_eq!(dist.loss_rate, 3.0 / 7.0, epsilon = 1e-12);
        assert_relative_eq!(dist.mean_win.unwrap(), 0.40, epsilon = 1e-12);
        assert_relative_eq!(dist.mean_loss.unwrap(), -0.20, epsilon = 1e-12);
        assert_relative_eq!(dist.median_win.unwrap(), 0.40, epsilon = 1e-12);
        assert_relative_eq!(dist.median_loss.unwrap(), -0.10, epsilon = 1e-12);
        assert_relative_eq!(dist.payoff_ratio.unwrap(), 2.0, epsilon = 1e-12);

        let identity = (dist.win_n as f64 * dist.mean_win.unwrap())
            / (dist.loss_n as f64 * dist.mean_loss.unwrap().abs());
        assert_relative_eq!(dist.gain_to_pain.unwrap(), identity, epsilon = 1e-12);

        // All-win edge case
        let all_win = compute_return_distribution(&[0.05, 0.15, 0.25]).unwrap();
        assert_eq!(all_win.win_n, 3);
        assert_eq!(all_win.loss_n, 0);
        assert_eq!(all_win.flat_n, 0);
        assert_relative_eq!(all_win.win_rate, 1.0, epsilon = 1e-12);
        assert_relative_eq!(all_win.loss_rate, 0.0, epsilon = 1e-12);
        assert_relative_eq!(all_win.mean_win.unwrap(), 0.15, epsilon = 1e-12);
        assert!(all_win.mean_loss.is_none());
        assert!(all_win.median_loss.is_none());
        assert!(all_win.payoff_ratio.is_none());
        assert!(all_win.gain_to_pain.is_none());

        // All-loss edge case
        let all_loss = compute_return_distribution(&[-0.30, -0.10]).unwrap();
        assert_eq!(all_loss.win_n, 0);
        assert_eq!(all_loss.loss_n, 2);
        assert_eq!(all_loss.flat_n, 0);
        assert!(all_loss.mean_win.is_none());
        assert!(all_loss.median_win.is_none());
        assert_relative_eq!(all_loss.mean_loss.unwrap(), -0.20, epsilon = 1e-12);
        assert_relative_eq!(all_loss.median_loss.unwrap(), -0.20, epsilon = 1e-12);
        assert!(all_loss.payoff_ratio.is_none());

        // All-flat edge case
        let all_flat = compute_return_distribution(&[0.0, 0.0, 0.0]).unwrap();
        assert_eq!(all_flat.win_n, 0);
        assert_eq!(all_flat.loss_n, 0);
        assert_eq!(all_flat.flat_n, 3);
        assert_relative_eq!(all_flat.win_rate, 0.0, epsilon = 1e-12);
        assert_relative_eq!(all_flat.loss_rate, 0.0, epsilon = 1e-12);
        assert!(all_flat.mean_win.is_none());
        assert!(all_flat.mean_loss.is_none());
        assert!(all_flat.payoff_ratio.is_none());
    }

    #[test]
    fn mechanism_distribution_thresholds_and_validation() {
        let iv_changes = [-0.08, -0.02, 0.0, 0.04, 0.06, 0.14];
        let m0 = compute_mechanism_distribution(&iv_changes, 0.0).unwrap();
        assert_eq!(m0.n, 6);
        assert_eq!(m0.above_n, 3);
        assert_eq!(m0.below_n, 2);
        assert_eq!(m0.equal_n, 1);
        assert_relative_eq!(m0.pct_above, 0.5, epsilon = 1e-12);
        assert_relative_eq!(m0.pct_below, 2.0 / 6.0, epsilon = 1e-12);
        assert_relative_eq!(m0.mean_above.unwrap(), 0.08, epsilon = 1e-12);
        assert_relative_eq!(m0.mean_below.unwrap(), -0.05, epsilon = 1e-12);
        assert_relative_eq!(m0.median_above.unwrap(), 0.06, epsilon = 1e-12);
        assert_relative_eq!(m0.median_below.unwrap(), -0.05, epsilon = 1e-12);
        assert_relative_eq!(m0.min, -0.08, epsilon = 1e-12);
        assert_relative_eq!(m0.max, 0.14, epsilon = 1e-12);
        assert!(m0.std.is_some());
        assert!(m0.skewness.is_some());
        assert!(m0.excess_kurtosis.is_some());

        let ratios = [0.4, 0.8, 1.0, 1.2, 1.6];
        let m1 = compute_mechanism_distribution(&ratios, 1.0).unwrap();
        assert_eq!(m1.above_n, 2);
        assert_eq!(m1.below_n, 2);
        assert_eq!(m1.equal_n, 1);
        assert_relative_eq!(m1.mean_above.unwrap(), 1.4, epsilon = 1e-12);
        assert_relative_eq!(m1.mean_below.unwrap(), 0.6, epsilon = 1e-12);

        // Rejects empty, non-finite values, and non-finite threshold
        assert!(compute_mechanism_distribution(&[], 0.0).is_none());
        assert!(compute_mechanism_distribution(&[0.1, f64::NAN], 0.0).is_none());
        assert!(compute_mechanism_distribution(&[0.1, 0.2], f64::INFINITY).is_none());
    }

    #[test]
    fn evaluate_hypothesis_mechanism_above_below_and_validation() {
        let entry_dates = [
            NaiveDate::from_ymd_opt(2025, 1, 2).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 3).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 6).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 7).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 8).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 9).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 10).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 13).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 14).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 15).unwrap(),
        ];
        let exit_dates = [
            NaiveDate::from_ymd_opt(2025, 1, 9).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 10).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 13).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 14).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 15).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 16).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 21).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 22).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 23).unwrap(),
        ];
        let mech = [-0.05, 0.0, 0.03, 0.07, -0.02, 0.10, 0.01, -0.01, 0.02, 0.04];
        let rets = [
            -0.45, -0.05, 0.08, 0.12, -0.08, 0.40, 0.02, -0.03, 0.04, 0.06,
        ];

        // expect_above = true: strict v > 0.0 fires (6 obs); equal/below go to failed (4 obs)
        let eval_up = evaluate_hypothesis_mechanism(
            &mech,
            &rets,
            &entry_dates,
            &exit_dates,
            0.0,
            true,
            1,
            None,
        )
        .unwrap();
        assert_eq!(eval_up.fired_n, 6);
        assert_eq!(eval_up.failed_n, 4);
        assert_relative_eq!(eval_up.fired_rate, 0.6, epsilon = 1e-12);
        assert_relative_eq!(
            eval_up.payoff_when_fired.as_ref().unwrap().mean,
            (0.08 + 0.12 + 0.40 + 0.02 + 0.04 + 0.06) / 6.0,
            epsilon = 1e-12
        );
        assert_relative_eq!(
            eval_up.payoff_when_failed.as_ref().unwrap().mean,
            (-0.45 - 0.05 - 0.08 - 0.03) / 4.0,
            epsilon = 1e-12
        );
        assert!(eval_up.inference.date_clustered_t_stat.is_some());
        assert!(eval_up.inference.psr_vs_zero.is_some());

        // expect_above = false: strict v < 0.0 fires (3 obs); equal/above go to failed (7 obs)
        let eval_dn = evaluate_hypothesis_mechanism(
            &mech,
            &rets,
            &entry_dates,
            &exit_dates,
            0.0,
            false,
            2,
            Some(0.04),
        )
        .unwrap();
        assert_eq!(eval_dn.fired_n, 3);
        assert_eq!(eval_dn.failed_n, 7);
        assert_relative_eq!(eval_dn.fired_rate, 0.3, epsilon = 1e-12);
        assert_relative_eq!(
            eval_dn.payoff_when_fired.as_ref().unwrap().mean,
            (-0.45 - 0.08 - 0.03) / 3.0,
            epsilon = 1e-12
        );
        assert!(eval_dn.inference.dsr.is_some());

        // Validation errors
        assert!(evaluate_hypothesis_mechanism(&[], &[], &[], &[], 0.0, true, 1, None).is_err());
        assert!(evaluate_hypothesis_mechanism(
            &mech[..5],
            &rets,
            &entry_dates,
            &exit_dates,
            0.0,
            true,
            1,
            None
        )
        .is_err());
        assert!(evaluate_hypothesis_mechanism(
            &mech,
            &rets,
            &entry_dates,
            &exit_dates,
            f64::NAN,
            true,
            1,
            None
        )
        .is_err());
        let mut bad_mech = mech;
        bad_mech[0] = f64::INFINITY;
        assert!(evaluate_hypothesis_mechanism(
            &bad_mech,
            &rets,
            &entry_dates,
            &exit_dates,
            0.0,
            true,
            1,
            None
        )
        .is_err());
        assert!(evaluate_hypothesis_mechanism(
            &mech,
            &rets,
            &entry_dates,
            &exit_dates,
            0.0,
            true,
            0,
            None
        )
        .is_err());
        assert!(evaluate_hypothesis_mechanism(
            &mech,
            &rets,
            &entry_dates,
            &exit_dates,
            0.0,
            true,
            2,
            Some(-0.01)
        )
        .is_err());

        // Inverted exit_date < entry_date rejected
        let mut bad_exits = exit_dates;
        bad_exits[0] = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        assert!(evaluate_hypothesis_mechanism(
            &mech,
            &rets,
            &entry_dates,
            &bad_exits,
            0.0,
            true,
            1,
            None
        )
        .is_err());

        // One-sided splits: all fired -> payoff_when_failed is None; none fired -> payoff_when_fired is None
        let all_fired = evaluate_hypothesis_mechanism(
            &mech,
            &rets,
            &entry_dates,
            &exit_dates,
            -1.0,
            true,
            1,
            None,
        )
        .unwrap();
        assert_eq!(all_fired.fired_n, 10);
        assert_eq!(all_fired.failed_n, 0);
        assert!(all_fired.payoff_when_fired.is_some());
        assert!(all_fired.payoff_when_failed.is_none());

        let none_fired = evaluate_hypothesis_mechanism(
            &mech,
            &rets,
            &entry_dates,
            &exit_dates,
            1.0,
            true,
            1,
            None,
        )
        .unwrap();
        assert_eq!(none_fired.fired_n, 0);
        assert_eq!(none_fired.failed_n, 10);
        assert!(none_fired.payoff_when_fired.is_none());
        assert!(none_fired.payoff_when_failed.is_some());

        // Negative zero (-0.0) classifies as flat / equal to 0.0 (never a loss or fired)
        let neg_zero_dist = compute_return_distribution(&[-0.0, 0.0, 0.10]).unwrap();
        assert_eq!(neg_zero_dist.flat_n, 2);
        assert_eq!(neg_zero_dist.loss_n, 0);
        assert_eq!(neg_zero_dist.win_n, 1);
        let neg_zero_mech = compute_mechanism_distribution(&[-0.0, 0.0, 0.05], 0.0).unwrap();
        assert_eq!(neg_zero_mech.equal_n, 2);
        assert_eq!(neg_zero_mech.below_n, 0);
        assert_eq!(neg_zero_mech.above_n, 1);
    }

    #[test]
    fn compute_date_clustered_inference_validates_dates_and_matches_hypothesis() {
        let entry_dates = [
            NaiveDate::from_ymd_opt(2025, 1, 2).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 3).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 6).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 7).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 8).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 9).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 10).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 13).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 14).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 15).unwrap(),
        ];
        let exit_dates = [
            NaiveDate::from_ymd_opt(2025, 1, 9).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 10).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 13).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 14).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 15).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 16).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 21).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 22).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 23).unwrap(),
        ];
        let rets = [
            -0.45, -0.05, 0.08, 0.12, -0.08, 0.40, 0.02, -0.03, 0.04, 0.06,
        ];
        let inf = compute_date_clustered_inference(&rets, &entry_dates, &exit_dates, 2, Some(0.04))
            .unwrap();
        assert_eq!(inf.entry_cluster_count, 10);
        assert_eq!(inf.exit_cluster_count, 10);
        assert!(inf.date_clustered_t_stat.is_some());
        assert!(inf.psr_vs_zero.is_some());
        assert!(inf.dsr.is_some());

        // Rejects empty, mismatched lengths, non-finite, exit < entry, trial_count == 0
        assert!(compute_date_clustered_inference(&[], &[], &[], 1, None).is_err());
        assert!(
            compute_date_clustered_inference(&rets[..9], &entry_dates, &exit_dates, 1, None)
                .is_err()
        );
        let mut bad_ret = rets;
        bad_ret[0] = f64::NAN;
        assert!(
            compute_date_clustered_inference(&bad_ret, &entry_dates, &exit_dates, 1, None).is_err()
        );
        let mut bad_exits = exit_dates;
        bad_exits[3] = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        assert!(
            compute_date_clustered_inference(&rets, &entry_dates, &bad_exits, 1, None).is_err()
        );
        assert!(
            compute_date_clustered_inference(&rets, &entry_dates, &exit_dates, 0, None).is_err()
        );
    }
}
