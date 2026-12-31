//! Shared unit-lot, hygiene, cost-stress, and snapshot primitives for the portfolio layer.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};

use crate::datetime::EASTERN;
use crate::position::DailyMarkSnapshot;
use crate::value_objects::{StructureKind, TradeDirection};
use crate::CONTRACT_MULTIPLIER;

/// Minimum tradeable options lot (`contracts × multiplier`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UnitLot {
    pub contracts: u32,
    pub multiplier: i32,
}

impl UnitLot {
    /// Standard single equity option contract (`1 × 100`).
    pub const ONE_STANDARD: Self = Self {
        contracts: 1,
        multiplier: CONTRACT_MULTIPLIER,
    };

    /// Construct a validated lot with positive contract count and multiplier.
    pub fn new(contracts: u32, multiplier: i32) -> Result<Self, String> {
        if contracts == 0 {
            return Err("UnitLot contracts must be >= 1".to_string());
        }
        if multiplier <= 0 {
            return Err(format!("UnitLot multiplier must be > 0, got {multiplier}"));
        }
        Ok(Self {
            contracts,
            multiplier,
        })
    }

    /// Total underlying share equivalent (`contracts * multiplier`).
    ///
    /// Cannot overflow `i64` because `u32::MAX * i32::MAX < i64::MAX`.
    pub fn share_equivalent(&self) -> i64 {
        i64::from(self.contracts) * i64::from(self.multiplier)
    }
}

/// Explicit diagnostic flags marking trades excluded from canonical clean-unit metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitHygieneFlag {
    MissingMinCapital,
    BelowMinCapitalFloor,
    StaticArbViolation,
    ZeroDteExit,
    InvalidSpotOrTiming,
    NonFinitePnl,
}

impl UnitHygieneFlag {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MissingMinCapital => "missing_min_capital",
            Self::BelowMinCapitalFloor => "below_min_capital_floor",
            Self::StaticArbViolation => "static_arb_violation",
            Self::ZeroDteExit => "zero_dte_exit",
            Self::InvalidSpotOrTiming => "invalid_spot_or_timing",
            Self::NonFinitePnl => "non_finite_pnl",
        }
    }
}

/// Parametric transaction-cost stress scenario applied per leg-side and gross leg premium.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostStressSpec {
    pub label: String,
    pub commission_per_leg_side: Decimal,
    /// Fraction of gross leg premium charged as half-spread at entry and exit (e.g. `0.01` = 1%).
    pub half_spread_pct: f64,
}

impl CostStressSpec {
    /// Construct a validated cost-stress specification.
    pub fn new(
        label: impl Into<String>,
        commission_per_leg_side: Decimal,
        half_spread_pct: f64,
    ) -> Result<Self, String> {
        let label = label.into();
        if label.trim().is_empty() {
            return Err("CostStressSpec label must be non-empty".to_string());
        }
        if commission_per_leg_side < Decimal::ZERO {
            return Err(format!(
                "commission_per_leg_side must be >= 0, got {commission_per_leg_side}"
            ));
        }
        if !half_spread_pct.is_finite() || !(0.0..1.0).contains(&half_spread_pct) {
            return Err(format!(
                "half_spread_pct must be finite in [0, 1), got {half_spread_pct}"
            ));
        }
        Ok(Self {
            label,
            commission_per_leg_side,
            half_spread_pct,
        })
    }

    /// One rung per half-spread at the given commission, preceded by a cost-free `gross` rung
    /// when the commission is positive.
    pub fn ladder(
        commission_per_leg_side: Decimal,
        half_spread_pcts: &[f64],
    ) -> Result<Vec<Self>, String> {
        if half_spread_pcts.is_empty() {
            return Err("half_spread_pcts must be non-empty".to_string());
        }
        Self::rungs(commission_per_leg_side, half_spread_pcts)
            .into_iter()
            .map(|s| Self::new(s.label, s.commission_per_leg_side, s.half_spread_pct))
            .collect()
    }

    /// Standard five-rung spread sensitivity ladder.
    pub fn default_ladder() -> Vec<Self> {
        Self::rungs(dec!(0.65), &[0.0, 0.01, 0.02, 0.05])
    }

