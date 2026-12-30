//! The step-driven, strictly causal portfolio ledger and its chronological event schedule.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use cs_domain::datetime::EASTERN;
use cs_domain::investment::{
    CostStressSpec, EntryOrdering, EquityCurvePoint, RebalanceWeightRecord, RiskTargetPolicy,
    SizedTradeRecord, SizingDecision, SkipReason, SleeveWeight, TradeUnitSnapshot, UnitRiskMeasure,
};
use cs_domain::{DailyMarkSnapshot, TradingCalendar};
use cs_position::sizing::{
    validate_policy_and_risk_measure, ClosedUnitReturn, PositionSizer, UnitRiskEstimator,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use super::batch_sizing::{
    policy_limits, size_simultaneous_batch, BatchSizingParams, SizedEntry, StrategyBudget,
};
use super::error::{decimal_from_f64, money_f64, InvestmentError};
use super::pnl::{can_use_marks, scale_trade_pnl, unit_daily_mtm, TradeCostOverride};

pub(crate) struct PortfolioConfig {
    pub unit_risk_measure: UnitRiskMeasure,
    pub entry_ordering: EntryOrdering,
    pub min_capital_floor: Decimal,
    pub include_hedge_pnl: bool,
    pub risk_free_rate: f64,
}

impl PortfolioConfig {
    pub(crate) fn validate(&self) -> Result<(), InvestmentError> {
        self.unit_risk_measure
            .validate()
            .map_err(InvestmentError::InvalidConfig)?;
        if self.min_capital_floor <= Decimal::ZERO {
            return Err(InvestmentError::InvalidConfig(format!(
                "min_capital_floor must be > 0, got {}",
                self.min_capital_floor
            )));
        }
        if !self.risk_free_rate.is_finite() {
            return Err(InvestmentError::InvalidConfig(format!(
                "risk_free_rate must be finite, got {}",
                self.risk_free_rate
            )));
        }
        Ok(())
    }
}

/// How the capital pool is split between strategies at one instant.
pub(crate) enum EntryBudgetPolicy<'a> {
    SingleStrategy {
        policy: &'a RiskTargetPolicy,
    },
    WeightedAllocation {
        active_rebalance: Option<&'a RebalanceWeightRecord>,
        target_ann_vol: f64,
        max_bpr_utilization: f64,
        max_single_trade_bpr_pct: f64,
        stress_to_sigma_divisor: f64,
        assumed_pairwise_corr: f64,
        max_contracts_per_trade: Option<u32>,
    },
}

pub(crate) struct PlannedStrategyEntry<'a> {
    pub strategy_id: String,
    pub sized: SizedEntry<'a>,
}

#[derive(Default)]
pub(crate) struct StrategyLedgerStats {
    pub realized_pnl: Decimal,
    pub trades_executed: usize,
    pub trades_skipped_min_lot: usize,
    pub trades_skipped_bpr: usize,
}

pub(crate) struct PortfolioRunOutput {
    pub final_equity: Decimal,
    pub equity_curve: Vec<EquityCurvePoint>,
    pub sized_trades: Vec<SizedTradeRecord>,
    pub decisions: Vec<SizingDecision>,
    pub strategy_stats: BTreeMap<String, StrategyLedgerStats>,
}

struct OpenPosition {
    strategy_id: String,
    exit_time: DateTime<Utc>,
    contracts: u32,
    capital_committed: Decimal,
    risk_committed: Option<f64>,
    scaled_net_pnl: Decimal,
    cum_mtm_booked: Decimal,
    /// `Some` only when the marks are usable under the hedge setting.
    daily_marks: Option<Vec<DailyMarkSnapshot>>,
    mark_cursor: usize,
}

/// Exits, entries and calendar days of a known set of trades, in chronological order.
pub(crate) struct SnapshotSchedule<'a> {
    exits: BTreeMap<DateTime<Utc>, Vec<String>>,
    entries: BTreeMap<DateTime<Utc>, BTreeMap<String, Vec<&'a TradeUnitSnapshot>>>,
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
                    .push(snap);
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

    pub(crate) fn entries_at(
        &self,
        ts: DateTime<Utc>,
    ) -> Option<&BTreeMap<String, Vec<&'a TradeUnitSnapshot>>> {
        self.entries.get(&ts)
    }

    pub(crate) fn is_single_day(&self) -> bool {
        self.dates.len() == 1
    }
}

