use chrono::NaiveDate;
use pyo3::prelude::*;
use std::path::PathBuf;

use cs_app::{DataSourceConfig, EarningsProvider, EarningsSourceConfig};
use cs_backtest::{BacktestConfig, SelectionType, SpreadType};
use cs_domain::{IvRatioBasis, MarketTime, TimingConfig, TradeSelectionCriteria};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use crate::domain::PyTradeResult;

/// Backtest configuration
#[pyclass(name = "BacktestConfig")]
#[derive(Clone)]
pub struct PyBacktestConfig {
    /// Market-data directory (None = ~/polygon/data for "finq", `IB_DATA_DIR` for "ib")
    #[pyo3(get, set)]
    pub data_dir: Option<String>,
    /// Entry hour (0-23)
    #[pyo3(get, set)]
    pub entry_hour: u32,
    /// Entry minute (0-59)
    #[pyo3(get, set)]
    pub entry_minute: u32,
    /// Exit hour (0-23)
    #[pyo3(get, set)]
    pub exit_hour: u32,
    /// Exit minute (0-59)
    #[pyo3(get, set)]
    pub exit_minute: u32,
    /// Minimum short DTE
    #[pyo3(get, set)]
    pub min_short_dte: i32,
    /// Maximum short DTE
    #[pyo3(get, set)]
    pub max_short_dte: i32,
    /// Minimum long DTE
    #[pyo3(get, set)]
    pub min_long_dte: i32,
    /// Maximum long DTE
    #[pyo3(get, set)]
    pub max_long_dte: i32,
    /// Minimum remaining calendar days to expiry at exit (0 = expiry >= exit_date)
    #[pyo3(get, set)]
    pub min_exit_dte: i64,
    /// Target delta (optional)
    #[pyo3(get, set)]
    pub target_delta: Option<f64>,
    /// Minimum IV ratio, ATM IV at 7 DTE / ATM IV at 30 DTE (optional)
    #[pyo3(get, set)]
    pub min_iv_ratio: Option<f64>,
    /// Strategy type ("atm")
    #[pyo3(get, set)]
    pub strategy: String,
    /// Symbol filter (optional)
    #[pyo3(get, set)]
    pub symbols: Option<Vec<String>>,
    /// Minimum market cap filter (optional)
    #[pyo3(get, set)]
    pub min_market_cap: Option<u64>,
    /// Enable parallel processing
    #[pyo3(get, set)]
    pub parallel: bool,
    /// Wing width for iron butterfly (distance from ATM to wings)
    #[pyo3(get, set)]
    pub wing_width: f64,
    /// Earnings calendar directory (None = the app default; demo fixtures for "demo")
    #[pyo3(get, set)]
    pub earnings_dir: Option<String>,
    /// Earnings calendar source: "nasdaq", "tradingview" or "yahoo"
    #[pyo3(get, set)]
    pub earnings_source: String,
    /// Market-data source: "finq", "ib" or "demo"
    #[pyo3(get, set)]
    pub data_source: String,
}

#[pymethods]
impl PyBacktestConfig {
    #[new]
    #[pyo3(signature = (
        data_dir=None,
        entry_hour=MarketTime::DEFAULT_ENTRY.hour,
        entry_minute=MarketTime::DEFAULT_ENTRY.minute,
        exit_hour=MarketTime::DEFAULT_HEDGE_CHECK.hour,
        exit_minute=MarketTime::DEFAULT_HEDGE_CHECK.minute,
        min_short_dte=3,
        max_short_dte=45,
        min_long_dte=14,
        max_long_dte=90,
        target_delta=None,
        min_iv_ratio=None,
        strategy="atm".to_string(),
        symbols=None,
        min_market_cap=None,
        parallel=true,
        wing_width=10.0,
        earnings_dir=None,
        earnings_source="nasdaq".to_string(),
        min_exit_dte=0,
        data_source="finq".to_string()
    ))]
    fn new(
        data_dir: Option<String>,
        entry_hour: u32,
        entry_minute: u32,
        exit_hour: u32,
        exit_minute: u32,
        min_short_dte: i32,
        max_short_dte: i32,
        min_long_dte: i32,
        max_long_dte: i32,
        target_delta: Option<f64>,
        min_iv_ratio: Option<f64>,
        strategy: String,
        symbols: Option<Vec<String>>,
        min_market_cap: Option<u64>,
        parallel: bool,
        wing_width: f64,
        earnings_dir: Option<String>,
        earnings_source: String,
        min_exit_dte: i64,
        data_source: String,
    ) -> Self {
        Self {
            data_dir,
            entry_hour,
            entry_minute,
            exit_hour,
            exit_minute,
            min_short_dte,
            max_short_dte,
            min_long_dte,
            max_long_dte,
            min_exit_dte,
            target_delta,
            min_iv_ratio,
            strategy,
            symbols,
            min_market_cap,
            parallel,
            wing_width,
            earnings_dir,
            earnings_source,
            data_source,
        }
    }

    fn __repr__(&self) -> String {
        format!(
            "BacktestConfig(data_source='{}', data_dir='{}', strategy='{}')",
            self.data_source,
            self.data_dir.as_deref().unwrap_or("None"),
            self.strategy
        )
    }
}

/// Backtest result
#[pyclass(name = "BacktestResult")]
#[derive(Clone)]
pub struct PyBacktestResult {
    /// All executed trade results
    #[pyo3(get)]
    pub results: Vec<PyTradeResult>,
    /// Total opportunities (before filtering)
    #[pyo3(get)]
    pub total_opportunities: usize,
    /// Share of trades with positive hedge-included P&L, in [0, 1]
    win_rate: f64,
    /// Total P&L (hedge included when hedged) summed over trades, USD
    total_pnl: f64,
    /// `total_pnl` per trade, USD
    avg_pnl: f64,
}