    /// Unvalidated rungs; `ladder` validates them.
    fn rungs(commission_per_leg_side: Decimal, half_spread_pcts: &[f64]) -> Vec<Self> {
        let gross = (commission_per_leg_side > Decimal::ZERO).then(|| Self {
            label: "gross".to_string(),
            commission_per_leg_side: Decimal::ZERO,
            half_spread_pct: 0.0,
        });
        let stressed = half_spread_pcts.iter().map(|&half_spread_pct| {
            // Display of the f64 rounds as the labels always have; `Decimal` would truncate.
            let commission = commission_per_leg_side.to_f64().unwrap_or(f64::NAN);
            let label = if half_spread_pct == 0.0 {
                format!("comm_{commission:.2}")
            } else {
                let pct = format!("{:.6}", half_spread_pct * 100.0);
                let pct = pct.trim_end_matches('0').trim_end_matches('.');
                let pct = if pct == "-0" { "0" } else { pct };
                format!("comm_{commission:.2}_hs_{pct}pct")
            };
            Self {
                label,
                commission_per_leg_side,
                half_spread_pct,
            }
        });
        gross.into_iter().chain(stressed).collect()
    }
}

/// Source provenance of a calendar-time return series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarSeriesMode {
    DailyMtm,
    CohortRealized,
    Mixed,
}

impl CalendarSeriesMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DailyMtm => "daily_mtm",
            Self::CohortRealized => "cohort_realized",
            Self::Mixed => "mixed",
        }
    }
}

/// An entry-time snapshot failed its structural invariants.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct EntrySnapshotError(pub String);

/// The strictly entry-observable view of one 1-contract trade: everything causal sizing may
/// read. It has no exit prices, P&L or post-entry capital, so look-ahead does not compile.
#[derive(Debug, Clone, PartialEq)]
pub struct EntryUnitSnapshot {
    pub trade_id: String,
    pub symbol: String,
    pub entry_time: DateTime<Utc>,
    /// Scheduled exit, known at entry.
    pub exit_time: DateTime<Utc>,
    pub entry_date: NaiveDate,
    pub exit_date: NaiveDate,
    pub hold_trading_days: u32,
    pub n_legs: usize,
    pub spot_at_entry: f64,
    /// Dollars per contract.
    pub entry_initial_margin: Option<Decimal>,
    /// Dollars per contract.
    pub theoretical_max_loss: Option<Decimal>,
    pub entry_static_arb_violation: bool,
    pub is_0dte_exit: bool,
    /// Dollars per contract.
    pub ex_ante_stress_loss: Option<f64>,
    pub entry_score: Option<f64>,
}

impl EntryUnitSnapshot {
    /// Validate identity, ordering and finite spot, margin, stress and score values.
    pub fn validate(&self) -> Result<(), EntrySnapshotError> {
        let id = &self.trade_id;
        let fail = |msg: String| Err(EntrySnapshotError(msg));
        if id.trim().is_empty() {
            return fail("trade_id must be non-empty".to_string());
        }
        if self.symbol.trim().is_empty() {
            return fail(format!("symbol must be non-empty for trade {id}"));
        }
        if self.exit_time < self.entry_time {
            return fail(format!("exit_time < entry_time for trade {id}"));
        }
        if self.exit_date < self.entry_date {
            return fail(format!("exit_date < entry_date for trade {id}"));
        }
        let expected_entry_date = self.entry_time.with_timezone(&EASTERN).date_naive();
        if self.entry_date != expected_entry_date {
            return fail(format!(
                "entry_date ({}) != entry_time ET date ({expected_entry_date}) for trade {id}",
                self.entry_date
            ));
        }
        let expected_exit_date = self.exit_time.with_timezone(&EASTERN).date_naive();
        if self.exit_date != expected_exit_date {
            return fail(format!(
                "exit_date ({}) != exit_time ET date ({expected_exit_date}) for trade {id}",
                self.exit_date
            ));
        }
        if let Some(m) = self.entry_initial_margin {
            if m < Decimal::ZERO {
                return fail(format!(
                    "entry_initial_margin must be >= 0 for trade {id}, got {m}"
                ));
            }
        }
        if self.hold_trading_days == 0 {
            return fail(format!("hold_trading_days must be >= 1 for trade {id}"));
        }
        if self.n_legs == 0 {
            return fail(format!("n_legs must be >= 1 for trade {id}"));
        }
        if !self.spot_at_entry.is_finite() || self.spot_at_entry <= 0.0 {
            return fail(format!(
                "spot_at_entry must be finite and > 0 for trade {id}, got {}",
                self.spot_at_entry
            ));
        }
        if let Some(stress) = self.ex_ante_stress_loss {
            if !stress.is_finite() || stress < 0.0 {
                return fail(format!(
                    "ex_ante_stress_loss must be finite and >= 0 for trade {id}, got {stress}"
                ));
            }
        }
        if let Some(score) = self.entry_score {
            if !score.is_finite() {
                return fail(format!(
                    "entry_score must be finite for trade {id}, got {score}"
                ));
            }
        }
        Ok(())
    }
}

