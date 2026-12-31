//! Isolated layered portfolio domain contracts (`common → pure_signal → risk_target → allocation`).

pub mod allocation;
pub mod common;
pub mod pure_signal;
pub mod risk_target;

pub use allocation::{
    AllocationPolicy, DependenceMatrix, PortfolioAllocationReport, PortfolioAllocationResult,
    PortfolioRealizedMetrics, RebalanceCadence, RebalanceWeightRecord, StrategyAttribution,
    StrategyScreeningConfig, StrategyScreeningOutcome, StrategySpec, StrategyWeight,
    DEFAULT_CVAR_ALPHA, DEFAULT_CVAR_MAX_LOSS, DEFAULT_MV_RISK_AVERSION,
};
pub use common::{
    CalendarSeriesMode, CostStressSpec, EntrySnapshotError, EntryUnitSnapshot, TradeUnitSnapshot,
    UnitHygieneFlag, UnitLot,
};
pub use pure_signal::{
    CalendarBookSummary, CalendarReturnPoint, CostStressOutcome, HygieneAudit,
    HypothesisEvaluation, InferenceSummary, MechanismDistribution, PureSignalConfig,
    PureSignalReport, QuantileSummary, ReturnBasisKind, ReturnDistribution, UnitEconomics,
    DEFAULT_MIN_CAPITAL_FLOOR_F64,
};
pub use risk_target::{
    BindingRegime, EntryOrdering, EquityCurvePoint, RiskEstimateSource, RiskResponseCurve,
    RiskResponsePoint, RiskTargetPolicy, SizedTradeRecord, SizingDecision, SkipReason,
    UnitRiskMeasure, UnresolvedExitRecord, DEFAULT_ASSUMED_PAIRWISE_CORR,
    DEFAULT_BPR_SINGLE_TRADE_MIN_PCT, DEFAULT_BPR_SINGLE_TRADE_RATIO, DEFAULT_MAX_BPR_UTILIZATION,
    DEFAULT_MAX_SINGLE_TRADE_BPR_PCT, DEFAULT_OPEN_RISK_MULTIPLIER,
    DEFAULT_ROLLING_VOL_MIN_CLOSED_TRADES, DEFAULT_ROLLING_VOL_WINDOW,
    DEFAULT_STRESS_TO_SIGMA_DIVISOR,
};
