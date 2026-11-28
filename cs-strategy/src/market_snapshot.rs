//! Point-in-time market snapshot (spot, IV surface, and option chain) for trade selection and rule evaluation.

use cs_analytics::IVSurface;
use cs_domain::{OptionBar, SpotPrice};

/// Prepared market data for trade selection and market-rule evaluation
pub struct PreparedData {
    pub spot: SpotPrice,
    pub surface: IVSurface,
    pub entry_chain: Vec<OptionBar>,
}

/// Canonical alias for point-in-time market snapshot.
pub type MarketSnapshot = PreparedData;
