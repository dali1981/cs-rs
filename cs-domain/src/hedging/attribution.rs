//! P&L attribution snapshot times, volatility source and configuration.

use chrono::NaiveTime;

use serde::{Deserialize, Serialize};

// =============================================================================
// Attribution Configuration
// =============================================================================

/// Snapshot timing configuration for P&L attribution.
///
/// # Market-Data Bar-Close Clock Convention
///
/// Polygon/IB 1-minute equity and option bars are stamped with the bar's
/// **start** minute (`[t, t + 1m)`) and close at `t + 1m`. Because regular
/// trading hours begin at `09:30:00 ET`, the first regular-session 1-minute bar
/// covers `[09:30:00, 09:31:00)` and does not close until `09:31:00 ET`.
/// Querying `09:30:00 ET` therefore precedes every closed regular-session bar
/// and fails (`NotFound`) on every trading day. At `16:00:00 ET` on expiration
/// day, time-to-expiry (`years_to_market_close_expiry`) reaches `0.0`.
///
/// Accordingly, [`SnapshotTimes::OpenClose`] defaults to `09:35:00 ET` /
/// `15:55:00 ET` and [`SnapshotTimes::CloseOnly`] defaults to `15:55:00 ET`.
/// Snapshots are queried at the exact configured timestamps with no silent
/// minute substitution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum SnapshotTimes {
    /// Default regular-session open (`09:35:00 ET`) and close (`15:55:00 ET`)
    /// aligned to closed 1-minute bar availability and pre-expiry Greeks.
    #[default]
    OpenClose,
    /// End-of-day only (`15:55:00 ET`, cheaper, less accurate)
    CloseOnly,
    /// Explicit custom `(hour, minute)` clock times in Eastern Time
    Custom {
        open_hour: u32,
        open_minute: u32,
        close_hour: u32,
        close_minute: u32,
    },
}

impl SnapshotTimes {
    /// Default open snapshot hour in Eastern Time (`09:35 ET`).
    pub const DEFAULT_OPEN_HOUR: u32 = 9;
    /// Default open snapshot minute in Eastern Time (`09:35 ET`).
    pub const DEFAULT_OPEN_MINUTE: u32 = 35;
    /// Default close snapshot hour in Eastern Time (`15:55 ET`).
    pub const DEFAULT_CLOSE_HOUR: u32 = 15;
    /// Default close snapshot minute in Eastern Time (`15:55 ET`).
    pub const DEFAULT_CLOSE_MINUTE: u32 = 55;

    /// Resolve the exact `(open_time, close_time)` in Eastern Time.
    ///
    /// Returns `Err` if a [`SnapshotTimes::Custom`] variant specifies an
    /// invalid wall-clock hour or minute.
    pub fn eastern_times(&self) -> Result<(NaiveTime, NaiveTime), String> {
        let (open_h, open_m, close_h, close_m) = match self {
            Self::OpenClose => (
                Self::DEFAULT_OPEN_HOUR,
                Self::DEFAULT_OPEN_MINUTE,
                Self::DEFAULT_CLOSE_HOUR,
                Self::DEFAULT_CLOSE_MINUTE,
            ),
            Self::CloseOnly => (
                Self::DEFAULT_CLOSE_HOUR,
                Self::DEFAULT_CLOSE_MINUTE,
                Self::DEFAULT_CLOSE_HOUR,
                Self::DEFAULT_CLOSE_MINUTE,
            ),
            Self::Custom {
                open_hour,
                open_minute,
                close_hour,
                close_minute,
            } => (*open_hour, *open_minute, *close_hour, *close_minute),
        };

        let open = NaiveTime::from_hms_opt(open_h, open_m, 0).ok_or_else(|| {
            format!("invalid attribution open snapshot time {open_h:02}:{open_m:02} ET")
        })?;
        let close = NaiveTime::from_hms_opt(close_h, close_m, 0).ok_or_else(|| {
            format!("invalid attribution close snapshot time {close_h:02}:{close_m:02} ET")
        })?;

        Ok((open, close))
    }
}

