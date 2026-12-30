use cs_backtest::{LegExecutionView, TradeResultView};
use cs_domain::StructuredTradeResult;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

/// Raw per-leg execution data (unsigned per-share entry Greeks; `None` when unavailable).
#[pyclass(name = "LegResult")]
#[derive(Clone)]
pub struct PyLegResult {
    #[pyo3(get)]
    pub symbol: String,
    #[pyo3(get)]
    pub strike: f64,
    #[pyo3(get)]
    pub expiration: String,
    #[pyo3(get)]
    pub option_type: String,
    #[pyo3(get)]
    pub position: String,
    #[pyo3(get)]
    pub entry_price: f64,
    #[pyo3(get)]
    pub exit_price: f64,
    #[pyo3(get)]
    pub entry_iv: Option<f64>,
    #[pyo3(get)]
    pub exit_iv: Option<f64>,
    #[pyo3(get)]
    pub entry_delta: Option<f64>,
    #[pyo3(get)]
    pub entry_gamma: Option<f64>,
    #[pyo3(get)]
    pub entry_theta: Option<f64>,
    #[pyo3(get)]
    pub entry_vega: Option<f64>,
    #[pyo3(get)]
    pub entry_source: Option<String>,
    #[pyo3(get)]
    pub exit_source: Option<String>,
}

impl From<LegExecutionView> for PyLegResult {
    fn from(v: LegExecutionView) -> Self {
        Self {
            symbol: v.symbol,
            strike: v.strike,
            expiration: v.expiration,
            option_type: v.option_type,
            position: v.position,
            entry_price: v.entry_price,
            exit_price: v.exit_price,
            entry_iv: v.entry_iv,
            exit_iv: v.exit_iv,
            entry_delta: v.entry_delta,
            entry_gamma: v.entry_gamma,
            entry_theta: v.entry_theta,
            entry_vega: v.entry_vega,
            entry_source: v.entry_source,
            exit_source: v.exit_source,
        }
    }
}

#[pymethods]
impl PyLegResult {
    fn __repr__(&self) -> String {
        format!(
            "LegResult(symbol='{}', position='{}', option_type='{}', strike={:.2}, expiration='{}')",
            self.symbol, self.position, self.option_type, self.strike, self.expiration
        )
    }
}

/// Strategy-agnostic completed trade result carrying raw per-leg execution records.
#[pyclass(name = "TradeResult")]
#[derive(Clone)]
pub struct PyTradeResult {
    #[pyo3(get)]
    pub signal_name: String,
    #[pyo3(get)]
    pub vehicle_id: String,
    #[pyo3(get)]
    pub structure_kind: String,
    #[pyo3(get)]
    pub direction: String,
    #[pyo3(get)]
    pub option_type: String,
    #[pyo3(get)]
    pub symbol: String,
    #[pyo3(get)]
    pub earnings_date: Option<String>,
    #[pyo3(get)]
    pub earnings_time: Option<String>,
    #[pyo3(get)]
    pub entry_time: String,
    #[pyo3(get)]
    pub exit_time: String,
    #[pyo3(get)]
    pub center_strike: Option<f64>,
    #[pyo3(get)]
    pub lower_strike: Option<f64>,
    #[pyo3(get)]
    pub upper_strike: Option<f64>,
    #[pyo3(get)]
    pub front_expiry: Option<String>,
    #[pyo3(get)]
    pub back_expiry: Option<String>,
    #[pyo3(get)]
    pub entry_net_cost: f64,
    #[pyo3(get)]
    pub exit_net_cost: f64,
    #[pyo3(get)]
    pub capital_required: Option<f64>,
    #[pyo3(get)]
    pub pnl: f64,
    #[pyo3(get)]
    pub pnl_pct: f64,
    #[pyo3(get)]
    pub net_delta: Option<f64>,
    #[pyo3(get)]
    pub net_gamma: Option<f64>,
    #[pyo3(get)]
    pub net_theta: Option<f64>,
    #[pyo3(get)]
    pub net_vega: Option<f64>,
    #[pyo3(get)]
    pub iv_entry: Option<f64>,
    #[pyo3(get)]
    pub iv_exit: Option<f64>,
    #[pyo3(get)]
    pub iv_change: Option<f64>,
    #[pyo3(get)]
    pub entry_iv_ratio: Option<f64>,
    #[pyo3(get)]
    pub delta_pnl: Option<f64>,
    #[pyo3(get)]
    pub gamma_pnl: Option<f64>,
    #[pyo3(get)]
    pub theta_pnl: Option<f64>,
    #[pyo3(get)]
    pub vega_pnl: Option<f64>,
    #[pyo3(get)]
    pub unexplained_pnl: Option<f64>,
    #[pyo3(get)]
    pub spot_at_entry: f64,
    #[pyo3(get)]
    pub spot_at_exit: f64,
    #[pyo3(get)]
    pub legs: Vec<PyLegResult>,
}

impl From<TradeResultView> for PyTradeResult {
    fn from(v: TradeResultView) -> Self {
        Self {
            signal_name: v.signal_name,
            vehicle_id: v.vehicle_id,
            structure_kind: v.structure_kind,
            direction: v.direction,
            option_type: v.option_type,
            symbol: v.symbol,
            earnings_date: v.earnings_date,
            earnings_time: v.earnings_time,
            entry_time: v.entry_time,
            exit_time: v.exit_time,
            center_strike: v.center_strike,
            lower_strike: v.lower_strike,
            upper_strike: v.upper_strike,
            front_expiry: v.front_expiry,
            back_expiry: v.back_expiry,
            entry_net_cost: v.entry_net_cost,
            exit_net_cost: v.exit_net_cost,
            capital_required: v.capital_required,
            pnl: v.pnl,
            pnl_pct: v.pnl_pct,
            net_delta: v.net_delta,
            net_gamma: v.net_gamma,
            net_theta: v.net_theta,
            net_vega: v.net_vega,
            iv_entry: v.iv_entry,
            iv_exit: v.iv_exit,
            iv_change: v.iv_change,
            entry_iv_ratio: v.entry_iv_ratio,
            delta_pnl: v.delta_pnl,
            gamma_pnl: v.gamma_pnl,
            theta_pnl: v.theta_pnl,
            vega_pnl: v.vega_pnl,
            unexplained_pnl: v.unexplained_pnl,
            spot_at_entry: v.spot_at_entry,
            spot_at_exit: v.spot_at_exit,
            legs: v.legs.into_iter().map(PyLegResult::from).collect(),
        }
    }
}

#[pymethods]
impl PyTradeResult {
    /// Check if this trade was a winner (positive P&L).
    pub fn is_winner(&self) -> bool {
        self.pnl > 0.0
    }

    fn __repr__(&self) -> String {
        format!(
            "TradeResult(symbol='{}', vehicle='{}', legs={}, pnl={:.2}, pnl_pct={:.2}%)",
            self.symbol,
            self.vehicle_id,
            self.legs.len(),
            self.pnl,
            self.pnl_pct
        )
    }
}

impl PyTradeResult {
    /// Convert a [`StructuredTradeResult`] via the library-tested [`TradeResultView`].
    pub fn try_from_structured(r: &StructuredTradeResult) -> PyResult<Self> {
        TradeResultView::try_from_structured(r)
            .map(Self::from)
            .map_err(PyValueError::new_err)
    }
}
