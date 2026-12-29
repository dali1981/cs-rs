//! CLI argument definitions using flattened groups
//!
//! This module provides a modular approach to CLI arguments by grouping
//! related arguments into separate structs and using #[command(flatten)]
//! to compose them into command-specific argument structures.

#[cfg(feature = "experimental-cli")]
pub mod analyze;
#[cfg(feature = "experimental-cli")]
pub mod atm_iv;
pub mod attribution;
pub mod backtest;
pub mod common;
pub mod common_run;
pub mod data_source;
#[cfg(feature = "experimental-cli")]
pub mod earnings;
pub mod hedging;
pub mod investment;
pub mod market_cap;
pub mod matrix;
pub mod metrics;
#[cfg(feature = "experimental-cli")]
pub mod price;
pub mod rules;
pub mod selection;
pub mod strategy;
pub mod timing;

// CLI wrapper types with ValueEnum (convert to domain types)
pub mod earnings_source;
pub mod hedge_strategy;
pub mod iv_ratio_basis;
pub mod option_type;
pub mod pricing_model;
#[cfg(feature = "experimental-cli")]
pub mod pricing_study;
pub mod return_basis;
pub mod selection_type;
pub mod spread_type;
pub mod strike_match_mode;
pub mod timing_strategy;

#[cfg(feature = "experimental-cli")]
pub use analyze::AnalyzeArgs;
#[cfg(feature = "experimental-cli")]
pub use atm_iv::AtmIvArgs;
pub use attribution::AttributionArgs;
pub use backtest::BacktestArgs;
pub use common::GlobalArgs;
pub use common_run::CommonRunArgs;
pub use data_source::DataSourceArg;
#[cfg(feature = "experimental-cli")]
pub use earnings::EarningsAnalysisArgs;
pub use hedging::HedgingArgs;
pub use investment::{AllocateArgs, EvaluateArgs, RiskSweepArgs};
pub use matrix::MatrixArgs;
pub use metrics::MetricsArgs;
#[cfg(feature = "experimental-cli")]
pub use price::PriceArgs;
pub use rules::RulesArgs;
pub use selection::SelectionArgs;
pub use strategy::StrategyArgs;
pub use timing::TimingArgs;

// Re-export wrapper types
pub use earnings_source::EarningsSourceArg;
pub use hedge_strategy::{HedgeCapitalBasisArg, HedgeDeltaModeArg, HedgeStrategyArg};
pub use iv_ratio_basis::IvRatioBasisArg;
pub use option_type::OptionTypeArg;
pub use pricing_model::{
    CalendarArbPolicyArg, DeepItmPolicyArg, FillPolicyArg, MissingQuotePolicyArg, PricingModelArg,
    VolModelArg,
};
#[cfg(feature = "experimental-cli")]
pub use pricing_study::PricingStudyArgs;
pub use return_basis::ReturnBasisArg;
pub use selection_type::SelectionTypeArg;
pub use spread_type::SpreadTypeArg;
pub use strike_match_mode::StrikeMatchModeArg;
pub use timing_strategy::TimingStrategyArg;
