use chrono::{DateTime, Utc};
use cs_analytics::IVSurface;
use cs_domain::strike_selection::{ExpirationCriteria, ExpirySchedule, SelectionError};
use cs_domain::{CompositeTrade, EarningsEvent, SpotPrice};

use crate::rules::RuleEvaluator;
use crate::selection::StrikeSelector;
use crate::timing::TimingStrategy;

/// Context passed to a strategy to decide WHAT to trade.
///
/// Contains ONLY market facts and event metadata — no pricing model,
/// no fill policy, no hedge config, no backtest config, no repositories.
///
/// Construction via [`StrategyContext::new`] or [`StrategyContext::with_expiries`]
/// is the single shared boundary that pairs exit-horizon tightening with named
/// per-slot [`ExpirySchedule`] rules.
pub struct StrategyContext<'a> {
    pub event: &'a EarningsEvent,
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub spot: &'a SpotPrice,
    pub surface: &'a IVSurface,
    /// Expiration criteria already tightened at construction so every selected
    /// leg satisfies `expiry - exit_date >= min_exit_dte` and remains unexpired
    /// at `exit_time`.
    pub criteria: ExpirationCriteria,
    /// Structure-agnostic named expiry rules (each carrying its own entry/exit bounds).
    pub expiries: ExpirySchedule,
    // Prevents struct-literal construction that would bypass exit-horizon tightening.
    _sealed: (),
}

impl<'a> StrategyContext<'a> {
    /// Construct a `StrategyContext`, deriving a two-slot `ExpirySchedule` from
    /// legacy `criteria` and tightening `criteria` against `exit_time`.
    pub fn new(
        event: &'a EarningsEvent,
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
        spot: &'a SpotPrice,
        surface: &'a IVSurface,
        criteria: &ExpirationCriteria,
    ) -> Self {
        Self::with_expiries(
            event,
            entry_time,
            exit_time,
            spot,
            surface,
            criteria,
            ExpirySchedule::from_legacy_criteria(criteria),
        )
    }

    /// Construct a `StrategyContext` with an explicit structure-agnostic `ExpirySchedule`.
    pub fn with_expiries(
        event: &'a EarningsEvent,
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
        spot: &'a SpotPrice,
        surface: &'a IVSurface,
        criteria: &ExpirationCriteria,
        expiries: ExpirySchedule,
    ) -> Self {
        let ref_date = surface
            .as_of_time()
            .date_naive()
            .min(entry_time.date_naive());
        let criteria = criteria.tightened_for_exit(ref_date, exit_time);
        Self {
            event,
            entry_time,
            exit_time,
            spot,
            surface,
            criteria,
            expiries,
            _sealed: (),
        }
    }
}

/// Post-pricing trade-level entry metrics checked by a strategy.
#[derive(Debug, Clone, Copy)]
pub struct EntryMetrics {
    pub success: bool,
    pub iv_ratio_entry: Option<f64>,
}

/// Reason a strategy rejected a candidate trade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrategyRejection {
    pub reason: &'static str,
    pub details: String,
    pub phase: &'static str,
}

/// Pure options strategy definition.
///
/// Completely independent of pricing assumptions, fill policies, hedging,
/// transaction costs, margin/BPR, and backtest execution loops.
pub trait OptionsStrategy: Send + Sync {
    /// The concrete option structure produced (e.g., CalendarSpread, LongStraddle).
    type Trade: CompositeTrade + Clone + Send + Sync;

    /// Strategy identity (e.g. "calendar_spread", "long_straddle").
    fn name(&self) -> &'static str;

    /// WHEN: entry/exit schedule relative to events.
    fn timing(&self) -> &TimingStrategy;

    /// WHETHER: pre-trade event and market rules.
    fn rules(&self) -> &RuleEvaluator;

    /// WHAT: select strikes/expirations from spot + IV surface.
    fn select_trade(
        &self,
        ctx: &StrategyContext<'_>,
        selector: &dyn StrikeSelector,
    ) -> Result<Self::Trade, SelectionError>;

    /// Structural validation on the selected legs (e.g., max DTE for straddles).
    fn validate_structure(
        &self,
        _trade: &Self::Trade,
        _ctx: &StrategyContext<'_>,
    ) -> Result<(), StrategyRejection> {
        Ok(())
    }

    /// Optional post-pricing trade-level signal check (e.g., calendar traded-leg min_iv_ratio).
    fn check_entry_metrics(&self, _metrics: &EntryMetrics) -> Result<(), StrategyRejection> {
        Ok(())
    }
}
