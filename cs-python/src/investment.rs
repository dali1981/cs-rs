//! PyO3 bindings for pure investment-process distribution, hypothesis, and cost-stress kernels.
//!
//! All math delegates directly to `cs-analytics::investment::return_distribution` and
//! `cs-backtest::investment::pure_signal` with zero duplicated formulas.

use chrono::NaiveDate;
use cs_backtest::investment::{
    compute_cost_stress_report, cross_trial_sr_variance, CostStressRungSummary, UnitCostInput,
};
use cs_domain::investment::CostStressSpec;
use cs_investment_math::{
    compute_date_clustered_inference, compute_mechanism_distribution, compute_return_distribution,
    evaluate_hypothesis_mechanism, DateClusteredInferenceSummary, HypothesisEvaluationSummary,
    MechanismDistributionSummary, QuantileSummary, ReturnDistributionSummary,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

fn parse_iso_dates(dates: &[String], field: &str) -> PyResult<Vec<NaiveDate>> {
    dates
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let trimmed = s.trim();
            if let Ok(d) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
                return Ok(d);
            }
            chrono::DateTime::parse_from_rfc3339(trimmed)
                .map(|dt| dt.with_timezone(&cs_domain::datetime::EASTERN).date_naive())
                .map_err(|e| {
                    PyValueError::new_err(format!(
                        "invalid {field}[{i}]='{s}' (expected YYYY-MM-DD or RFC3339): {e}"
                    ))
                })
        })
        .collect()
}

fn format_half_spread_pct_label(hs: f64) -> String {
    let pct = format!("{:.6}", hs * 100.0);
    let trimmed = pct.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn f64_to_decimal(v: f64, field: &str) -> PyResult<Decimal> {
    if !v.is_finite() {
        return Err(PyValueError::new_err(format!(
            "{field} must be finite, got {v}"
        )));
    }
    Decimal::try_from(v)
        .map_err(|e| PyValueError::new_err(format!("cannot convert {field}={v} to Decimal: {e}")))
}

fn opt_f64_to_decimal(v: Option<f64>, field: &str) -> PyResult<Option<Decimal>> {
    v.map(|x| f64_to_decimal(x, field)).transpose()
}

/// Standard empirical quantile summary (`p1`..`p99`).
#[pyclass]
#[derive(Clone)]
pub struct PyQuantileSummary {
    #[pyo3(get)]
    pub p1: f64,
    #[pyo3(get)]
    pub p5: f64,
    #[pyo3(get)]
    pub p10: f64,
    #[pyo3(get)]
    pub p25: f64,
    #[pyo3(get)]
    pub p50: f64,
    #[pyo3(get)]
    pub p75: f64,
    #[pyo3(get)]
    pub p90: f64,
    #[pyo3(get)]
    pub p95: f64,
    #[pyo3(get)]
    pub p99: f64,
}

impl From<QuantileSummary> for PyQuantileSummary {
    fn from(q: QuantileSummary) -> Self {
        Self {
            p1: q.p1,
            p5: q.p5,
            p10: q.p10,
            p25: q.p25,
            p50: q.p50,
            p75: q.p75,
            p90: q.p90,
            p95: q.p95,
            p99: q.p99,
        }
    }
}

#[pymethods]
impl PyQuantileSummary {
    pub fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new_bound(py);
        d.set_item("p1", self.p1)?;
        d.set_item("p5", self.p5)?;
        d.set_item("p10", self.p10)?;
        d.set_item("p25", self.p25)?;
        d.set_item("p50", self.p50)?;
        d.set_item("p75", self.p75)?;
        d.set_item("p90", self.p90)?;
        d.set_item("p95", self.p95)?;
        d.set_item("p99", self.p99)?;
        Ok(d)
    }

    fn __repr__(&self) -> String {
        format!(
            "PyQuantileSummary(p5={:.4}, p25={:.4}, p50={:.4}, p75={:.4}, p95={:.4})",
            self.p5, self.p25, self.p50, self.p75, self.p95
        )
    }
}