#[pymethods]
impl PyBacktestResult {
    /// Calculate win rate
    fn win_rate(&self) -> f64 {
        self.win_rate
    }

    /// Calculate total P&L
    fn total_pnl(&self) -> f64 {
        self.total_pnl
    }

    /// Calculate average P&L per trade
    fn avg_pnl(&self) -> f64 {
        self.avg_pnl
    }

    fn __repr__(&self) -> String {
        format!(
            "BacktestResult(trades={}, win_rate={:.2}%, total_pnl=${:.2})",
            self.results.len(),
            self.win_rate() * 100.0,
            self.total_pnl()
        )
    }
}

/// Backtest use case - main entry point for running backtests
#[pyclass(name = "BacktestUseCase")]
pub struct PyBacktestUseCase {
    config: PyBacktestConfig,
}

#[pymethods]
impl PyBacktestUseCase {
    #[new]
    fn new(config: PyBacktestConfig) -> Self {
        Self { config }
    }

    /// Run backtest
    ///
    /// Args:
    ///     start_date: Start date (YYYY-MM-DD)
    ///     end_date: End date (YYYY-MM-DD)
    ///     option_type: "call" or "put"
    ///
    /// Returns:
    ///     BacktestResult
    fn execute(
        &self,
        py: Python,
        start_date: String,
        end_date: String,
        option_type: String,
    ) -> PyResult<PyBacktestResult> {
        // Parse dates
        let start = NaiveDate::parse_from_str(&start_date, "%Y-%m-%d")
            .map_err(|e| PyValueError::new_err(format!("Invalid start date: {}", e)))?;
        let end = NaiveDate::parse_from_str(&end_date, "%Y-%m-%d")
            .map_err(|e| PyValueError::new_err(format!("Invalid end date: {}", e)))?;

        let option_type = match option_type.to_lowercase().as_str() {
            "call" => cs_domain::CallPut::Call,
            "put" => cs_domain::CallPut::Put,
            _ => return Err(PyValueError::new_err("option_type must be 'call' or 'put'")),
        };

        if self.config.strategy.to_lowercase() != "atm" {
            return Err(PyValueError::new_err("strategy must be 'atm'"));
        }

        // Python sets these fields; everything else keeps the backtest defaults.
        let data_dir = self.config.data_dir.as_deref().map(PathBuf::from);
        let data_source = DataSourceConfig::resolve(
            &self.config.data_source,
            data_dir
                .clone()
                .unwrap_or_else(cs_app::default_data_dir_path),
            data_dir,
        )
        .map_err(|e| PyValueError::new_err(format!("{e:#}")))?;
        let earnings_provider: EarningsProvider = self
            .config
            .earnings_source
            .parse()
            .map_err(PyValueError::new_err)?;
        let earnings_source = match &self.config.earnings_dir {
            Some(dir) => EarningsSourceConfig::provider(earnings_provider, PathBuf::from(dir)),
            None if data_source == DataSourceConfig::Demo => EarningsSourceConfig::Demo,
            None => EarningsSourceConfig::provider_default_dir(earnings_provider),
        };
        let timing = TimingConfig {
            entry_hour: self.config.entry_hour,
            entry_minute: self.config.entry_minute,
            exit_hour: self.config.exit_hour,
            exit_minute: self.config.exit_minute,
        };
        timing.validate().map_err(PyValueError::new_err)?;
        let rust_config = BacktestConfig {
            start_date: start,
            end_date: end,
            timing,
            selection: TradeSelectionCriteria {
                min_short_dte: self.config.min_short_dte,
                max_short_dte: self.config.max_short_dte,
                min_long_dte: self.config.min_long_dte,
                max_long_dte: self.config.max_long_dte,
                min_exit_dte: self.config.min_exit_dte,
                target_delta: self.config.target_delta,
                min_iv_ratio: self.config.min_iv_ratio,
                min_iv_ratio_basis: IvRatioBasis::default(),
                max_bid_ask_spread_pct: None,
            },
            spread: SpreadType::Calendar,
            selection_strategy: SelectionType::ATM,
            option_type: Some(option_type),
            symbols: self.config.symbols.clone(),
            min_market_cap: self.config.min_market_cap,
            parallel: self.config.parallel,
            target_delta: self.config.target_delta.unwrap_or(0.50),
            wing_width: self.config.wing_width,
            ..BacktestConfig::default()
        };

        // Run through cs-app (release GIL during async execution)
        let runtime = tokio::runtime::Runtime::new()
            .map_err(|e| PyRuntimeError::new_err(format!("Failed to create Tokio runtime: {e}")))?;
        let result = py
            .allow_threads(|| {
                runtime.block_on(cs_app::run_backtest(
                    rust_config,
                    &data_source,
                    &earnings_source,
                ))
            })
            .map_err(|e| PyRuntimeError::new_err(format!("Backtest failed: {e:#}")))?;

        let usd = |value: Decimal| {
            value
                .to_f64()
                .ok_or_else(|| PyRuntimeError::new_err(format!("P&L {value} is not an f64")))
        };
        let results = result
            .results
            .iter()
            .map(PyTradeResult::try_from_structured)
            .collect::<PyResult<Vec<_>>>()?;
        let summary = result.summary();

        Ok(PyBacktestResult {
            results,
            total_opportunities: result.total_opportunities,
            win_rate: summary.win_rate,
            total_pnl: usd(summary.total_pnl)?,
            avg_pnl: usd(summary.avg_pnl)?,
        })
    }

    fn __repr__(&self) -> String {
        format!("BacktestUseCase(config={})", self.config.__repr__())
    }
}
