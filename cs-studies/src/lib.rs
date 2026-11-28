//! Standalone empirical pricing studies and ATM implied-volatility time-series pipelines.
//!
//! Depends on `cs-domain`, `cs-analytics`, `cs-pricing`, and `polars`, with zero dependency on `cs-backtest`.

pub mod atm_iv_use_case;
pub mod minute_aligned_iv_use_case;
pub mod pricing_study;

pub use atm_iv_use_case::{GenerateIvTimeSeriesUseCase, IvTimeSeriesError, IvTimeSeriesResult};
pub use minute_aligned_iv_use_case::{
    MinuteAlignedIvError, MinuteAlignedIvResult, MinuteAlignedIvUseCase,
};