/// Complete empirical return distribution summary with explicit win/loss breakdown.
#[pyclass]
#[derive(Clone)]
pub struct PyReturnDistribution {
    #[pyo3(get)]
    pub n: usize,
    #[pyo3(get)]
    pub win_n: usize,
    #[pyo3(get)]
    pub loss_n: usize,
    #[pyo3(get)]
    pub flat_n: usize,
    #[pyo3(get)]
    pub win_rate: f64,
    #[pyo3(get)]
    pub loss_rate: f64,
    #[pyo3(get)]
    pub mean: f64,
    #[pyo3(get)]
    pub median: f64,
    #[pyo3(get)]
    pub mean_win: Option<f64>,
    #[pyo3(get)]
    pub mean_loss: Option<f64>,
    #[pyo3(get)]
    pub median_win: Option<f64>,
    #[pyo3(get)]
    pub median_loss: Option<f64>,
    #[pyo3(get)]
    pub payoff_ratio: Option<f64>,
    #[pyo3(get)]
    pub trimmed_mean_5pct: f64,
    #[pyo3(get)]
    pub std: Option<f64>,
    #[pyo3(get)]
    pub mad: f64,
    #[pyo3(get)]
    pub downside_dev: Option<f64>,
    #[pyo3(get)]
    pub skewness: Option<f64>,
    #[pyo3(get)]
    pub excess_kurtosis: Option<f64>,
    #[pyo3(get)]
    pub quantiles: PyQuantileSummary,
    #[pyo3(get)]
    pub var_95: f64,
    #[pyo3(get)]
    pub cvar_95: f64,
    #[pyo3(get)]
    pub var_99: f64,
    #[pyo3(get)]
    pub cvar_99: f64,
    #[pyo3(get)]
    pub worst_trade: f64,
    #[pyo3(get)]
    pub best_trade: f64,
    #[pyo3(get)]
    pub gain_to_pain: Option<f64>,
    #[pyo3(get)]
    pub tail_ratio: Option<f64>,
    #[pyo3(get)]
    pub losses_beyond_min_capital_n: usize,
    #[pyo3(get)]
    pub per_trade_sharpe: Option<f64>,
    #[pyo3(get)]
    pub per_trade_sortino: Option<f64>,
    #[pyo3(get)]
    pub naive_t_stat: Option<f64>,
}

impl From<ReturnDistributionSummary> for PyReturnDistribution {
    fn from(s: ReturnDistributionSummary) -> Self {
        Self {
            n: s.n,
            win_n: s.win_n,
            loss_n: s.loss_n,
            flat_n: s.flat_n,
            win_rate: s.win_rate,
            loss_rate: s.loss_rate,
            mean: s.mean,
            median: s.median,
            mean_win: s.mean_win,
            mean_loss: s.mean_loss,
            median_win: s.median_win,
            median_loss: s.median_loss,
            payoff_ratio: s.payoff_ratio,
            trimmed_mean_5pct: s.trimmed_mean_5pct,
            std: s.std,
            mad: s.mad,
            downside_dev: s.downside_dev,
            skewness: s.skewness,
            excess_kurtosis: s.excess_kurtosis,
            quantiles: PyQuantileSummary::from(s.quantiles),
            var_95: s.var_95,
            cvar_95: s.cvar_95,
            var_99: s.var_99,
            cvar_99: s.cvar_99,
            worst_trade: s.worst_trade,
            best_trade: s.best_trade,
            gain_to_pain: s.gain_to_pain,
            tail_ratio: s.tail_ratio,
            losses_beyond_min_capital_n: s.losses_beyond_min_capital_n,
            per_trade_sharpe: s.per_trade_sharpe,
            per_trade_sortino: s.per_trade_sortino,
            naive_t_stat: s.naive_t_stat,
        }
    }
}

