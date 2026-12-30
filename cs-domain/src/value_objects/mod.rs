//! Domain value objects.

mod enrichment;
mod fill;
mod market_data;
mod money;
mod pricing_conditions;
mod primitives;
mod structure_spec;
mod timing;
mod volatility;

pub use enrichment::{count_degraded_enrichments, count_degraded_trades, EnrichmentDegradation};
pub use fill::{DensityFill, FillPolicy, LegSources, PriceSource};
pub use market_data::{EquityBar, OptionBar, SpotPrice};
pub use money::{decimal_to_f64, PerContract, PerShare, Strike};
pub use pricing_conditions::{
    CalendarArbPolicy, ConditionPricingConfig, DeepItmPolicy, MissingQuotePolicy,
    PricingConditionTag,
};
pub use primitives::{CallPut, FailureReason, TradeDirection, ValidationError};
pub use structure_spec::{
    LegSpec, LegStrikeSpec, StructureKind, SurfaceFeatureSnapshot, WingSide, WingWidthSpec,
};
pub use timing::{EarningsTime, TimingConfig};
pub use volatility::{AtmIvConfig, AtmIvObservation, AtmMethod, HvConfig, IvInterpolationMethod};