/// Self-contained 1-contract trade snapshot used as the input contract for portfolio stages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeUnitSnapshot {
    pub trade_id: String,
    pub signal_name: String,
    pub vehicle_id: String,
    pub symbol: String,
    pub structure_kind: StructureKind,
    pub direction: TradeDirection,
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub entry_date: NaiveDate,
    pub exit_date: NaiveDate,
    pub hold_trading_days: u32,
    pub n_legs: usize,
    pub spot_at_entry: f64,
    pub atm_iv_front: Option<f64>,
    pub entry_net_cost: Decimal,
    pub gross_leg_premium_entry: Option<Decimal>,
    pub gross_leg_premium_exit: Option<Decimal>,
    pub capital_required_val: Option<Decimal>,
    /// Entry-time-only initial margin floor (never populated from post-entry BPR peaks or post-entry
    /// hedge rebalances). Stage 2 causal sizing and BPR reservation use this field to prevent look-ahead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_initial_margin: Option<Decimal>,
    pub theoretical_max_loss: Option<Decimal>,
    pub hedge_capital: Option<Decimal>,
    pub gross_pnl: Decimal,
    pub trading_costs: Decimal,
    pub net_pnl: Decimal,
    pub hedge_pnl: Option<Decimal>,
    pub total_pnl_with_hedge: Option<Decimal>,
    pub has_static_arb_violation: bool,
    /// Entry-time-only static-arbitrage violation flag (never derived from exit prices or exit P&L).
    #[serde(default)]
    pub entry_static_arb_violation: bool,
    pub is_0dte_exit: bool,
    pub is_pure_print: bool,
    pub ex_ante_stress_loss: Option<f64>,
    pub entry_score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_marks: Option<Vec<DailyMarkSnapshot>>,
}

impl TradeUnitSnapshot {
    /// The strictly entry-observable part of this snapshot.
    pub fn to_entry_snapshot(&self) -> EntryUnitSnapshot {
        EntryUnitSnapshot {
            trade_id: self.trade_id.clone(),
            symbol: self.symbol.clone(),
            entry_time: self.entry_time,
            exit_time: self.exit_time,
            entry_date: self.entry_date,
            exit_date: self.exit_date,
            hold_trading_days: self.hold_trading_days,
            n_legs: self.n_legs,
            spot_at_entry: self.spot_at_entry,
            entry_initial_margin: self.entry_initial_margin,
            theoretical_max_loss: self.theoretical_max_loss,
            entry_static_arb_violation: self.entry_static_arb_violation,
            is_0dte_exit: self.is_0dte_exit,
            ex_ante_stress_loss: self.ex_ante_stress_loss,
            entry_score: self.entry_score,
        }
    }

