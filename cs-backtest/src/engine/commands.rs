//! Application command types for the backtest context.
//!
//! `RunBacktestCommand` is the typed, validated representation of a user's intent
//! to run a backtest. It is composed of bounded sub-structures, each owning one
//! concern: period, strategy, execution, filters, risk.
//!
//! This type is the stable handoff between the Application layer (cs-cli) and the
//! Execution layer (BacktestUseCase). When the use case is eventually migrated to
//! accept this type directly, the temporary shim in `UseCaseFactory` can be removed.
//!
//! Does NOT contain:
//! - `DataSourceConfig` — infrastructure, lives in `cs-app`
//! - `EarningsSourceConfig` — infrastructure, lives in `cs-app`
//! - `data_dir` — deprecated field, never populated from this type
//! - `serde` derives — this type is not a config file format
//!
//! See ADR-0001 (bounded contexts) and ADR-0003 (CLI/config are DTOs).

use chrono::NaiveDate;
use cs_analytics::{InterpolationMode, PricingModel};
use cs_domain::{
    AttributionConfig, ExpirySchedule, FileRulesConfig, HedgeConfig, MarginConfig, ReturnBasis,
    StrikeMatchMode, TimingConfig, TradeSelectionCriteria, TradingCostConfig,
};

use crate::config::{EntryChecks, SelectionType, SpreadType};

// ── Sub-structures ────────────────────────────────────────────────────────────

/// The date range over which the backtest runs.
#[derive(Debug, Clone)]
pub struct BacktestPeriod {
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
}

/// What to trade and when — spread type, selection, and timing.
#[derive(Debug, Clone)]
pub struct StrategySpec {
    // Spread and selection
    pub spread: SpreadType,
    pub selection_strategy: SelectionType,
    pub selection: TradeSelectionCriteria,
    /// Calendar spreads: calls or puts (None = calls)
    pub option_type: Option<cs_domain::CallPut>,

    // Entry/exit timing
    pub timing: TimingConfig,
    /// Named timing strategy (e.g. "PreEarnings"). Overrides legacy timing params when set.
    pub timing_strategy: Option<String>,
    pub entry_days_before: Option<u16>,
    pub exit_days_before: Option<u16>,
    pub entry_offset: Option<i16>,
    pub holding_days: Option<u16>,
    pub exit_days_after: Option<u16>,

    // Strategy-specific params
    pub wing_width: f64,
    pub straddle_entry_days: usize,
    pub straddle_exit_days: usize,
    /// Optional explicit structure-agnostic expiry rules (overrides legacy `[selection]` DTEs).
    pub expiries: Option<ExpirySchedule>,
    pub post_earnings_holding_days: usize,
}

/// How trades are priced and executed — model selection, delta targeting, parallelism.
///
/// Named `ExecutionSpec` (not `ExecutionConfig`) to avoid ambiguity with
/// `crate::execution::ExecutionConfig`, which governs the trade execution engine.
#[derive(Debug, Clone)]
pub struct ExecutionSpec {
    pub parallel: bool,
    pub pricing_model: PricingModel,
    pub fill_policy: cs_domain::FillPolicy,
    pub condition_pricing: cs_domain::ConditionPricingConfig,
    pub vol_model: InterpolationMode,
    pub target_delta: f64,
    pub delta_range: (f64, f64),
    pub delta_scan_steps: usize,
    pub strike_match_mode: StrikeMatchMode,
}

/// Which events and trades pass entry — symbol lists, market-cap gates, price/IV bounds.
#[derive(Debug, Clone)]
pub struct FilterSet {
    pub symbols: Option<Vec<String>>,
    pub min_market_cap: Option<u64>,
    pub max_entry_iv: Option<f64>,
    pub max_leg_iv: Option<f64>,
    pub min_notional: Option<f64>,
    /// Oldest option bar used as a current price, minutes (RS-6.2)
    pub max_option_bar_age_minutes: u32,
    pub min_entry_price: Option<f64>,
    pub max_entry_price: Option<f64>,
    pub entry_checks: EntryChecks,
    pub rules: FileRulesConfig,
}

/// Return measurement, margin, hedging, attribution, and cost assumptions.
#[derive(Debug, Clone)]
pub struct RiskConfig {
    pub return_basis: ReturnBasis,
    pub margin: MarginConfig,
    pub hedge_config: HedgeConfig,
    pub attribution_config: Option<AttributionConfig>,
    pub trading_costs: TradingCostConfig,
    pub capture_daily_marks: bool,
}

// ── Top-level command ─────────────────────────────────────────────────────────

/// A validated, typed application command to run a backtest.
///
/// Composed of five bounded sub-structures, each owning one concern.
/// Produced by the CLI/config layer after parsing and normalization.
/// Consumed by `cs_app::UseCaseFactory` to create a [`crate::BacktestUseCase`].
#[derive(Debug, Clone)]
pub struct RunBacktestCommand {
    pub period: BacktestPeriod,
    pub strategy: StrategySpec,
    pub execution: ExecutionSpec,
    pub filters: FilterSet,
    pub risk: RiskConfig,
}
