//! Margin and buying-power-reduction (BPR) timeline computation.

pub mod bpr;

pub use bpr::{build_bpr_timeline, BprPricingContext, BprTimelineOutput, HasBprTimeline};