/// One capital pool shared by one or more strategies, advanced one event at a time.
pub(crate) struct Portfolio {
    equity: Decimal,
    peak_equity: Decimal,
    prev_eod_equity: Decimal,
    config: PortfolioConfig,
    risk_estimator: UnitRiskEstimator,
    sizer: PositionSizer,
    open_positions: BTreeMap<String, OpenPosition>,
    /// Causal history covers ALL entry-eligible trades, executed or not, so small-equity skips
    /// neither starve the rolling-vol warm-up nor make volatility path-dependent.
    pending_history: BTreeMap<String, (String, ClosedUnitReturn)>,
    closed_by_strategy: BTreeMap<String, Vec<ClosedUnitReturn>>,
    strategy_stats: BTreeMap<String, StrategyLedgerStats>,
    sized_trades: Vec<SizedTradeRecord>,
    decisions: Vec<SizingDecision>,
    equity_curve: Vec<EquityCurvePoint>,
    last_event_ts: Option<DateTime<Utc>>,
}

impl Portfolio {
    pub(crate) fn new(
        initial_equity: Decimal,
        strategy_ids: &[&str],
        config: PortfolioConfig,
    ) -> Result<Self, InvestmentError> {
        if initial_equity <= Decimal::ZERO {
            return Err(InvestmentError::InvalidInput(format!(
                "initial_equity must be > 0, got {initial_equity}"
            )));
        }
        let strategy_stats: BTreeMap<String, StrategyLedgerStats> = strategy_ids
            .iter()
            .map(|id| (id.to_string(), StrategyLedgerStats::default()))
            .collect();
        if strategy_ids.is_empty() || strategy_stats.len() != strategy_ids.len() {
            return Err(InvestmentError::InvalidInput(format!(
                "strategy ids must be non-empty and unique, got {strategy_ids:?}"
            )));
        }
        config.validate()?;
        let risk_estimator = UnitRiskEstimator::new(config.risk_free_rate)
            .map_err(InvestmentError::InvalidConfig)?;
        Ok(Self {
            equity: initial_equity,
            peak_equity: initial_equity,
            prev_eod_equity: initial_equity,
            config,
            risk_estimator,
            sizer: PositionSizer,
            open_positions: BTreeMap::new(),
            pending_history: BTreeMap::new(),
            closed_by_strategy: BTreeMap::new(),
            strategy_stats,
            sized_trades: Vec::new(),
            decisions: Vec::new(),
            equity_curve: Vec::new(),
            last_event_ts: None,
        })
    }

    pub(crate) fn equity(&self) -> Decimal {
        self.equity
    }

    fn check_clock(&self, ts: DateTime<Utc>) -> Result<(), InvestmentError> {
        match self.last_event_ts {
            Some(last) if ts < last => Err(InvestmentError::InvalidInput(format!(
                "portfolio event at {ts} precedes the last event at {last}"
            ))),
            _ => Ok(()),
        }
    }

    fn stats_mut(&mut self, id: &str) -> Result<&mut StrategyLedgerStats, InvestmentError> {
        self.strategy_stats
            .get_mut(id)
            .ok_or_else(|| unknown_strategy(id))
    }

    /// Settle the open positions among `exiting_ids` and release their causal history.
    pub(crate) fn settle_exits(
        &mut self,
        ts: DateTime<Utc>,
        exiting_ids: &[String],
    ) -> Result<(), InvestmentError> {
        self.check_clock(ts)?;
        for id in exiting_ids {
            if let Some(pos) = self.open_positions.get(id) {
                if pos.exit_time > ts {
                    return Err(InvestmentError::InvalidInput(format!(
                        "trade '{id}' exits at {}, after {ts}",
                        pos.exit_time
                    )));
                }
            }
        }
        self.last_event_ts = Some(ts);
        let mut sorted: Vec<&String> = exiting_ids.iter().collect();
        sorted.sort();
        for id in sorted {
            if let Some(pos) = self.open_positions.remove(id) {
                let delta = pos.scaled_net_pnl - pos.cum_mtm_booked;
                self.equity += delta;
                self.stats_mut(&pos.strategy_id)?.realized_pnl += delta;
            }
            if let Some((strategy_id, history)) = self.pending_history.remove(id) {
                self.closed_by_strategy
                    .entry(strategy_id)
                    .or_default()
                    .push(history);
            }
        }
        Ok(())
    }

