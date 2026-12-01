use chrono::NaiveDate;
use pyo3::prelude::*;
use std::path::PathBuf;

use cs_backtest::{
    BacktestConfig, BacktestUseCase, DataSourceConfig, EarningsProvider, EarningsSourceConfig,
    SelectionType, SpreadType, UnifiedBacktestResult,
};
use cs_data::{EarningsReaderAdapter, FinqEquityRepository, FinqOptionsRepository};
use cs_domain::{IvRatioBasis, TimingConfig, TradeSelectionCriteria};

use crate::domain::PyCalendarSpreadResult;

/// Backtest configuration
#[pyclass]
#[derive(Clone)]
pub struct PyBacktestConfig {
    /// Data directory path
    #[pyo3(get, set)]
    pub data_dir: String,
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
    /// Earnings calendar directory (None = ~/trading_project/nasdaq_earnings/data)
    #[pyo3(get, set)]
    pub earnings_dir: Option<String>,
    /// Earnings calendar source: "nasdaq", "tradingview" or "yahoo"
    #[pyo3(get, set)]
    pub earnings_source: String,
}

#[pymethods]
impl PyBacktestConfig {
    #[new]
    #[pyo3(signature = (
        data_dir,
        entry_hour=9,
        entry_minute=35,
        exit_hour=15,
        exit_minute=55,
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
        min_exit_dte=0
    ))]
    fn new(
        data_dir: String,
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
        }
    }

    fn __repr__(&self) -> String {
        format!(
            "PyBacktestConfig(data_dir='{}', strategy='{}')",
            self.data_dir, self.strategy
        )
    }
}

/// Backtest result
#[pyclass]
#[derive(Clone)]
pub struct PyBacktestResult {
    /// All trade results
    #[pyo3(get)]
    pub results: Vec<PyCalendarSpreadResult>,
    /// Number of sessions processed
    #[pyo3(get)]
    pub sessions_processed: usize,
    /// Total number of entries
    #[pyo3(get)]
    pub total_entries: usize,
    /// Total opportunities (before filtering)
    #[pyo3(get)]
    pub total_opportunities: usize,
}

#[pymethods]
impl PyBacktestResult {
    /// Calculate win rate
    fn win_rate(&self) -> f64 {
        if self.results.is_empty() {
            return 0.0;
        }
        let winners = self.results.iter().filter(|r| r.is_winner()).count();
        winners as f64 / self.results.len() as f64
    }

    /// Calculate total P&L
    fn total_pnl(&self) -> f64 {
        self.results.iter().map(|r| r.pnl).sum()
    }

    /// Calculate average P&L per trade
    fn avg_pnl(&self) -> f64 {
        if self.results.is_empty() {
            return 0.0;
        }
        self.total_pnl() / self.results.len() as f64
    }

    fn __repr__(&self) -> String {
        format!(
            "PyBacktestResult(trades={}, win_rate={:.2}%, total_pnl=${:.2})",
            self.total_entries,
            self.win_rate() * 100.0,
            self.total_pnl()
        )
    }
}

/// Backtest use case - main entry point for running backtests
#[pyclass]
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
    ///     PyBacktestResult
    fn execute(
        &self,
        py: Python,
        start_date: String,
        end_date: String,
        option_type: String,
    ) -> PyResult<PyBacktestResult> {
        // Parse dates
        let start = NaiveDate::parse_from_str(&start_date, "%Y-%m-%d").map_err(|e| {
            PyErr::new::<pyo3::exceptions::PyValueError, _>(format!("Invalid start date: {}", e))
        })?;
        let end = NaiveDate::parse_from_str(&end_date, "%Y-%m-%d").map_err(|e| {
            PyErr::new::<pyo3::exceptions::PyValueError, _>(format!("Invalid end date: {}", e))
        })?;

        let option_type = match option_type.to_lowercase().as_str() {
            "call" => finq_core::OptionType::Call,
            "put" => finq_core::OptionType::Put,
            _ => {
                return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                    "option_type must be 'call' or 'put'",
                ))
            }
        };

        if self.config.strategy.to_lowercase() != "atm" {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "strategy must be 'atm'",
            ));
        }

        // Earnings come from an earnings calendar directory and a named source,
        // as in the CLI. They were read from the market-data directory, which
        // holds no earnings calendar, so every run found 0 events.
        let earnings_provider: EarningsProvider = self
            .config
            .earnings_source
            .parse()
            .map_err(PyErr::new::<pyo3::exceptions::PyValueError, _>)?;
        let earnings_dir = match &self.config.earnings_dir {
            Some(dir) => PathBuf::from(dir),
            None => std::env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or_else(|| {
                    PyErr::new::<pyo3::exceptions::PyValueError, _>(
                        "earnings_dir is not set and HOME is unknown",
                    )
                })?
                .join("trading_project/nasdaq_earnings/data"),
        };

        // Python sets these fields; everything else keeps the backtest defaults.
        let data_dir = PathBuf::from(&self.config.data_dir);
        let rust_config = BacktestConfig {
            data_source: DataSourceConfig::Finq {
                data_dir: data_dir.clone(),
            },
            earnings_source: EarningsSourceConfig::provider(
                earnings_provider,
                earnings_dir.clone(),
            ),
            start_date: start,
            end_date: end,
            timing: TimingConfig {
                entry_hour: self.config.entry_hour,
                entry_minute: self.config.entry_minute,
                exit_hour: self.config.exit_hour,
                exit_minute: self.config.exit_minute,
            },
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

        // Create repositories
        let earnings_repo = Box::new(EarningsReaderAdapter::with_provider(
            earnings_dir,
            earnings_provider,
        ));
        let options_repo = FinqOptionsRepository::new(data_dir.clone()).with_max_bar_age(
            chrono::Duration::minutes(rust_config.max_option_bar_age_minutes.into()),
        );
        let equity_repo = FinqEquityRepository::new(data_dir);

        // Create backtest use case
        let deps = cs_backtest::compose_backtest_dependencies(&rust_config).map_err(|e| {
            PyErr::new::<pyo3::exceptions::PyValueError, _>(format!("Invalid config: {}", e))
        })?;
        let backtest = BacktestUseCase::new(earnings_repo, options_repo, equity_repo, deps);

        // Run backtest (release GIL during async execution)
        let result = py.allow_threads(|| {
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(async { backtest.execute().await })
        });

        let result = result.map_err(|e| {
            PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(format!("Backtest failed: {}", e))
        })?;

        // spread is Calendar, so any other result type is a bug
        let UnifiedBacktestResult::CalendarSpread(result) = result else {
            return Err(PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(
                "calendar backtest returned a non-calendar result",
            ));
        };

        Ok(PyBacktestResult {
            results: result
                .results
                .into_iter()
                .map(PyCalendarSpreadResult::from)
                .collect(),
            sessions_processed: result.sessions_processed,
            total_entries: result.total_entries,
            total_opportunities: result.total_opportunities,
        })
    }

    fn __repr__(&self) -> String {
        format!("PyBacktestUseCase(config={})", self.config.__repr__())
    }
}