#[pymethods]
impl PyReturnDistribution {
    pub fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new_bound(py);
        d.set_item("n", self.n)?;
        d.set_item("win_n", self.win_n)?;
        d.set_item("loss_n", self.loss_n)?;
        d.set_item("flat_n", self.flat_n)?;
        d.set_item("win_rate", self.win_rate)?;
        d.set_item("loss_rate", self.loss_rate)?;
        d.set_item("mean", self.mean)?;
        d.set_item("median", self.median)?;
        d.set_item("mean_win", self.mean_win)?;
        d.set_item("mean_loss", self.mean_loss)?;
        d.set_item("median_win", self.median_win)?;
        d.set_item("median_loss", self.median_loss)?;
        d.set_item("payoff_ratio", self.payoff_ratio)?;
        d.set_item("trimmed_mean_5pct", self.trimmed_mean_5pct)?;
        d.set_item("std", self.std)?;
        d.set_item("mad", self.mad)?;
        d.set_item("downside_dev", self.downside_dev)?;
        d.set_item("skewness", self.skewness)?;
        d.set_item("excess_kurtosis", self.excess_kurtosis)?;
        d.set_item("quantiles", self.quantiles.to_dict(py)?)?;
        d.set_item("var_95", self.var_95)?;
        d.set_item("cvar_95", self.cvar_95)?;
        d.set_item("var_99", self.var_99)?;
        d.set_item("cvar_99", self.cvar_99)?;
        d.set_item("worst_trade", self.worst_trade)?;
        d.set_item("best_trade", self.best_trade)?;
        d.set_item("gain_to_pain", self.gain_to_pain)?;
        d.set_item("tail_ratio", self.tail_ratio)?;
        d.set_item(
            "losses_beyond_min_capital_n",
            self.losses_beyond_min_capital_n,
        )?;
        d.set_item("per_trade_sharpe", self.per_trade_sharpe)?;
        d.set_item("per_trade_sortino", self.per_trade_sortino)?;
        d.set_item("naive_t_stat", self.naive_t_stat)?;
        Ok(d)
    }

    fn __repr__(&self) -> String {
        format!(
            "PyReturnDistribution(n={}, mean={:.4}, median={:.4}, win_rate={:.3}, payoff_ratio={:?})",
            self.n, self.mean, self.median, self.win_rate, self.payoff_ratio
        )
    }
}

/// Empirical distribution of an underlying market mechanism metric relative to a threshold.
#[pyclass]
#[derive(Clone)]
pub struct PyMechanismDistribution {
    #[pyo3(get)]
    pub n: usize,
    #[pyo3(get)]
    pub threshold: f64,
    #[pyo3(get)]
    pub above_n: usize,
    #[pyo3(get)]
    pub below_n: usize,
    #[pyo3(get)]
    pub equal_n: usize,
    #[pyo3(get)]
    pub pct_above: f64,
    #[pyo3(get)]
    pub pct_below: f64,
    #[pyo3(get)]
    pub mean: f64,
    #[pyo3(get)]
    pub median: f64,
    #[pyo3(get)]
    pub mean_above: Option<f64>,
    #[pyo3(get)]
    pub mean_below: Option<f64>,
    #[pyo3(get)]
    pub median_above: Option<f64>,
    #[pyo3(get)]
    pub median_below: Option<f64>,
    #[pyo3(get)]
    pub std: Option<f64>,
    #[pyo3(get)]
    pub mad: f64,
    #[pyo3(get)]
    pub skewness: Option<f64>,
    #[pyo3(get)]
    pub excess_kurtosis: Option<f64>,
    #[pyo3(get)]
    pub quantiles: PyQuantileSummary,
    #[pyo3(get)]
    pub min: f64,
    #[pyo3(get)]
    pub max: f64,
}

impl From<MechanismDistributionSummary> for PyMechanismDistribution {
    fn from(m: MechanismDistributionSummary) -> Self {
        Self {
            n: m.n,
            threshold: m.threshold,
            above_n: m.above_n,
            below_n: m.below_n,
            equal_n: m.equal_n,
            pct_above: m.pct_above,
            pct_below: m.pct_below,
            mean: m.mean,
            median: m.median,
            mean_above: m.mean_above,
            mean_below: m.mean_below,
            median_above: m.median_above,
            median_below: m.median_below,
            std: m.std,
            mad: m.mad,
            skewness: m.skewness,
            excess_kurtosis: m.excess_kurtosis,
            quantiles: PyQuantileSummary::from(m.quantiles),
            min: m.min,
            max: m.max,
        }
    }
}

#[pymethods]
impl PyMechanismDistribution {
    pub fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new_bound(py);
        d.set_item("n", self.n)?;
        d.set_item("threshold", self.threshold)?;
        d.set_item("above_n", self.above_n)?;
        d.set_item("below_n", self.below_n)?;
        d.set_item("equal_n", self.equal_n)?;
        d.set_item("pct_above", self.pct_above)?;
        d.set_item("pct_below", self.pct_below)?;
        d.set_item("mean", self.mean)?;
        d.set_item("median", self.median)?;
        d.set_item("mean_above", self.mean_above)?;
        d.set_item("mean_below", self.mean_below)?;
        d.set_item("median_above", self.median_above)?;
        d.set_item("median_below", self.median_below)?;
        d.set_item("std", self.std)?;
        d.set_item("mad", self.mad)?;
        d.set_item("skewness", self.skewness)?;
        d.set_item("excess_kurtosis", self.excess_kurtosis)?;
        d.set_item("quantiles", self.quantiles.to_dict(py)?)?;
        d.set_item("min", self.min)?;
        d.set_item("max", self.max)?;
        Ok(d)
    }

    fn __repr__(&self) -> String {
        format!(
            "PyMechanismDistribution(n={}, threshold={:.4}, pct_above={:.3}, mean={:.4}, median={:.4})",
            self.n, self.threshold, self.pct_above, self.mean, self.median
        )
    }
}