    /// Size every strategy's entries at `ts` against the same pre-entry state.
    pub(crate) fn size_entries<'a>(
        &self,
        ts: DateTime<Utc>,
        strategy_batches: &BTreeMap<String, Vec<&'a TradeUnitSnapshot>>,
        budget_policy: &EntryBudgetPolicy<'_>,
    ) -> Result<Vec<PlannedStrategyEntry<'a>>, InvestmentError> {
        self.check_clock(ts)?;
        if let Some(id) = strategy_batches
            .keys()
            .find(|id| !self.strategy_stats.contains_key(*id))
        {
            return Err(unknown_strategy(id));
        }
        match *budget_policy {
            EntryBudgetPolicy::SingleStrategy { policy } => {
                self.size_single(strategy_batches, policy)
            }
            EntryBudgetPolicy::WeightedAllocation {
                active_rebalance,
                target_ann_vol,
                max_bpr_utilization,
                max_single_trade_bpr_pct,
                stress_to_sigma_divisor,
                assumed_pairwise_corr,
                max_contracts_per_trade,
            } => {
                // The per-strategy policies are derived from these, so reject bad ones up front.
                self.validate_budget_policy(&RiskTargetPolicy::TargetAnnualizedVol {
                    target_ann_vol,
                    assumed_pairwise_corr,
                    max_bpr_utilization,
                    max_single_trade_bpr_pct,
                    stress_to_sigma_divisor,
                    max_contracts_per_trade,
                })?;
                let weight_map: BTreeMap<&str, &SleeveWeight> = active_rebalance
                    .into_iter()
                    .flat_map(|r| &r.weights)
                    .map(|sw| (sw.sleeve_id.as_str(), sw))
                    .collect();
                let sum_w: f64 = active_rebalance
                    .into_iter()
                    .flat_map(|r| &r.weights)
                    .map(|sw| sw.weight)
                    .sum();
                let port_ann_vol = active_rebalance.and_then(|r| r.portfolio_ann_vol);

                let equity_f64 = money_f64(self.equity, "equity")?.max(0.0);
                let global_bpr_used = money_f64(self.bpr_used(), "bpr_used")?;
                let global_bpr_cap = equity_f64 * max_bpr_utilization;
                let global_rem_bpr = (global_bpr_cap - global_bpr_used).max(0.0);

                // One entry per strategy, in `strategy_batches` order.
                let mut raw_rem = Vec::with_capacity(strategy_batches.len());
                for id in strategy_batches.keys() {
                    let w = weight_map.get(id.as_str()).map_or(0.0, |sw| sw.weight);
                    let used: Decimal = self
                        .open_positions
                        .values()
                        .filter(|p| p.strategy_id == *id)
                        .map(|p| p.capital_committed)
                        .sum();
                    let used = money_f64(used, "strategy_bpr_used")?;
                    raw_rem.push((global_bpr_cap * w - used).max(0.0));
                }
                let sum_raw_rem: f64 = raw_rem.iter().sum();
                let pool_scale = if sum_raw_rem > global_rem_bpr && sum_raw_rem > 0.0 {
                    global_rem_bpr / sum_raw_rem
                } else {
                    1.0
                };

                let mut planned = Vec::new();
                for ((id, batch), rem) in strategy_batches.iter().zip(raw_rem) {
                    let weight = weight_map.get(id.as_str()).copied();
                    let w_s = weight.map_or(0.0, |sw| sw.weight);
                    let strategy_equity = self
                        .equity
                        .checked_mul(decimal_from_f64(w_s, "strategy_weight")?)
                        .ok_or(InvestmentError::NumericOverflow {
                            context: "strategy_equity",
                        })?;
                    let avail_f64 = rem * pool_scale;
                    let available_bpr = decimal_from_f64(avail_f64, "strategy_avail_bpr")?;

                    // Portfolio Risk Overlay (C4):
                    //   sigma_s^target = (sum_j w_j) * sigma_port^* * (sigma_s / sigma_port)
                    // Preserves exact risk-contribution ratios and deleverages linearly when sum_w < 1.
                    let strategy_target_vol =
                        match (port_ann_vol, weight.and_then(|sw| sw.standalone_ann_vol)) {
                            (Some(pv), Some(sv)) if pv > 1e-12 && sv > 0.0 && sum_w > 0.0 => {
                                sum_w * target_ann_vol * (sv / pv)
                            }
                            _ => target_ann_vol * sum_w.max(1e-12),
                        };
                    // Single-trade BPR cap as a fraction of total portfolio equity E_t (m3).
                    let single_bpr_pct = if w_s > 0.0 {
                        (max_single_trade_bpr_pct / w_s).min(max_bpr_utilization)
                    } else {
                        max_single_trade_bpr_pct
                    };
                    let policy = RiskTargetPolicy::TargetAnnualizedVol {
                        target_ann_vol: strategy_target_vol.max(1e-12),
                        assumed_pairwise_corr,
                        max_bpr_utilization,
                        max_single_trade_bpr_pct: single_bpr_pct,
                        stress_to_sigma_divisor,
                        max_contracts_per_trade,
                    };
                    let budget = if w_s <= 0.0 || strategy_equity <= Decimal::ZERO {
                        StrategyBudget::ZeroWeight {
                            allocated_equity: strategy_equity,
                        }
                    } else {
                        StrategyBudget::Active {
                            equity: strategy_equity,
                            available_bpr,
                            available_risk_budget: None,
                            policy: &policy,
                            assumed_pairwise_corr,
                        }
                    };
                    let open_count = self
                        .open_positions
                        .values()
                        .filter(|p| p.strategy_id == *id)
                        .count();
                    planned.extend(self.size_batch(id, batch, budget, open_count));
                }
                Ok(planned)
            }
        }
    }

    fn validate_budget_policy(&self, policy: &RiskTargetPolicy) -> Result<(), InvestmentError> {
        policy.validate().map_err(InvestmentError::InvalidConfig)?;
        validate_policy_and_risk_measure(policy, self.config.unit_risk_measure)
            .map_err(InvestmentError::InvalidConfig)
    }

    fn size_single<'a>(
        &self,
        strategy_batches: &BTreeMap<String, Vec<&'a TradeUnitSnapshot>>,
        policy: &RiskTargetPolicy,
    ) -> Result<Vec<PlannedStrategyEntry<'a>>, InvestmentError> {
        if strategy_batches.len() > 1 {
            return Err(InvestmentError::InvalidInput(format!(
                "single-strategy budget given {} strategy batches",
                strategy_batches.len()
            )));
        }
        self.validate_budget_policy(policy)?;
        let Some((id, batch)) = strategy_batches.iter().next() else {
            return Ok(Vec::new());
        };
        let limits = policy_limits(policy);
        let open_risk_used: f64 = self
            .open_positions
            .values()
            .filter_map(|p| p.risk_committed)
            .sum();
        let equity_f64 = money_f64(self.equity, "equity")?.max(0.0);
        let avail_bpr = ((equity_f64 * limits.max_bpr_utilization)
            - money_f64(self.bpr_used(), "bpr_used")?)
        .max(0.0);
        let budget = StrategyBudget::Active {
            equity: self.equity,
            available_bpr: decimal_from_f64(avail_bpr, "total_avail_bpr")?,
            available_risk_budget: limits
                .max_open_risk_pct
                .map(|r_max| (equity_f64 * r_max - open_risk_used).max(0.0)),
            policy,
            assumed_pairwise_corr: limits.assumed_pairwise_corr,
        };
        Ok(self.size_batch(id, batch, budget, self.open_positions.len()))
    }

    fn size_batch<'a>(
        &self,
        strategy_id: &str,
        batch: &[&'a TradeUnitSnapshot],
        budget: StrategyBudget<'_>,
        open_count: usize,
    ) -> Vec<PlannedStrategyEntry<'a>> {
        let params = BatchSizingParams {
            budget,
            open_count,
            unit_risk_measure: self.config.unit_risk_measure,
            entry_ordering: self.config.entry_ordering,
            min_capital_floor: self.config.min_capital_floor,
            risk_estimator: &self.risk_estimator,
            sizer: &self.sizer,
            closed_unit_returns: self
                .closed_by_strategy
                .get(strategy_id)
                .map_or(&[], Vec::as_slice),
        };
        size_simultaneous_batch(batch, params)
            .into_iter()
            .map(|sized| PlannedStrategyEntry {
                strategy_id: strategy_id.to_string(),
                sized,
            })
            .collect()
    }

    fn bpr_used(&self) -> Decimal {
        self.open_positions
            .values()
            .map(|p| p.capital_committed)
            .sum()
    }

    /// Record one sized entry; a zero-duration trade settles at once and never leaks.
    pub(crate) fn open_or_settle_position(
        &mut self,
        ts: DateTime<Utc>,
        planned: PlannedStrategyEntry<'_>,
        cost_override: &TradeCostOverride<'_>,
    ) -> Result<(), InvestmentError> {
        if let Some(spec) = cost_override.cost_stress {
            CostStressSpec::new(
                spec.label.clone(),
                spec.commission_per_leg_side,
                spec.half_spread_pct,
            )
            .map_err(InvestmentError::InvalidConfig)?;
        }
        self.check_clock(ts)?;
        let PlannedStrategyEntry { strategy_id, sized } = planned;
        let SizedEntry {
            snapshot: snap,
            decision,
            risk_estimate,
            unit_min_capital,
            is_entry_clean,
        } = sized;
        if !self.strategy_stats.contains_key(&strategy_id) {
            return Err(unknown_strategy(&strategy_id));
        }
        let q = decision.final_contracts;
        if q > 0 && self.open_positions.contains_key(&snap.trade_id) {
            return Err(InvestmentError::DuplicateTradeId {
                trade_id: snap.trade_id.clone(),
                context: "Portfolio open positions",
            });
        }
        let include_hedge = self.config.include_hedge_pnl;

        // Causal unit return for ALL entry-eligible trades (q > 0 and q == 0). Only cost stress
        // reprices history: a cost calculator prices the contracts actually traded.
        let history = match unit_min_capital.filter(|_| is_entry_clean) {
            Some(c_min) => {
                let stress_only = TradeCostOverride {
                    cost_stress: cost_override.cost_stress,
                    ..TradeCostOverride::NONE
                };
                let unit = scale_trade_pnl(snap, 1, include_hedge, &stress_only)?;
                unit.net
                    .to_f64()
                    .zip(c_min.to_f64())
                    .and_then(|(pnl, cap)| {
                        (pnl.is_finite() && cap.is_finite() && cap > 0.0).then_some(
                            ClosedUnitReturn {
                                unit_return: pnl / cap,
                                hold_trading_days: snap.hold_trading_days,
                            },
                        )
                    })
            }
            None => None,
        };

        let zero_duration = snap.exit_time == ts;
        if q > 0 {
            let c_min = unit_min_capital.ok_or_else(|| InvestmentError::MissingRequiredField {
                field: "unit_min_capital",
                trade_id: snap.trade_id.clone(),
            })?;
            let pnl = scale_trade_pnl(snap, q, include_hedge, cost_override)?;
            let capital_committed = c_min * Decimal::from(q);
            self.sized_trades.push(SizedTradeRecord {
                trade_id: snap.trade_id.clone(),
                symbol: snap.symbol.clone(),
                vehicle_id: snap.vehicle_id.clone(),
                entry_time: snap.entry_time,
                exit_time: snap.exit_time,
                decision: decision.clone(),
                scaled_gross_pnl: pnl.gross,
                scaled_trading_costs: pnl.costs,
                scaled_net_pnl: pnl.net,
                capital_committed,
            });
            if zero_duration {
                self.equity += pnl.net;
                self.stats_mut(&strategy_id)?.realized_pnl += pnl.net;
            } else {
                self.open_positions.insert(
                    snap.trade_id.clone(),
                    OpenPosition {
                        strategy_id: strategy_id.clone(),
                        exit_time: snap.exit_time,
                        contracts: q,
                        capital_committed,
                        risk_committed: risk_estimate.map(|e| e.amount * f64::from(q)),
                        scaled_net_pnl: pnl.net,
                        cum_mtm_booked: Decimal::ZERO,
                        daily_marks: snap
                            .daily_marks
                            .as_ref()
                            .filter(|_| can_use_marks(snap, include_hedge))
                            .cloned(),
                        mark_cursor: 0,
                    },
                );
            }
        }

        let skip_reason = decision.skip_reason;
        let stats = self.stats_mut(&strategy_id)?;
        match skip_reason {
            None if q > 0 => stats.trades_executed += 1,
            Some(SkipReason::MinLotExceedsRiskBudget) => stats.trades_skipped_min_lot += 1,
            Some(SkipReason::InsufficientBpr) => stats.trades_skipped_bpr += 1,
            None
            | Some(SkipReason::HygieneExcluded)
            | Some(SkipReason::MissingRiskEstimate)
            | Some(SkipReason::MaxContractsZero)
            | Some(SkipReason::ZeroAllocationWeight) => {}
        }

        if let Some(history) = history {
            if zero_duration {
                self.closed_by_strategy
                    .entry(strategy_id)
                    .or_default()
                    .push(history);
            } else {
                self.pending_history
                    .insert(snap.trade_id.clone(), (strategy_id, history));
            }
        }
        self.decisions.push(decision);
        self.last_event_ts = Some(ts);
        Ok(())
    }

    /// Book each open position's marks dated on or before `date`.
    pub(crate) fn book_daily_marks(&mut self, date: NaiveDate) {
        for pos in self.open_positions.values_mut() {
            let Some(marks) = pos.daily_marks.as_ref() else {
                continue;
            };
            while let Some(mark) = marks.get(pos.mark_cursor).filter(|m| m.date <= date) {
                let mtm = unit_daily_mtm(mark, self.config.include_hedge_pnl)
                    * Decimal::from(pos.contracts);
                self.equity += mtm;
                pos.cum_mtm_booked += mtm;
                if let Some(stats) = self.strategy_stats.get_mut(&pos.strategy_id) {
                    stats.realized_pnl += mtm;
                }
                pos.mark_cursor += 1;
            }
        }
    }

    /// Append an end-of-day point on trading days, or on any day when `force_record`.
    pub(crate) fn record_eod(
        &mut self,
        date: NaiveDate,
        force_record: bool,
    ) -> Result<(), InvestmentError> {
        if !(TradingCalendar::is_trading_day(date) || force_record) {
            return Ok(());
        }
        self.peak_equity = self.peak_equity.max(self.equity);
        let prev_f = money_f64(self.prev_eod_equity, "prev_eod_equity")?;
        let eq_f = money_f64(self.equity, "equity")?;
        let daily_return = (prev_f > 0.0).then(|| (eq_f - prev_f) / prev_f);
        let peak_f = money_f64(self.peak_equity, "peak_equity")?;
        let drawdown_pct = if peak_f > 0.0 {
            ((peak_f - eq_f) / peak_f * 100.0).max(0.0)
        } else {
            0.0
        };
        let bpr_used = self.bpr_used();
        let bpr_utilization_pct = if eq_f > 0.0 {
            money_f64(bpr_used, "bpr_used")? / eq_f * 100.0
        } else {
            0.0
        };
        self.equity_curve.push(EquityCurvePoint {
            date,
            equity: self.equity,
            daily_return,
            drawdown_pct,
            open_positions: self.open_positions.len(),
            bpr_used,
            bpr_utilization_pct,
        });
        self.prev_eod_equity = self.equity;
        Ok(())
    }

    /// One calendar day: each instant's exits then entries, then marks and the EOD point.
    pub(crate) fn step_day(
        &mut self,
        schedule: &SnapshotSchedule<'_>,
        date: NaiveDate,
        budget_policy: &EntryBudgetPolicy<'_>,
        cost_override: &TradeCostOverride<'_>,
    ) -> Result<(), InvestmentError> {
        for ts in schedule.timestamps_on(date) {
            self.settle_exits(ts, schedule.exits_at(ts))?;
            if let Some(batches) = schedule.entries_at(ts) {
                for planned in self.size_entries(ts, batches, budget_policy)? {
                    self.open_or_settle_position(ts, planned, cost_override)?;
                }
            }
        }
        self.book_daily_marks(date);
        self.record_eod(date, schedule.is_single_day())
    }

    /// Finish the run with trades and decisions in canonical `(entry_time, trade_id)` order.
    pub(crate) fn into_output(mut self) -> PortfolioRunOutput {
        self.decisions.sort_by(|a, b| {
            a.entry_time
                .cmp(&b.entry_time)
                .then_with(|| a.trade_id.cmp(&b.trade_id))
        });
        self.sized_trades.sort_by(|a, b| {
            a.entry_time
                .cmp(&b.entry_time)
                .then_with(|| a.trade_id.cmp(&b.trade_id))
        });
        PortfolioRunOutput {
            final_equity: self.equity,
            equity_curve: self.equity_curve,
            sized_trades: self.sized_trades,
            decisions: self.decisions,
            strategy_stats: self.strategy_stats,
        }
    }
}

