//! Provenance flags for optional enrichments that failed or ran partially.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Diagnostic tag recorded on a completed trade when an optional enrichment
/// (BPR timeline, daily P&L attribution, or daily MTM marks) failed or skipped
/// part of the holding period (APP-13, SPEC-trustworthy-results R2/R6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnrichmentDegradation {
    BprTimelineFailed,
    BprTimelinePartial,
    AttributionFailed,
    AttributionPartial,
    DailyMarksFailed,
    DailyMarksPartial,
}

impl EnrichmentDegradation {
    /// Canonical snake_case representation for tables and exports.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::BprTimelineFailed => "bpr_timeline_failed",
            Self::BprTimelinePartial => "bpr_timeline_partial",
            Self::AttributionFailed => "attribution_failed",
            Self::AttributionPartial => "attribution_partial",
            Self::DailyMarksFailed => "daily_marks_failed",
            Self::DailyMarksPartial => "daily_marks_partial",
        }
    }
}

impl fmt::Display for EnrichmentDegradation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Count how many trades recorded each enrichment degradation tag.
pub fn count_degraded_enrichments<'a>(
    tag_sets: impl IntoIterator<Item = &'a BTreeSet<EnrichmentDegradation>>,
) -> BTreeMap<EnrichmentDegradation, usize> {
    let mut counts = BTreeMap::new();
    for tags in tag_sets {
        for &tag in tags {
            *counts.entry(tag).or_insert(0) += 1;
        }
    }
    counts
}

/// Count how many trades recorded at least one enrichment degradation tag.
pub fn count_degraded_trades<'a>(
    tag_sets: impl IntoIterator<Item = &'a BTreeSet<EnrichmentDegradation>>,
) -> usize {
    tag_sets.into_iter().filter(|tags| !tags.is_empty()).count()
}