    /// Validate structural invariants (identity, ordering, finite spot/IV/stress values).
    pub fn validate(&self) -> Result<(), String> {
        self.to_entry_snapshot().validate().map_err(|e| e.0)?;
        if self.signal_name.trim().is_empty() {
            return Err(format!(
                "signal_name must be non-empty for trade {}",
                self.trade_id
            ));
        }
        if self.vehicle_id.trim().is_empty() {
            return Err(format!(
                "vehicle_id must be non-empty for trade {}",
                self.trade_id
            ));
        }
        if let Some(iv) = self.atm_iv_front {
            if !iv.is_finite() || iv <= 0.0 {
                return Err(format!(
                    "atm_iv_front must be finite and > 0 for trade {}, got {iv}",
                    self.trade_id
                ));
            }
        }
        if let Some(marks) = &self.daily_marks {
            let mut prev_date: Option<NaiveDate> = None;
            for mark in marks {
                mark.validate()
                    .map_err(|e| format!("trade {}: {e}", self.trade_id))?;
                if let Some(prev) = prev_date {
                    if mark.date <= prev {
                        return Err(format!(
                            "daily_marks dates must be strictly increasing for trade {}: {} <= {}",
                            self.trade_id, mark.date, prev
                        ));
                    }
                }
                prev_date = Some(mark.date);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    #[test]
    fn ladder_matches_the_default_and_labels_rungs() {
        assert_eq!(
            CostStressSpec::ladder(dec!(0.65), &[0.0, 0.01, 0.02, 0.05]),
            Ok(CostStressSpec::default_ladder())
        );
        let labels = |comm, pcts: &[f64]| -> Vec<String> {
            CostStressSpec::ladder(comm, pcts)
                .unwrap()
                .into_iter()
                .map(|s| s.label)
                .collect()
        };
        assert_eq!(labels(Decimal::ZERO, &[0.005]), ["comm_0.00_hs_0.5pct"]);
        assert_eq!(
            labels(dec!(0.65), &[0.005]),
            ["gross", "comm_0.65_hs_0.5pct"]
        );
    }

    #[test]
    fn ladder_rejects_invalid_inputs() {
        assert!(CostStressSpec::ladder(dec!(0.65), &[]).is_err());
        assert!(CostStressSpec::ladder(dec!(-0.01), &[0.0]).is_err());
        for hs in [f64::NAN, f64::INFINITY, -0.01, 1.0] {
            assert!(CostStressSpec::ladder(dec!(0.65), &[hs]).is_err(), "{hs}");
        }
    }

    #[test]
    fn unit_lot_validation_and_share_equivalent() {
        assert_eq!(UnitLot::ONE_STANDARD.share_equivalent(), 100);
        assert!(UnitLot::new(0, 100).is_err());
        assert!(UnitLot::new(1, 0).is_err());
        assert!(UnitLot::new(1, -100).is_err());
        let lot = UnitLot::new(3, 100).unwrap();
        assert_eq!(lot.share_equivalent(), 300);
        assert_eq!(
            UnitLot::new(u32::MAX, i32::MAX).unwrap().share_equivalent(),
            i64::from(u32::MAX) * i64::from(i32::MAX)
        );
    }

    #[test]
    fn cost_stress_spec_validation_and_default_ladder() {
        assert!(CostStressSpec::new("", dec!(0.65), 0.0).is_err());
        assert!(CostStressSpec::new("bad_comm", dec!(-0.01), 0.0).is_err());
        assert!(CostStressSpec::new("bad_hs_neg", dec!(0.65), -0.01).is_err());
        assert!(CostStressSpec::new("bad_hs_one", dec!(0.65), 1.0).is_err());
        assert!(CostStressSpec::new("bad_hs_nan", dec!(0.65), f64::NAN).is_err());

        let ladder = CostStressSpec::default_ladder();
        assert_eq!(ladder.len(), 5);
        assert_eq!(ladder[0].label, "gross");
        assert_eq!(ladder[4].half_spread_pct, 0.05);
    }

    #[test]
    fn trade_unit_snapshot_validation() {
        use chrono::TimeZone;
        let entry = Utc.with_ymd_and_hms(2025, 8, 1, 14, 30, 0).unwrap();
        let exit = Utc.with_ymd_and_hms(2025, 8, 5, 19, 55, 0).unwrap();
        let base = TradeUnitSnapshot {
            trade_id: "t1".to_string(),
            signal_name: "earnings_pre".to_string(),
            vehicle_id: "straddle-short".to_string(),
            symbol: "AAPL".to_string(),
            structure_kind: StructureKind::Straddle,
            direction: TradeDirection::Short,
            entry_time: entry,
            exit_time: exit,
            entry_date: entry.date_naive(),
            exit_date: exit.date_naive(),
            hold_trading_days: 3,
            n_legs: 2,
            spot_at_entry: 200.0,
            atm_iv_front: Some(0.40),
            entry_net_cost: dec!(-800),
            gross_leg_premium_entry: Some(dec!(800)),
            gross_leg_premium_exit: Some(dec!(500)),
            capital_required_val: Some(dec!(2500)),
            entry_initial_margin: Some(dec!(2200)),
            theoretical_max_loss: None,
            hedge_capital: None,
            gross_pnl: dec!(300),
            trading_costs: dec!(5),
            net_pnl: dec!(295),
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            has_static_arb_violation: false,
            entry_static_arb_violation: false,
            is_0dte_exit: false,
            is_pure_print: true,
            ex_ante_stress_loss: Some(1200.0),
            entry_score: Some(1.5),
            daily_marks: Some(vec![
                DailyMarkSnapshot {
                    date: NaiveDate::from_ymd_opt(2025, 8, 1).unwrap(),
                    spot: 200.0,
                    option_mark_value: dec!(-800),
                    hedge_cum_pnl: dec!(0),
                    daily_mtm_pnl: dec!(0),
                    option_daily_mtm_pnl: Some(dec!(0)),
                    bpr_required: Some(dec!(2500)),
                },
                DailyMarkSnapshot {
                    date: NaiveDate::from_ymd_opt(2025, 8, 4).unwrap(),
                    spot: 201.0,
                    option_mark_value: dec!(-650),
                    hedge_cum_pnl: dec!(0),
                    daily_mtm_pnl: dec!(150),
                    option_daily_mtm_pnl: Some(dec!(150)),
                    bpr_required: Some(dec!(2400)),
                },
            ]),
        };
        assert!(base.validate().is_ok());

        let mut bad = base.clone();
        bad.hold_trading_days = 0;
        assert!(bad.validate().is_err());

        let mut bad = base.clone();
        bad.n_legs = 0;
        assert!(bad.validate().is_err());

        let mut bad = base.clone();
        bad.entry_score = Some(f64::NAN);
        assert!(bad.validate().is_err());

        let mut bad = base.clone();
        bad.entry_date = NaiveDate::from_ymd_opt(2025, 7, 31).unwrap();
        assert!(bad.validate().is_err());

        let mut bad = base.clone();
        bad.exit_date = NaiveDate::from_ymd_opt(2025, 8, 6).unwrap();
        assert!(bad.validate().is_err());

        let mut bad = base.clone();
        bad.daily_marks.as_mut().unwrap()[1].date = NaiveDate::from_ymd_opt(2025, 8, 1).unwrap();
        assert!(bad.validate().is_err());

        let mut bad = base.clone();
        bad.entry_initial_margin = Some(dec!(-100));
        assert!(bad.validate().is_err());

        let mut bad = base;
        bad.daily_marks.as_mut().unwrap()[0].spot = -1.0;
        assert!(bad.validate().is_err());
    }

    #[test]
    fn calendar_series_mode_serde_roundtrip() {
        for mode in [
            CalendarSeriesMode::DailyMtm,
            CalendarSeriesMode::CohortRealized,
            CalendarSeriesMode::Mixed,
        ] {
            let json = serde_json::to_string(&mode).unwrap();
            let parsed: CalendarSeriesMode = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, mode);
        }
    }

    #[test]
    fn entry_snapshot_validates_and_rejects_each_malformed_field() {
        let at = Utc.with_ymd_and_hms(2025, 8, 4, 19, 55, 0).unwrap();
        let good = EntryUnitSnapshot {
            trade_id: "a".to_string(),
            symbol: "A".to_string(),
            entry_time: at,
            exit_time: at + Duration::days(1),
            entry_date: at.date_naive(),
            exit_date: at.date_naive().succ_opt().unwrap(),
            hold_trading_days: 1,
            n_legs: 2,
            spot_at_entry: 100.0,
            entry_initial_margin: Some(dec!(500)),
            theoretical_max_loss: None,
            entry_static_arb_violation: false,
            is_0dte_exit: false,
            ex_ante_stress_loss: Some(1.0),
            entry_score: Some(1.0),
        };
        assert_eq!(good.validate(), Ok(()));
        let breaks: [fn(&mut EntryUnitSnapshot); 10] = [
            |s| s.trade_id.clear(),
            |s| s.symbol.clear(),
            |s| s.exit_time = s.entry_time - Duration::days(1),
            |s| s.entry_date = s.entry_date.pred_opt().unwrap(),
            |s| s.hold_trading_days = 0,
            |s| s.n_legs = 0,
            |s| s.spot_at_entry = f64::NAN,
            |s| s.entry_initial_margin = Some(dec!(-1)),
            |s| s.ex_ante_stress_loss = Some(-1.0),
            |s| s.entry_score = Some(f64::INFINITY),
        ];
        for (i, brk) in breaks.iter().enumerate() {
            let mut bad = good.clone();
            brk(&mut bad);
            assert!(bad.validate().is_err(), "case {i}");
        }
    }
}
