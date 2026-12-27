//! Types for generic trade execution

use super::entry_checks::MinEntryCost;
use chrono::{DateTime, Utc};
use cs_domain::{
    ApplyCosts, AttributionConfig, FailureReason, HedgeConfig, MarginConfig, OptionStrategy,
    ReadFailure, RepositoryError, TradeType, TradingCostCalculator, TradingCostConfig,
};
use cs_pricing::{PricingError, ToTradingContext};
use rust_decimal::Decimal;
use thiserror::Error;

/// Errors that can occur during trade execution
#[derive(Debug, Error)]
pub enum ExecutionError {
    #[error("{0}")]
    Repository(#[from] ReadFailure),
    #[error("Pricing error: {0}")]
    Pricing(#[from] PricingError),
    #[error("No spot price available")]
    NoSpotPrice,
    #[error("No options data: {0}")]
    NoOptionsData(String),
    #[error("Invalid spread: {0}")]
    InvalidSpread(String),
    #[error("Hedge failed: {0}")]
    HedgeFailed(String),
}

impl ExecutionError {
    /// Convert a spot repository error into `NoSpotPrice` for `NotFound` or a
    /// fatal `Repository(ReadFailure)` for all other errors.
    pub fn from_spot_error(
        symbol: impl Into<String>,
        time: DateTime<Utc>,
        err: RepositoryError,
    ) -> Self {
        if err.is_not_found() {
            Self::NoSpotPrice
        } else {
            Self::Repository(ReadFailure::new(symbol, time, err))
        }
    }

    /// Convert an options repository error into `NoOptionsData` for `NotFound`
    /// or a fatal `Repository(ReadFailure)` for all other errors.
    pub fn from_options_error(
        symbol: impl Into<String>,
        time: DateTime<Utc>,
        err: RepositoryError,
    ) -> Self {
        match err {
            RepositoryError::NotFound(msg) => Self::NoOptionsData(msg),
            other => Self::Repository(ReadFailure::new(symbol, time, other)),
        }
    }

    /// Extract a fatal repository read failure (any `RepositoryError` other than
    /// `NotFound`), returning `Err(self)` for non-fatal execution errors.
    pub fn into_fatal_read_failure(self) -> Result<ReadFailure, Self> {
        match self {
            Self::Repository(rf) => Ok(rf),
            Self::Pricing(PricingError::Repository(rf)) => Ok(rf),
            other => Err(other),
        }
    }
}

impl From<&ExecutionError> for FailureReason {
    fn from(error: &ExecutionError) -> Self {
        match error {
            ExecutionError::NoSpotPrice => FailureReason::NoSpotPrice,
            ExecutionError::NoOptionsData(_) => FailureReason::NoOptionsData,
            ExecutionError::Repository(rf) => FailureReason::PricingError(rf.to_string()),
            ExecutionError::Pricing(_) => FailureReason::PricingError(error.to_string()),
            ExecutionError::InvalidSpread(_) => FailureReason::DegenerateSpread,
            ExecutionError::HedgeFailed(reason) => FailureReason::HedgeFailed(reason.clone()),
        }
    }
}

/// Configuration for trade validation
#[derive(Debug, Clone)]
pub struct ExecutionConfig {
    /// Maximum IV any leg may have at entry (`max_leg_iv`, else `max_entry_iv`): a data-quality
    /// guard against a leg whose IV is probably a bad fit (ADR-0007)
    pub max_leg_iv: Option<f64>,

    /// Minimum net premium per share at entry (`[entry_checks]`; the
    /// `for_*` constructors use its defaults)
    pub min_entry_cost: Decimal,

    /// Minimum credit for credit spreads (optional)
    pub min_credit: Option<Decimal>,

    /// Trading costs configuration (slippage + commission)
    pub trading_costs: TradingCostConfig,

    /// Delta hedging configuration (None = hedging disabled)
    pub hedge_config: Option<HedgeConfig>,

    /// Margin & buying power configuration (IBKR-like)
    pub margin_config: MarginConfig,

    /// P&L attribution configuration (None = attribution disabled)
    pub attribution_config: Option<AttributionConfig>,

    /// Whether to capture daily mark-to-market option snapshots (default: false)
    pub capture_daily_marks: bool,
}

impl ExecutionConfig {
    /// Create config for straddle execution
    pub fn for_straddle(max_leg_iv: Option<f64>) -> Self {
        Self {
            max_leg_iv,
            min_entry_cost: MinEntryCost::default().straddle,
            min_credit: None,
            trading_costs: TradingCostConfig::default(),
            hedge_config: None,
            margin_config: MarginConfig::default(),
            attribution_config: None,
            capture_daily_marks: false,
        }
    }

    /// Create config for calendar spread execution
    pub fn for_calendar_spread(max_leg_iv: Option<f64>) -> Self {
        Self {
            max_leg_iv,
            min_entry_cost: MinEntryCost::default().calendar,
            min_credit: None,
            trading_costs: TradingCostConfig::default(),
            hedge_config: None,
            margin_config: MarginConfig::default(),
            attribution_config: None,
            capture_daily_marks: false,
        }
    }

    /// Create config for iron butterfly execution (credit spread)
    pub fn for_iron_butterfly(max_leg_iv: Option<f64>) -> Self {
        Self {
            max_leg_iv,
            min_entry_cost: MinEntryCost::default().iron_butterfly,
            min_credit: Some(Decimal::new(10, 2)),
            trading_costs: TradingCostConfig::default(),
            hedge_config: None,
            margin_config: MarginConfig::default(),
            attribution_config: None,
            capture_daily_marks: false,
        }
    }

    /// Create config for calendar straddle execution (debit spread)
    pub fn for_calendar_straddle(max_leg_iv: Option<f64>) -> Self {
        Self {
            max_leg_iv,
            min_entry_cost: MinEntryCost::default().calendar_straddle,
            min_credit: None,
            trading_costs: TradingCostConfig::default(),
            hedge_config: None,
            margin_config: MarginConfig::default(),
            attribution_config: None,
            capture_daily_marks: false,
        }
    }

    /// Set the minimum entry premium (builder pattern)
    pub fn with_min_entry_cost(mut self, min_entry_cost: Decimal) -> Self {
        self.min_entry_cost = min_entry_cost;
        self
    }

    /// Enable hedging on this config (builder pattern)
    pub fn with_hedging(mut self, hedge_config: HedgeConfig) -> Self {
        self.hedge_config = Some(hedge_config);
        self
    }

    /// Enable margin/buying power computation (IBKR-like)
    pub fn with_margin_config(mut self, margin_config: MarginConfig) -> Self {
        self.margin_config = margin_config;
        self
    }

    /// Enable P&L attribution (builder pattern)
    pub fn with_attribution(mut self, attribution_config: AttributionConfig) -> Self {
        self.attribution_config = Some(attribution_config);
        self
    }

    /// Enable or disable daily mark-to-market snapshot collection (builder pattern)
    pub fn with_capture_daily_marks(mut self, capture_daily_marks: bool) -> Self {
        self.capture_daily_marks = capture_daily_marks;
        self
    }

    /// Check if hedging is enabled
    pub fn has_hedging(&self) -> bool {
        self.hedge_config.as_ref().map_or(false, |h| {
            !matches!(h.strategy, cs_domain::HedgeStrategy::None)
        })
    }

    /// Set custom trading costs configuration
    pub fn with_trading_costs(mut self, trading_costs: TradingCostConfig) -> Self {
        self.trading_costs = trading_costs;
        self
    }

    /// Build the trading cost calculator from config
    pub fn cost_calculator(&self) -> Box<dyn TradingCostCalculator> {
        self.trading_costs.build()
    }

    /// Check if trading costs are configured (non-zero)
    pub fn has_trading_costs(&self) -> bool {
        self.trading_costs.has_costs()
    }

    /// Calculate entry and exit trading costs and apply them to `result`.
    pub fn apply_trading_costs<R, P>(
        &self,
        result: &mut R,
        entry_pricing: &P,
        exit_pricing: &P,
        symbol: &str,
        entry_spot: f64,
        exit_spot: f64,
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
        trade_type: TradeType,
    ) where
        R: ApplyCosts,
        P: ToTradingContext,
    {
        let entry_ctx =
            entry_pricing.to_trading_context(symbol, entry_spot, entry_time, trade_type);
        let exit_ctx = exit_pricing.to_trading_context(symbol, exit_spot, exit_time, trade_type);

        let calculator = self.trading_costs.build();
        let entry_cost = calculator.entry_cost(&entry_ctx);
        let exit_cost = calculator.exit_cost(&exit_ctx);
        result.apply_costs(entry_cost + exit_cost);
    }

    /// Create strategy-specific config based on option strategy type
    ///
    /// This factory method maps each OptionStrategy to its correct ExecutionConfig
    /// with appropriate validation thresholds.
    pub fn for_strategy(strategy: OptionStrategy, max_leg_iv: Option<f64>) -> Self {
        match strategy {
            OptionStrategy::CalendarSpread => Self::for_calendar_spread(max_leg_iv),
            OptionStrategy::IronButterfly => Self::for_iron_butterfly(max_leg_iv),
            OptionStrategy::Straddle => Self::for_straddle(max_leg_iv),
            OptionStrategy::CalendarStraddle => Self::for_calendar_straddle(max_leg_iv),
            // Multi-leg strategies: use iron butterfly config (credit spreads with wings)
            OptionStrategy::Strangle => Self::for_iron_butterfly(max_leg_iv),
            OptionStrategy::Butterfly => Self::for_iron_butterfly(max_leg_iv),
            OptionStrategy::Condor => Self::for_iron_butterfly(max_leg_iv),
            OptionStrategy::IronCondor => Self::for_iron_butterfly(max_leg_iv),
        }
    }
}

/// Output from trade simulation
///
/// Contains pure simulation data: spots, times, surfaces.
/// Does NOT contain business context (earnings events) - that's the caller's responsibility.
#[derive(Debug)]
pub struct SimulationOutput {
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub entry_spot: f64,
    pub exit_spot: f64,
    pub entry_surface_time: Option<DateTime<Utc>>,
    pub exit_surface_time: DateTime<Utc>,
}

impl SimulationOutput {
    /// Create a new simulation output
    pub fn new(
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
        entry_spot: f64,
        exit_spot: f64,
        entry_surface_time: Option<DateTime<Utc>>,
        exit_surface_time: DateTime<Utc>,
    ) -> Self {
        Self {
            entry_time,
            exit_time,
            entry_spot,
            exit_spot,
            entry_surface_time,
            exit_surface_time,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hedge_failure_is_its_own_failure_reason() {
        let reason = FailureReason::from(&ExecutionError::HedgeFailed("no spot".into()));
        assert_eq!(reason, FailureReason::HedgeFailed("no spot".into()));
    }

    #[test]
    fn from_spot_and_options_error_split_not_found_from_fatal_read_failure() {
        let ts = Utc::now();

        let spot_nf =
            ExecutionError::from_spot_error("AAPL", ts, RepositoryError::NotFound("gap".into()));
        assert!(matches!(spot_nf, ExecutionError::NoSpotPrice));
        assert_eq!(FailureReason::from(&spot_nf), FailureReason::NoSpotPrice);
        assert!(!spot_nf.to_string().contains("read failed"), "{spot_nf}");
        assert!(spot_nf.into_fatal_read_failure().is_err());

        let opt_nf =
            ExecutionError::from_options_error("AAPL", ts, RepositoryError::NotFound("gap".into()));
        assert!(matches!(opt_nf, ExecutionError::NoOptionsData(_)));
        assert_eq!(FailureReason::from(&opt_nf), FailureReason::NoOptionsData);
        assert!(!opt_nf.to_string().contains("read failed"), "{opt_nf}");
        assert!(opt_nf.into_fatal_read_failure().is_err());

        let spot_storage =
            ExecutionError::from_spot_error("AAPL", ts, RepositoryError::Storage("boom".into()));
        let rf = spot_storage
            .into_fatal_read_failure()
            .expect("Storage must extract fatal ReadFailure");
        assert_eq!((rf.symbol.as_str(), rf.time), ("AAPL", ts));
        assert!(matches!(rf.source, RepositoryError::Storage(_)));

        let opt_storage =
            ExecutionError::from_options_error("AAPL", ts, RepositoryError::Storage("bad".into()));
        let rf = opt_storage
            .into_fatal_read_failure()
            .expect("Storage must extract fatal ReadFailure");
        assert_eq!((rf.symbol.as_str(), rf.time), ("AAPL", ts));
        assert!(matches!(rf.source, RepositoryError::Storage(_)));
    }
}