/// Overlapping-event dual-date clustered inference and PSR/DSR summary.
#[pyclass]
#[derive(Clone)]
pub struct PyInferenceSummary {
    #[pyo3(get)]
    pub entry_cluster_count: usize,
    #[pyo3(get)]
    pub exit_cluster_count: usize,
    #[pyo3(get)]
    pub entry_clustered_se: Option<f64>,
    #[pyo3(get)]
    pub exit_clustered_se: Option<f64>,
    #[pyo3(get)]
    pub date_clustered_t_stat: Option<f64>,
    #[pyo3(get)]
    pub effective_sample_size: usize,
    #[pyo3(get)]
    pub trial_count: usize,
    #[pyo3(get)]
    pub psr_vs_zero: Option<f64>,
    #[pyo3(get)]
    pub dsr: Option<f64>,
}

impl From<DateClusteredInferenceSummary> for PyInferenceSummary {
    fn from(s: DateClusteredInferenceSummary) -> Self {
        Self {
            entry_cluster_count: s.entry_cluster_count,
            exit_cluster_count: s.exit_cluster_count,
            entry_clustered_se: s.entry_clustered_se,
            exit_clustered_se: s.exit_clustered_se,
            date_clustered_t_stat: s.date_clustered_t_stat,
            effective_sample_size: s.effective_sample_size,
            trial_count: s.trial_count,
            psr_vs_zero: s.psr_vs_zero,
            dsr: s.dsr,
        }
    }
}

#[pymethods]
impl PyInferenceSummary {
    pub fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new_bound(py);
        d.set_item("entry_cluster_count", self.entry_cluster_count)?;
        d.set_item("exit_cluster_count", self.exit_cluster_count)?;
        d.set_item("entry_clustered_se", self.entry_clustered_se)?;
        d.set_item("exit_clustered_se", self.exit_clustered_se)?;
        d.set_item("date_clustered_t_stat", self.date_clustered_t_stat)?;
        d.set_item("effective_sample_size", self.effective_sample_size)?;
        d.set_item("trial_count", self.trial_count)?;
        d.set_item("psr_vs_zero", self.psr_vs_zero)?;
        d.set_item("dsr", self.dsr)?;
        Ok(d)
    }

    fn __repr__(&self) -> String {
        format!(
            "PyInferenceSummary(n_eff={}, t_clustered={:?}, psr={:?}, dsr={:?})",
            self.effective_sample_size, self.date_clustered_t_stat, self.psr_vs_zero, self.dsr
        )
    }
}

/// Complete hypothesis-first evaluation pairing mechanism reality with conditional payoffs.
#[pyclass]
#[derive(Clone)]
pub struct PyHypothesisEvaluation {
    #[pyo3(get)]
    pub threshold: f64,
    #[pyo3(get)]
    pub expect_above: bool,
    #[pyo3(get)]
    pub mechanism_dist: PyMechanismDistribution,
    #[pyo3(get)]
    pub payoff_dist: PyReturnDistribution,
    #[pyo3(get)]
    pub fired_n: usize,
    #[pyo3(get)]
    pub failed_n: usize,
    #[pyo3(get)]
    pub fired_rate: f64,
    #[pyo3(get)]
    pub payoff_when_fired: Option<PyReturnDistribution>,
    #[pyo3(get)]
    pub payoff_when_failed: Option<PyReturnDistribution>,
    #[pyo3(get)]
    pub inference: PyInferenceSummary,
}

