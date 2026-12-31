//! Discrete 100-multiplier position sizing and strictly causal ex-ante unit risk estimation.

pub mod position_sizer;
pub mod unit_risk;

pub use position_sizer::{
    scale_trading_costs_with_calculator, stress_round_trip_cost_for_contracts,
    validate_policy_and_risk_measure, PositionSizer, SizingBudgetContext,
};
pub use unit_risk::{
    compute_entry_min_capital_floor, compute_expected_move_100x, compute_min_capital_floor,
    entry_hygiene_flags_for_snapshot, entry_snapshot_from_prepared, hygiene_flags_for_snapshot,
    unit_snapshot_from_structured_result, ClosedUnitReturn, PreparedEntrySnapshotInput,
    UnitRiskEstimate, UnitRiskEstimator,
};
