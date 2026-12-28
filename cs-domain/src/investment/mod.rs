//! Isolated layered investment-process domain contracts (`common → pure_signal → risk_target → allocation`).

pub mod allocation;
pub mod common;
pub mod pure_signal;
pub mod risk_target;

pub use allocation::{
    AllocationPolicy, DependenceMatrix, PortfolioAllocationReport, PortfolioAllocationResult,
    PortfolioRealizedMetrics, RebalanceCadence, RebalanceWeightRecord, SleeveAttribution,
    SleeveScreeningConfig, SleeveScreeningOutcome, SleeveSpec, SleeveWeight,
};
pub use common::{CalendarSeriesMode, CostStressSpec, TradeUnitSnapshot, UnitHygieneFlag, UnitLot};
pub use pure_signal::{
    CalendarBookSummary, CalendarReturnPoint, CostStressOutcome, HygieneAudit,
    HypothesisEvaluation, InferenceSummary, MechanismDistribution, PureSignalConfig,
    PureSignalReport, QuantileSummary, ReturnBasisKind, ReturnDistribution, UnitEconomics,
};
pub use risk_target::{
    BindingRegime, EntryOrdering, EquityCurvePoint, RiskEstimateSource, RiskResponseCurve,
    RiskResponsePoint, RiskTargetPolicy, SizedTradeRecord, SizingDecision, SkipReason,
    UnitRiskMeasure,
};