impl From<HypothesisEvaluationSummary> for PyHypothesisEvaluation {
    fn from(h: HypothesisEvaluationSummary) -> Self {
        Self {
            threshold: h.threshold,
            expect_above: h.expect_above,
            mechanism_dist: PyMechanismDistribution::from(h.mechanism_dist),
            payoff_dist: PyReturnDistribution::from(h.payoff_dist),
            fired_n: h.fired_n,
            failed_n: h.failed_n,
            fired_rate: h.fired_rate,
            payoff_when_fired: h.payoff_when_fired.map(PyReturnDistribution::from),
            payoff_when_failed: h.payoff_when_failed.map(PyReturnDistribution::from),
            inference: PyInferenceSummary::from(h.inference),
        }
    }
}

#[pymethods]
impl PyHypothesisEvaluation {
    pub fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new_bound(py);
        d.set_item("threshold", self.threshold)?;
        d.set_item("expect_above", self.expect_above)?;
        d.set_item("mechanism_dist", self.mechanism_dist.to_dict(py)?)?;
        d.set_item("payoff_dist", self.payoff_dist.to_dict(py)?)?;
        d.set_item("fired_n", self.fired_n)?;
        d.set_item("failed_n", self.failed_n)?;
        d.set_item("fired_rate", self.fired_rate)?;
        match &self.payoff_when_fired {
            Some(p) => d.set_item("payoff_when_fired", p.to_dict(py)?)?,
            None => d.set_item("payoff_when_fired", py.None())?,
        }
        match &self.payoff_when_failed {
            Some(p) => d.set_item("payoff_when_failed", p.to_dict(py)?)?,
            None => d.set_item("payoff_when_failed", py.None())?,
        }
        d.set_item("inference", self.inference.to_dict(py)?)?;
        Ok(d)
    }

    fn __repr__(&self) -> String {
        format!(
            "PyHypothesisEvaluation(threshold={:.4}, expect_above={}, fired_rate={:.3}, mean_payoff={:.4})",
            self.threshold, self.expect_above, self.fired_rate, self.payoff_dist.mean
        )
    }
}

/// One rung in a parametric transaction-cost sensitivity ladder.
#[pyclass]
#[derive(Clone)]
pub struct PyCostStressRung {
    #[pyo3(get)]
    pub label: String,
    #[pyo3(get)]
    pub commission_per_leg_side: f64,
    #[pyo3(get)]
    pub half_spread_pct: f64,
    #[pyo3(get)]
    pub n_clean: usize,
    #[pyo3(get)]
    pub mean_return: Option<f64>,
    #[pyo3(get)]
    pub median_return: Option<f64>,
    #[pyo3(get)]
    pub win_rate: Option<f64>,
    #[pyo3(get)]
    pub mean_win: Option<f64>,
    #[pyo3(get)]
    pub mean_loss: Option<f64>,
    #[pyo3(get)]
    pub payoff_ratio: Option<f64>,
    #[pyo3(get)]
    pub per_trade_sharpe: Option<f64>,
}

impl From<CostStressRungSummary> for PyCostStressRung {
    fn from(r: CostStressRungSummary) -> Self {
        Self {
            label: r.spec.label,
            commission_per_leg_side: r.spec.commission_per_leg_side.to_f64().unwrap_or(f64::NAN),
            half_spread_pct: r.spec.half_spread_pct,
            n_clean: r.n_clean,
            mean_return: r.mean_return,
            median_return: r.median_return,
            win_rate: r.win_rate,
            mean_win: r.mean_win,
            mean_loss: r.mean_loss,
            payoff_ratio: r.payoff_ratio,
            per_trade_sharpe: r.per_trade_sharpe,
        }
    }
}

#[pymethods]
impl PyCostStressRung {
    pub fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new_bound(py);
        d.set_item("label", &self.label)?;
        d.set_item("commission_per_leg_side", self.commission_per_leg_side)?;
        d.set_item("half_spread_pct", self.half_spread_pct)?;
        d.set_item("n_clean", self.n_clean)?;
        d.set_item("mean_return", self.mean_return)?;
        d.set_item("median_return", self.median_return)?;
        d.set_item("win_rate", self.win_rate)?;
        d.set_item("mean_win", self.mean_win)?;
        d.set_item("mean_loss", self.mean_loss)?;
        d.set_item("payoff_ratio", self.payoff_ratio)?;
        d.set_item("per_trade_sharpe", self.per_trade_sharpe)?;
        Ok(d)
    }

    fn __repr__(&self) -> String {
        format!(
            "PyCostStressRung(label='{}', n={}, mean={:?}, win_rate={:?})",
            self.label, self.n_clean, self.mean_return, self.win_rate
        )
    }
}