fn unknown_strategy(id: &str) -> InvestmentError {
    InvestmentError::InvalidInput(format!("unknown strategy_id '{id}'"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::investment::pnl::tests::{mark, snap};
    use chrono::TimeZone;

    fn policy() -> RiskTargetPolicy {
        RiskTargetPolicy::BprCapped {
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct: 0.50,
            max_contracts_per_trade: Some(1),
        }
    }

    fn config() -> PortfolioConfig {
        PortfolioConfig {
            unit_risk_measure: UnitRiskMeasure::MaxLossOrMargin,
            entry_ordering: EntryOrdering::EqualSharePreAllocate,
            min_capital_floor: Decimal::from(50),
            include_hedge_pnl: true,
            risk_free_rate: 0.05,
        }
    }

    fn book(equity: i64, ids: &[&str]) -> Portfolio {
        Portfolio::new(Decimal::from(equity), ids, config()).unwrap()
    }

    fn at(day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 8, day, 19, 55, 0).unwrap()
    }

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, 8, day).unwrap()
    }

    fn batches<'a>(
        entries: &[(&str, &'a TradeUnitSnapshot)],
    ) -> BTreeMap<String, Vec<&'a TradeUnitSnapshot>> {
        let mut out: BTreeMap<String, Vec<_>> = BTreeMap::new();
        for &(id, s) in entries {
            out.entry(id.to_string()).or_default().push(s);
        }
        out
    }

    /// Size then open every entry, the way `step_day` does.
    fn enter(
        pf: &mut Portfolio,
        day: u32,
        entries: &[(&str, &TradeUnitSnapshot)],
    ) -> Result<(), InvestmentError> {
        let p = policy();
        let budget = EntryBudgetPolicy::SingleStrategy { policy: &p };
        for planned in pf.size_entries(at(day), &batches(entries), &budget)? {
            pf.open_or_settle_position(at(day), planned, &TradeCostOverride::NONE)?;
        }
        Ok(())
    }

    #[test]
    fn exits_free_buying_power_and_equity_for_same_instant_entries() {
        let first = snap("a", 4, 5, Decimal::from(1000), Decimal::from(1000));
        let second = snap("b", 5, 6, Decimal::from(1), Decimal::from(1000));
        let mut pf = book(2000, &["s"]);
        enter(&mut pf, 4, &[("s", &first)]).unwrap();
        pf.settle_exits(at(5), &["a".to_string()]).unwrap();
        enter(&mut pf, 5, &[("s", &second)]).unwrap();
        let out = pf.into_output();
        assert_eq!(out.decisions[1].final_contracts, 1);
        assert_eq!(out.decisions[1].equity_at_entry, Decimal::new(299_740, 2));
    }

    #[test]
    fn same_instant_strategies_size_before_any_zero_duration_pnl() {
        let flash = snap("a", 4, 4, Decimal::from(50_000), Decimal::from(1000));
        let other = snap("b", 4, 6, Decimal::from(1), Decimal::from(1000));
        let weights = |ids: [&str; 2]| RebalanceWeightRecord {
            rebalance_date: date(4),
            window_end_exclusive: None,
            n_observations: 0,
            weights: ids
                .iter()
                .map(|id| SleeveWeight {
                    sleeve_id: id.to_string(),
                    weight: 0.5,
                    allocated_equity: Decimal::ZERO,
                    standalone_ann_vol: None,
                    risk_contribution_pct: None,
                })
                .collect(),
            portfolio_ann_vol: None,
            diversification_ratio: None,
            cash_weight: 0.0,
        };
        for (flash_id, other_id) in [("x", "y"), ("y", "x")] {
            let record = weights([flash_id, other_id]);
            let budget = EntryBudgetPolicy::WeightedAllocation {
                active_rebalance: Some(&record),
                target_ann_vol: 0.15,
                max_bpr_utilization: 0.80,
                max_single_trade_bpr_pct: 0.20,
                stress_to_sigma_divisor: 2.5,
                assumed_pairwise_corr: 0.35,
                max_contracts_per_trade: None,
            };
            let stress = PortfolioConfig {
                unit_risk_measure: UnitRiskMeasure::BsStressLoss,
                ..config()
            };
            let mut pf = Portfolio::new(Decimal::from(100_000), &["x", "y"], stress).unwrap();
            let planned = pf
                .size_entries(
                    at(4),
                    &batches(&[(flash_id, &flash), (other_id, &other)]),
                    &budget,
                )
                .unwrap();
            for p in &planned {
                assert_eq!(p.sized.decision.equity_at_entry, Decimal::from(50_000));
            }
            for p in planned {
                pf.open_or_settle_position(at(4), p, &TradeCostOverride::NONE)
                    .unwrap();
            }
            assert!(pf.equity() > Decimal::from(100_000));
        }
    }

    #[test]
    fn marks_are_booked_daily_and_exit_settles_only_the_residual() {
        let mut t = snap("a", 4, 6, Decimal::from(100), Decimal::from(1000));
        t.daily_marks = Some(vec![mark(4, -30, None), mark(5, 10, None)]);
        let mut pf = book(10_000, &["s"]);
        enter(&mut pf, 4, &[("s", &t)]).unwrap();
        pf.book_daily_marks(date(4));
        pf.record_eod(date(4), false).unwrap();
        pf.book_daily_marks(date(5));
        pf.record_eod(date(5), false).unwrap();
        assert_eq!(pf.equity(), Decimal::from(9980));
        pf.settle_exits(at(6), &["a".to_string()]).unwrap();
        pf.record_eod(date(6), false).unwrap();
        let out = pf.into_output();
        assert_eq!(out.final_equity, Decimal::new(1_009_740, 2));
        assert_eq!(out.strategy_stats["s"].realized_pnl, Decimal::new(9740, 2));
        assert_eq!(out.equity_curve[0].bpr_used, Decimal::from(1000));
        assert!(out.equity_curve[0].drawdown_pct > 0.0);
        assert_eq!(out.equity_curve[2].open_positions, 0);
    }

    #[test]
    fn skipped_trades_still_enter_causal_history_on_exit() {
        let t = snap("a", 4, 5, Decimal::from(100), Decimal::from(1000));
        let mut pf = book(100, &["s"]);
        enter(&mut pf, 4, &[("s", &t)]).unwrap();
        assert!(pf.open_positions.is_empty() && pf.pending_history.contains_key("a"));
        pf.settle_exits(at(5), &["a".to_string()]).unwrap();
        assert_eq!(pf.closed_by_strategy["s"].len(), 1);
        assert_eq!(pf.equity(), Decimal::from(100));

        let mut no_premium = t.clone();
        no_premium.gross_leg_premium_entry = None;
        let spec = CostStressSpec::new("s".to_string(), Decimal::ONE, 0.05).unwrap();
        let p = policy();
        let mut pf = book(100, &["s"]);
        let planned = pf
            .size_entries(
                at(4),
                &batches(&[("s", &no_premium)]),
                &EntryBudgetPolicy::SingleStrategy { policy: &p },
            )
            .unwrap();
        let stressed = TradeCostOverride {
            cost_stress: Some(&spec),
            ..TradeCostOverride::NONE
        };
        for entry in planned {
            assert!(matches!(
                pf.open_or_settle_position(at(4), entry, &stressed),
                Err(InvestmentError::CostModel(_))
            ));
        }
    }

    #[test]
    fn invalid_portfolios_and_out_of_order_events_fail() {
        let cfg = config;
        let one = Decimal::ONE;
        assert!(Portfolio::new(Decimal::ZERO, &["s"], cfg()).is_err());
        assert!(Portfolio::new(one, &[], cfg()).is_err());
        assert!(Portfolio::new(one, &["s", "s"], cfg()).is_err());
        let bad = PortfolioConfig {
            min_capital_floor: Decimal::ZERO,
            ..cfg()
        };
        assert!(Portfolio::new(one, &["s"], bad).is_err());

        let size = |budget: &EntryBudgetPolicy<'_>, measure| {
            let config = PortfolioConfig {
                unit_risk_measure: measure,
                ..cfg()
            };
            Portfolio::new(one, &["s"], config).unwrap().size_entries(
                at(4),
                &BTreeMap::new(),
                budget,
            )
        };
        let invalid = RiskTargetPolicy::BprCapped {
            max_bpr_utilization: f64::NAN,
            max_single_trade_bpr_pct: 0.50,
            max_contracts_per_trade: None,
        };
        assert!(size(
            &EntryBudgetPolicy::SingleStrategy { policy: &invalid },
            UnitRiskMeasure::BsStressLoss
        )
        .is_err());
        let weighted = |target_ann_vol| EntryBudgetPolicy::WeightedAllocation {
            active_rebalance: None,
            target_ann_vol,
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct: 0.20,
            stress_to_sigma_divisor: 2.5,
            assumed_pairwise_corr: 0.35,
            max_contracts_per_trade: None,
        };
        assert!(size(&weighted(0.15), UnitRiskMeasure::BsStressLoss).is_ok());
        assert!(size(&weighted(f64::NAN), UnitRiskMeasure::BsStressLoss).is_err());
        assert!(size(&weighted(0.15), UnitRiskMeasure::MaxLossOrMargin).is_err());

        let spec = CostStressSpec {
            label: "bad".to_string(),
            commission_per_leg_side: Decimal::ZERO,
            half_spread_pct: f64::NAN,
        };
        let malformed = TradeCostOverride {
            cost_stress: Some(&spec),
            ..TradeCostOverride::NONE
        };
        let entry = snap("m", 4, 6, Decimal::ONE, Decimal::from(1000));
        let mut pf = book(10_000, &["s"]);
        let p = policy();
        let budget = EntryBudgetPolicy::SingleStrategy { policy: &p };
        for planned in pf
            .size_entries(at(4), &batches(&[("s", &entry)]), &budget)
            .unwrap()
        {
            assert!(matches!(
                pf.open_or_settle_position(at(4), planned, &malformed),
                Err(InvestmentError::InvalidConfig(_))
            ));
        }

        let t = snap("a", 4, 6, Decimal::ONE, Decimal::from(1000));
        let u = snap("b", 4, 6, Decimal::ONE, Decimal::from(1000));
        let mut pf = book(10_000, &["s", "t"]);
        assert!(enter(&mut pf, 4, &[("nope", &t)]).is_err());
        assert!(enter(&mut pf, 4, &[("s", &t), ("t", &u)]).is_err());
        enter(&mut pf, 4, &[("s", &t)]).unwrap();
        assert!(matches!(
            enter(&mut pf, 4, &[("s", &t)]),
            Err(InvestmentError::DuplicateTradeId { .. })
        ));
        assert!(pf.settle_exits(at(5), &["a".to_string()]).is_err()); // exits on day 6
        assert!(pf.settle_exits(at(3), &[]).is_err());
        assert!(enter(&mut pf, 3, &[("s", &u)]).is_err());
    }
}