/// Volatility source for Greeks recomputation in attribution
///
/// Similar to DeltaComputation but specifically for P&L attribution analysis.
/// Determines how Greeks are recomputed when collecting daily snapshots.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case", tag = "mode")]
#[derive(Default)]
pub enum VolatilitySource {
    /// Use IV at trade entry (fixed throughout holding period)
    EntryIV,

    /// Use Historical Volatility at trade entry
    EntryHV {
        /// Lookback window in days
        window: u32,
    },

    /// Recompute from current market IV surface (most accurate)
    #[default]
    CurrentMarketIV,

    /// Recompute HV at each snapshot
    CurrentHV {
        /// Lookback window in days
        window: u32,
    },

    /// Use historical average IV over lookback period
    HistoricalAverageIV {
        /// Lookback period in days
        lookback_days: u32,
    },
}

/// Configuration for P&L attribution computation.
///
/// Controls how daily position snapshots are collected and Greeks are
/// recomputed for daily P&L attribution analysis. Snapshots are queried at the
/// exact Eastern Time timestamps resolved by [`SnapshotTimes::eastern_times`]
/// (default `09:35:00 ET` / `15:55:00 ET` for [`SnapshotTimes::OpenClose`],
/// aligned to Polygon/IB 1-minute bar-close availability).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttributionConfig {
    /// Whether to compute attribution (adds overhead)
    pub enabled: bool,

    /// Volatility source for Greeks recomputation
    #[serde(default)]
    pub vol_source: VolatilitySource,

    /// Snapshot times configuration
    #[serde(default)]
    pub snapshot_times: SnapshotTimes,
}

impl Default for AttributionConfig {
    fn default() -> Self {
        Self {
            enabled: false, // Opt-in
            vol_source: VolatilitySource::CurrentMarketIV,
            snapshot_times: SnapshotTimes::OpenClose,
        }
    }
}

impl AttributionConfig {
    /// Validate attribution settings before a run begins.
    ///
    /// Rejects invalid snapshot times, unimplemented volatility sources, and
    /// historical-volatility lookback windows shorter than 2 days.
    pub fn validate(&self) -> Result<(), String> {
        if !self.enabled {
            return Ok(());
        }
        self.snapshot_times.eastern_times()?;
        match &self.vol_source {
            VolatilitySource::EntryIV | VolatilitySource::CurrentMarketIV => Ok(()),
            VolatilitySource::EntryHV { window } | VolatilitySource::CurrentHV { window } => {
                if *window < 2 {
                    Err(format!(
                        "attribution hv_window must be at least 2 days (got {window})"
                    ))
                } else {
                    Ok(())
                }
            }
            VolatilitySource::HistoricalAverageIV { lookback_days } => Err(format!(
                "HistoricalAverageIV is not supported for attribution (lookback: {lookback_days}); \
                 use entry_iv, entry_hv, current_market_iv, or current_hv"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_times_resolve_explicit_bar_aligned_clock() {
        let (open, close) = SnapshotTimes::OpenClose.eastern_times().unwrap();
        assert_eq!(open, NaiveTime::from_hms_opt(9, 35, 0).unwrap());
        assert_eq!(close, NaiveTime::from_hms_opt(15, 55, 0).unwrap());

        let (close_open, close_close) = SnapshotTimes::CloseOnly.eastern_times().unwrap();
        assert_eq!(close_open, NaiveTime::from_hms_opt(15, 55, 0).unwrap());
        assert_eq!(close_close, NaiveTime::from_hms_opt(15, 55, 0).unwrap());

        let custom = SnapshotTimes::Custom {
            open_hour: 9,
            open_minute: 45,
            close_hour: 15,
            close_minute: 30,
        };
        assert_eq!(
            custom.eastern_times().unwrap(),
            (
                NaiveTime::from_hms_opt(9, 45, 0).unwrap(),
                NaiveTime::from_hms_opt(15, 30, 0).unwrap(),
            )
        );

        let invalid = SnapshotTimes::Custom {
            open_hour: 25,
            open_minute: 0,
            close_hour: 15,
            close_minute: 55,
        };
        assert!(invalid.eastern_times().is_err());
    }
}
