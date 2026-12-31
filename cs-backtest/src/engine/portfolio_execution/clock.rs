//! The calendar side of the portfolio clock.

use chrono::NaiveDate;
use cs_domain::portfolio::RebalanceWeightRecord;
use cs_domain::TradingCalendar;

use crate::portfolio::error::PortfolioError;
use crate::portfolio::state::Portfolio;
use crate::portfolio::weights::{active_rebalance_index, stamp_rebalance_equity};

/// The calendar side of the clock: closes each day once, in order.
pub(super) struct DayClock {
    first: Option<NaiveDate>,
    current: Option<NaiveDate>,
    pub(super) rebalances: Vec<RebalanceWeightRecord>,
    stamped: Vec<bool>,
}

impl DayClock {
    pub(super) fn new(rebalances: Vec<RebalanceWeightRecord>) -> Self {
        Self {
            first: None,
            current: None,
            stamped: vec![false; rebalances.len()],
            rebalances,
        }
    }

    fn start(&mut self, pf: &Portfolio, date: NaiveDate) -> Result<(), PortfolioError> {
        self.first.get_or_insert(date);
        self.current = Some(date);
        if let Some(idx) = active_rebalance_index(&self.rebalances, date) {
            if !self.stamped[idx] {
                stamp_rebalance_equity(&mut self.rebalances[idx], pf.equity())?;
                self.stamped[idx] = true;
            }
        }
        Ok(())
    }

    fn close(&mut self, pf: &mut Portfolio, force: bool) -> Result<(), PortfolioError> {
        let Some(day) = self.current else {
            return Ok(());
        };
        pf.book_daily_marks(day);
        pf.record_eod(day, force)
    }

    /// Close the current day and every trading day before `date`, then start `date`.
    pub(super) fn advance(
        &mut self,
        pf: &mut Portfolio,
        date: NaiveDate,
    ) -> Result<(), PortfolioError> {
        let Some(current) = self.current else {
            return self.start(pf, date);
        };
        if date <= current {
            return Ok(());
        }
        self.close(pf, false)?;
        for gap in TradingCalendar::trading_days_between(current, date) {
            if gap > current && gap < date {
                self.start(pf, gap)?;
                self.close(pf, false)?;
            }
        }
        self.start(pf, date)
    }

    /// Close the run through `last_exit`; a one-day run records its point on any day.
    pub(super) fn finish(
        &mut self,
        pf: &mut Portfolio,
        last_exit: Option<NaiveDate>,
    ) -> Result<(), PortfolioError> {
        if let Some(last) = last_exit {
            self.advance(pf, last)?;
        }
        let single_day = self.first == self.current;
        self.close(pf, single_day)
    }

    pub(super) fn active(&self, date: NaiveDate) -> Option<&RebalanceWeightRecord> {
        active_rebalance_index(&self.rebalances, date).map(|idx| &self.rebalances[idx])
    }
}
