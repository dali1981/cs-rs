//! Chronological replay schedule for cached `TradeUnitSnapshot` streams.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use cs_domain::datetime::EASTERN;
use cs_domain::portfolio::{EntryUnitSnapshot, TradeUnitSnapshot};
use cs_domain::TradingCalendar;

/// Exits, entries and calendar days of a known set of trades, in chronological order.
pub(crate) struct SnapshotSchedule<'a> {
    exits: BTreeMap<DateTime<Utc>, Vec<String>>,
    entries: BTreeMap<DateTime<Utc>, BTreeMap<String, Vec<EntryUnitSnapshot>>>,
    /// Full snapshots by trade id (ids are unique across a replay; callers check it).
    snapshots: BTreeMap<&'a str, &'a TradeUnitSnapshot>,
    timestamps: BTreeMap<NaiveDate, BTreeSet<DateTime<Utc>>>,
    dates: BTreeSet<NaiveDate>,
}

impl<'a> SnapshotSchedule<'a> {
    pub(crate) fn from_single_strategy(
        strategy_id: &str,
        snapshots: &'a [TradeUnitSnapshot],
    ) -> Self {
        Self::from_strategy_streams([(strategy_id, snapshots)])
    }

    pub(crate) fn from_strategy_streams<'s>(
        streams: impl IntoIterator<Item = (&'s str, &'a [TradeUnitSnapshot])>,
    ) -> Self {
        let mut schedule = Self {
            exits: BTreeMap::new(),
            entries: BTreeMap::new(),
            snapshots: BTreeMap::new(),
            timestamps: BTreeMap::new(),
            dates: BTreeSet::new(),
        };
        let mut bounds: Option<(NaiveDate, NaiveDate)> = None;
        for (strategy_id, snapshots) in streams {
            for snap in snapshots {
                schedule
                    .entries
                    .entry(snap.entry_time)
                    .or_default()
                    .entry(strategy_id.to_string())
                    .or_default()
                    .push(snap.to_entry_snapshot());
                schedule.snapshots.insert(snap.trade_id.as_str(), snap);
                schedule
                    .exits
                    .entry(snap.exit_time)
                    .or_default()
                    .push(snap.trade_id.clone());
                for ts in [snap.entry_time, snap.exit_time] {
                    let date = ts.with_timezone(&EASTERN).date_naive();
                    schedule.timestamps.entry(date).or_default().insert(ts);
                }
                bounds = Some(
                    bounds.map_or((snap.entry_date, snap.exit_date), |(lo, hi)| {
                        (lo.min(snap.entry_date), hi.max(snap.exit_date))
                    }),
                );
            }
        }
        for ids in schedule.exits.values_mut() {
            ids.sort();
        }
        if let Some((lo, hi)) = bounds {
            schedule
                .dates
                .extend(TradingCalendar::trading_days_between(lo, hi));
        }
        schedule.dates.extend(schedule.timestamps.keys().copied());
        schedule
    }

    pub(crate) fn dates(&self) -> &BTreeSet<NaiveDate> {
        &self.dates
    }

    pub(crate) fn timestamps_on(
        &self,
        date: NaiveDate,
    ) -> impl Iterator<Item = DateTime<Utc>> + '_ {
        self.timestamps.get(&date).into_iter().flatten().copied()
    }

    pub(crate) fn exits_at(&self, ts: DateTime<Utc>) -> &[String] {
        self.exits.get(&ts).map_or(&[], Vec::as_slice)
    }

    /// The entry-only batches firing at `ts`, per strategy.
    pub(crate) fn entries_at(
        &self,
        ts: DateTime<Utc>,
    ) -> Option<BTreeMap<String, Vec<&EntryUnitSnapshot>>> {
        self.entries.get(&ts).map(|by_strategy| {
            by_strategy
                .iter()
                .map(|(id, batch)| (id.clone(), batch.iter().collect()))
                .collect()
        })
    }

    pub(crate) fn snapshot(&self, trade_id: &str) -> Option<&'a TradeUnitSnapshot> {
        self.snapshots.get(trade_id).copied()
    }

    pub(crate) fn is_single_day(&self) -> bool {
        self.dates.len() == 1
    }
}