/// Parametric cost-stress ladder and exact breakeven cost summary.
#[pyclass]
#[derive(Clone)]
pub struct PyCostStressReport {
    #[pyo3(get)]
    pub rungs: Vec<PyCostStressRung>,
    #[pyo3(get)]
    pub breakeven_half_spread_pct: Option<f64>,
    #[pyo3(get)]
    pub breakeven_dollars_per_leg_side: Option<f64>,
}

#[pymethods]
impl PyCostStressReport {
    pub fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new_bound(py);
        let rungs: Vec<Bound<'py, PyDict>> = self
            .rungs
            .iter()
            .map(|r| r.to_dict(py))
            .collect::<PyResult<_>>()?;
        d.set_item("rungs", rungs)?;
        d.set_item("breakeven_half_spread_pct", self.breakeven_half_spread_pct)?;
        d.set_item(
            "breakeven_dollars_per_leg_side",
            self.breakeven_dollars_per_leg_side,
        )?;
        Ok(d)
    }

    fn __repr__(&self) -> String {
        format!(
            "PyCostStressReport(rungs={}, be_hs={:?}, be_comm={:?})",
            self.rungs.len(),
            self.breakeven_half_spread_pct,
            self.breakeven_dollars_per_leg_side
        )
    }
}

/// Compute the full empirical return distribution summary (including win/loss metrics).
#[pyfunction]
pub fn py_return_distribution(values: Vec<f64>) -> PyResult<PyReturnDistribution> {
    compute_return_distribution(&values)
        .map(PyReturnDistribution::from)
        .ok_or_else(|| {
            PyValueError::new_err("values must be non-empty and contain only finite floats")
        })
}

/// Compute the empirical distribution of a market mechanism metric around `threshold`.
#[pyfunction]
#[pyo3(signature = (values, threshold = 0.0))]
pub fn py_mechanism_distribution(
    values: Vec<f64>,
    threshold: f64,
) -> PyResult<PyMechanismDistribution> {
    compute_mechanism_distribution(&values, threshold)
        .map(PyMechanismDistribution::from)
        .ok_or_else(|| {
            PyValueError::new_err(
                "values must be non-empty and finite, and threshold must be finite",
            )
        })
}

/// Compute dual-date cluster-robust inference and PSR/DSR from aligned return and ISO date arrays.
#[pyfunction]
#[pyo3(signature = (values, entry_dates, exit_dates, trial_count = 1, sr_variance_across_trials = None))]
pub fn py_date_clustered_inference(
    values: Vec<f64>,
    entry_dates: Vec<String>,
    exit_dates: Vec<String>,
    trial_count: usize,
    sr_variance_across_trials: Option<f64>,
) -> PyResult<PyInferenceSummary> {
    let entries = parse_iso_dates(&entry_dates, "entry_dates")?;
    let exits = parse_iso_dates(&exit_dates, "exit_dates")?;
    compute_date_clustered_inference(
        &values,
        &entries,
        &exits,
        trial_count,
        sr_variance_across_trials,
    )
    .map(PyInferenceSummary::from)
    .map_err(|e| PyValueError::new_err(e.to_string()))
}

/// Evaluate a market hypothesis by pairing its mechanism distribution with conditional payoffs.
#[pyfunction]
#[pyo3(signature = (mechanism_values, returns, entry_dates, exit_dates, threshold = 0.0, expect_above = true, trial_count = 1, sr_variance_across_trials = None))]
pub fn py_evaluate_hypothesis(
    mechanism_values: Vec<f64>,
    returns: Vec<f64>,
    entry_dates: Vec<String>,
    exit_dates: Vec<String>,
    threshold: f64,
    expect_above: bool,
    trial_count: usize,
    sr_variance_across_trials: Option<f64>,
) -> PyResult<PyHypothesisEvaluation> {
    let entries = parse_iso_dates(&entry_dates, "entry_dates")?;
    let exits = parse_iso_dates(&exit_dates, "exit_dates")?;
    evaluate_hypothesis_mechanism(
        &mechanism_values,
        &returns,
        &entries,
        &exits,
        threshold,
        expect_above,
        trial_count,
        sr_variance_across_trials,
    )
    .map(PyHypothesisEvaluation::from)
    .map_err(|e| PyValueError::new_err(e.to_string()))
}

/// Compute parametric cost-stress ladder rungs and exact breakeven commission / half-spread.
#[pyfunction]
#[pyo3(signature = (net_pnls, trading_costs, min_capitals, n_legs, gross_entry_premiums, gross_exit_premiums, half_spread_pcts = vec![0.0, 0.01, 0.02, 0.05], commission_per_leg_side = 0.65))]
pub fn py_cost_stress_report(
    net_pnls: Vec<f64>,
    trading_costs: Vec<f64>,
    min_capitals: Vec<f64>,
    n_legs: Vec<u32>,
    gross_entry_premiums: Vec<Option<f64>>,
    gross_exit_premiums: Vec<Option<f64>>,
    half_spread_pcts: Vec<f64>,
    commission_per_leg_side: f64,
) -> PyResult<PyCostStressReport> {
    let n = net_pnls.len();
    if trading_costs.len() != n
        || min_capitals.len() != n
        || n_legs.len() != n
        || gross_entry_premiums.len() != n
        || gross_exit_premiums.len() != n
    {
        return Err(PyValueError::new_err(format!(
            "mismatched slice lengths: net_pnls={n}, trading_costs={}, min_capitals={}, n_legs={}, gross_entry_premiums={}, gross_exit_premiums={}",
            trading_costs.len(),
            min_capitals.len(),
            n_legs.len(),
            gross_entry_premiums.len(),
            gross_exit_premiums.len(),
        )));
    }
    if half_spread_pcts.is_empty() {
        return Err(PyValueError::new_err("half_spread_pcts must be non-empty"));
    }

    let comm_dec = f64_to_decimal(commission_per_leg_side, "commission_per_leg_side")?;
    let mut ladder = Vec::with_capacity(half_spread_pcts.len() + 1);
    if comm_dec > Decimal::ZERO {
        ladder
            .push(CostStressSpec::new("gross", Decimal::ZERO, 0.0).map_err(PyValueError::new_err)?);
    }
    for &hs in &half_spread_pcts {
        let label = if hs == 0.0 {
            format!("comm_{commission_per_leg_side:.2}")
        } else {
            format!(
                "comm_{commission_per_leg_side:.2}_hs_{}pct",
                format_half_spread_pct_label(hs)
            )
        };
        ladder.push(CostStressSpec::new(label, comm_dec, hs).map_err(PyValueError::new_err)?);
    }

    let mut items = Vec::with_capacity(n);
    for i in 0..n {
        let net = f64_to_decimal(net_pnls[i], "net_pnls")?;
        let cost = f64_to_decimal(trading_costs[i], "trading_costs")?;
        if cost < Decimal::ZERO {
            return Err(PyValueError::new_err(format!(
                "trading_costs[{i}] must be >= 0, got {cost}"
            )));
        }
        let base_pnl = net.checked_add(cost).ok_or_else(|| {
            PyValueError::new_err(format!(
                "Decimal overflow computing base_pnl at index {i}: {net} + {cost}"
            ))
        })?;
        let cap = f64_to_decimal(min_capitals[i], "min_capitals")?;
        let gross_en = opt_f64_to_decimal(gross_entry_premiums[i], "gross_entry_premiums")?;
        let gross_ex = opt_f64_to_decimal(gross_exit_premiums[i], "gross_exit_premiums")?;
        items.push(UnitCostInput {
            base_pnl,
            min_capital: cap,
            n_legs: n_legs[i] as usize,
            gross_leg_premium_entry: gross_en,
            gross_leg_premium_exit: gross_ex,
        });
    }

    let report = compute_cost_stress_report(&items, &ladder, comm_dec)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(PyCostStressReport {
        rungs: report
            .rungs
            .into_iter()
            .map(PyCostStressRung::from)
            .collect(),
        breakeven_half_spread_pct: report.breakeven_half_spread_pct,
        breakeven_dollars_per_leg_side: report.breakeven_dollars_per_leg_side,
    })
}

/// Sample variance across `>= 2` finite per-trade Sharpe ratios for DSR multiple-testing adjustment.
#[pyfunction]
pub fn py_cross_trial_sr_variance(sharpes: Vec<Option<f64>>) -> Option<f64> {
    let finite: Vec<f64> = sharpes
        .into_iter()
        .flatten()
        .filter(|s| s.is_finite())
        .collect();
    cross_trial_sr_variance(&finite)
}
