//! The step-driven, strictly causal portfolio ledger.

use super::batch_sizing::{
    policy_limits, size_simultaneous_batch, BatchSizingParams, SizedEntry, StrategyBudget,
};
use super::error::{decimal_from_f64, money_f64, PortfolioError};
use super::pnl::{can_use_marks, scale_trade_pnl, unit_daily_mtm, TradeCostOverride};
use super::schedule::SnapshotSchedule;
use chrono::{DateTime, NaiveDate, Utc};
use cs_domain::portfolio::{
    CostStressSpec, EntryOrdering, EntryUnitSnapshot, EquityCurvePoint, RebalanceWeightRecord,
    RiskTargetPolicy, SizedTradeRecord, SizingDecision, SkipReason, StrategyWeight,
    TradeUnitSnapshot, UnitRiskMeasure, UnresolvedExitRecord,
};
use cs_domain::{DailyMarkSnapshot, TradingCalendar};
use cs_position::sizing::{
    validate_policy_and_risk_measure, ClosedUnitReturn, PositionSizer, UnitRiskEstimator,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct PortfolioConfig {
    pub unit_risk_measure: UnitRiskMeasure,
    pub entry_ordering: EntryOrdering,
    pub min_capital_floor: Decimal,
    pub include_hedge_pnl: bool,
    pub risk_free_rate: f64,
}

impl PortfolioConfig {
    pub(crate) fn validate(&self) -> Result<(), PortfolioError> {
        self.unit_risk_measure
            .validate()
            .map_err(PortfolioError::InvalidConfig)?;
        if self.min_capital_floor <= Decimal::ZERO {
            return Err(PortfolioError::InvalidConfig(format!(
                "min_capital_floor must be > 0, got {}",
                self.min_capital_floor
            )));
        }
        if !self.risk_free_rate.is_finite() {
            return Err(PortfolioError::InvalidConfig(format!(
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

pub(crate) struct PlannedStrategyEntry {
    pub strategy_id: String,
    pub sized: SizedEntry,
}

/// Why a sized position's lifecycle failed, as reported by the engine.
pub(crate) struct UnresolvedExitInput {
    pub symbol: String,
    pub vehicle_id: String,
    pub scheduled_exit_time: DateTime<Utc>,
    pub reason: String,
    pub details: Option<String>,
    pub phase: String,
}

#[derive(Default)]
pub(crate) struct StrategyLedgerStats {
    pub realized_pnl: Decimal,
    pub trades_executed: usize,
    pub trades_skipped_min_lot: usize,
    pub trades_skipped_bpr: usize,
    pub trades_unresolved_exit: usize,
}

pub(crate) struct PortfolioRunOutput {
    pub final_equity: Decimal,
    pub equity_curve: Vec<EquityCurvePoint>,
    pub sized_trades: Vec<SizedTradeRecord>,
    pub decisions: Vec<SizingDecision>,
    pub strategy_stats: BTreeMap<String, StrategyLedgerStats>,
    pub unresolved_exits: Vec<UnresolvedExitRecord>,
}

struct OpenPosition {
    strategy_id: String,
    exit_time: DateTime<Utc>,
    contracts: u32,
    capital_committed: Decimal,
    risk_committed: Option<f64>,
    settlement: PositionSettlement,
}

enum PositionSettlement {
    Resolved {
        scaled_net_pnl: Decimal,
        cum_mtm_booked: Decimal,
        /// `Some` only when the marks are usable under the hedge setting.
        daily_marks: Option<Vec<DailyMarkSnapshot>>,
        mark_cursor: usize,
    },
    /// The lifecycle failed: capital stays reserved until the scheduled exit, with no P&L.
    UnresolvedExit,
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
    pending_history: BTreeMap<String, (String, DateTime<Utc>, ClosedUnitReturn)>,
    closed_by_strategy: BTreeMap<String, Vec<ClosedUnitReturn>>,
    strategy_stats: BTreeMap<String, StrategyLedgerStats>,
    sized_trades: Vec<SizedTradeRecord>,
    decisions: Vec<SizingDecision>,
    unresolved_exits: Vec<UnresolvedExitRecord>,
    equity_curve: Vec<EquityCurvePoint>,
    last_event_ts: Option<DateTime<Utc>>,
}

impl Portfolio {
    pub(crate) fn new(
        initial_equity: Decimal,
        strategy_ids: &[&str],
        config: PortfolioConfig,
    ) -> Result<Self, PortfolioError> {
        if initial_equity <= Decimal::ZERO {
            return Err(PortfolioError::InvalidInput(format!(
                "initial_equity must be > 0, got {initial_equity}"
            )));
        }
        let strategy_stats: BTreeMap<String, StrategyLedgerStats> = strategy_ids
            .iter()
            .map(|id| (id.to_string(), StrategyLedgerStats::default()))
            .collect();
        if strategy_ids.is_empty() || strategy_stats.len() != strategy_ids.len() {
            return Err(PortfolioError::InvalidInput(format!(
                "strategy ids must be non-empty and unique, got {strategy_ids:?}"
            )));
        }
        config.validate()?;
        let risk_estimator =
            UnitRiskEstimator::new(config.risk_free_rate).map_err(PortfolioError::InvalidConfig)?;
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
            unresolved_exits: Vec::new(),
            equity_curve: Vec::new(),
            last_event_ts: None,
        })
    }

    pub(crate) fn equity(&self) -> Decimal {
        self.equity
    }

    fn check_clock(&self, ts: DateTime<Utc>) -> Result<(), PortfolioError> {
        match self.last_event_ts {
            Some(last) if ts < last => Err(PortfolioError::InvalidInput(format!(
                "portfolio event at {ts} precedes the last event at {last}"
            ))),
            _ => Ok(()),
        }
    }

    fn stats_mut(&mut self, id: &str) -> Result<&mut StrategyLedgerStats, PortfolioError> {
        self.strategy_stats
            .get_mut(id)
            .ok_or_else(|| unknown_strategy(id))
    }

    /// Settle the open positions among `exiting_ids` and release their causal history.
    pub(crate) fn settle_exits(
        &mut self,
        ts: DateTime<Utc>,
        exiting_ids: &[String],
    ) -> Result<(), PortfolioError> {
        self.check_clock(ts)?;
        for id in exiting_ids {
            let exits = [
                self.open_positions.get(id).map(|p| p.exit_time),
                self.pending_history.get(id).map(|(_, exit, _)| *exit),
            ];
            if let Some(exit_time) = exits.into_iter().flatten().find(|exit| *exit > ts) {
                return Err(PortfolioError::InvalidInput(format!(
                    "trade '{id}' exits at {exit_time}, after {ts}"
                )));
            }
        }
        self.last_event_ts = Some(ts);
        let mut sorted: Vec<&String> = exiting_ids.iter().collect();
        sorted.sort();
        for id in sorted {
            if let Some(pos) = self.open_positions.remove(id) {
                match pos.settlement {
                    PositionSettlement::Resolved {
                        scaled_net_pnl,
                        cum_mtm_booked,
                        ..
                    } => {
                        let delta = scaled_net_pnl - cum_mtm_booked;
                        self.equity += delta;
                        self.stats_mut(&pos.strategy_id)?.realized_pnl += delta;
                    }
                    PositionSettlement::UnresolvedExit => {}
                }
            }
            if let Some((strategy_id, _, history)) = self.pending_history.remove(id) {
                self.closed_by_strategy
                    .entry(strategy_id)
                    .or_default()
                    .push(history);
            }
        }
        Ok(())
    }

    /// The earliest scheduled exit among open positions and unreleased history.
    pub(crate) fn next_exit_time(&self) -> Option<DateTime<Utc>> {
        let open = self.open_positions.values().map(|p| p.exit_time);
        let pending = self.pending_history.values().map(|(_, exit, _)| *exit);
        open.chain(pending).min()
    }

    /// Settle everything scheduled to exit at or before `ts`.
    pub(crate) fn settle_due_exits(&mut self, ts: DateTime<Utc>) -> Result<(), PortfolioError> {
        let open = self
            .open_positions
            .iter()
            .filter(|(_, p)| p.exit_time <= ts)
            .map(|(id, _)| id.clone());
        let pending = self
            .pending_history
            .iter()
            .filter(|(_, (_, exit, _))| *exit <= ts)
            .map(|(id, _)| id.clone());
        let due: BTreeSet<String> = open.chain(pending).collect();
        self.settle_exits(ts, &due.into_iter().collect::<Vec<_>>())
    }

    /// Size every strategy's entries at `ts` against the same pre-entry state.
    pub(crate) fn size_entries(
        &self,
        ts: DateTime<Utc>,
        strategy_batches: &BTreeMap<String, Vec<&EntryUnitSnapshot>>,
        budget_policy: &EntryBudgetPolicy<'_>,
    ) -> Result<Vec<PlannedStrategyEntry>, PortfolioError> {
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
                let weight_map: BTreeMap<&str, &StrategyWeight> = active_rebalance
                    .into_iter()
                    .flat_map(|r| &r.weights)
                    .map(|sw| (sw.strategy_id.as_str(), sw))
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
                        .ok_or(PortfolioError::NumericOverflow {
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

    fn validate_budget_policy(&self, policy: &RiskTargetPolicy) -> Result<(), PortfolioError> {
        policy.validate().map_err(PortfolioError::InvalidConfig)?;
        validate_policy_and_risk_measure(policy, self.config.unit_risk_measure)
            .map_err(PortfolioError::InvalidConfig)
    }

    fn size_single(
        &self,
        strategy_batches: &BTreeMap<String, Vec<&EntryUnitSnapshot>>,
        policy: &RiskTargetPolicy,
    ) -> Result<Vec<PlannedStrategyEntry>, PortfolioError> {
        if strategy_batches.len() > 1 {
            return Err(PortfolioError::InvalidInput(format!(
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

    fn size_batch(
        &self,
        strategy_id: &str,
        batch: &[&EntryUnitSnapshot],
        budget: StrategyBudget<'_>,
        open_count: usize,
    ) -> Vec<PlannedStrategyEntry> {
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
        planned: PlannedStrategyEntry,
        snap: &TradeUnitSnapshot,
        cost_override: &TradeCostOverride<'_>,
    ) -> Result<(), PortfolioError> {
        if let Some(spec) = cost_override.cost_stress {
            CostStressSpec::new(
                spec.label.clone(),
                spec.commission_per_leg_side,
                spec.half_spread_pct,
            )
            .map_err(PortfolioError::InvalidConfig)?;
        }
        self.check_clock(ts)?;
        let PlannedStrategyEntry { strategy_id, sized } = planned;
        let SizedEntry {
            trade_id,
            decision,
            risk_estimate,
            unit_min_capital,
            is_entry_clean,
        } = sized;
        if !self.strategy_stats.contains_key(&strategy_id) {
            return Err(unknown_strategy(&strategy_id));
        }
        if snap.trade_id != trade_id {
            return Err(PortfolioError::InvalidInput(format!(
                "snapshot '{}' does not match the sized entry '{trade_id}'",
                snap.trade_id
            )));
        }
        let q = decision.final_contracts;
        if q > 0 && self.open_positions.contains_key(&snap.trade_id) {
            return Err(PortfolioError::DuplicateTradeId {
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
            let c_min = unit_min_capital.ok_or_else(|| PortfolioError::MissingRequiredField {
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
                        settlement: PositionSettlement::Resolved {
                            scaled_net_pnl: pnl.net,
                            cum_mtm_booked: Decimal::ZERO,
                            daily_marks: snap
                                .daily_marks
                                .as_ref()
                                .filter(|_| can_use_marks(snap, include_hedge))
                                .cloned(),
                            mark_cursor: 0,
                        },
                    },
                );
            }
        }

        self.count_decision(&strategy_id, &decision)?;

        if let Some(history) = history {
            if zero_duration {
                self.closed_by_strategy
                    .entry(strategy_id)
                    .or_default()
                    .push(history);
            } else {
                self.pending_history.insert(
                    snap.trade_id.clone(),
                    (strategy_id, snap.exit_time, history),
                );
            }
        }
        self.decisions.push(decision);
        self.last_event_ts = Some(ts);
        Ok(())
    }

    fn count_decision(
        &mut self,
        strategy_id: &str,
        decision: &SizingDecision,
    ) -> Result<(), PortfolioError> {
        let stats = self.stats_mut(strategy_id)?;
        match decision.skip_reason {
            None if decision.final_contracts > 0 => stats.trades_executed += 1,
            Some(SkipReason::MinLotExceedsRiskBudget) => stats.trades_skipped_min_lot += 1,
            Some(SkipReason::InsufficientBpr) => stats.trades_skipped_bpr += 1,
            None
            | Some(SkipReason::HygieneExcluded)
            | Some(SkipReason::MissingRiskEstimate)
            | Some(SkipReason::MaxContractsZero)
            | Some(SkipReason::ZeroAllocationWeight) => {}
        }
        Ok(())
    }

    /// Record a `q == 0` decision whose lifecycle was never simulated.
    pub(crate) fn record_skipped_entry(
        &mut self,
        ts: DateTime<Utc>,
        planned: PlannedStrategyEntry,
    ) -> Result<(), PortfolioError> {
        self.check_clock(ts)?;
        let decision = planned.sized.decision;
        if decision.final_contracts > 0 {
            return Err(PortfolioError::InvalidInput(format!(
                "trade '{}' has {} contracts and cannot be recorded as skipped",
                decision.trade_id, decision.final_contracts
            )));
        }
        self.count_decision(&planned.strategy_id, &decision)?;
        self.decisions.push(decision);
        self.last_event_ts = Some(ts);
        Ok(())
    }

    /// Record a sized position whose lifecycle failed: its capital stays reserved until the
    /// scheduled exit, and no P&L, trade record or return history is ever booked for it.
    pub(crate) fn record_unresolved_exit(
        &mut self,
        ts: DateTime<Utc>,
        planned: PlannedStrategyEntry,
        failure: UnresolvedExitInput,
    ) -> Result<(), PortfolioError> {
        self.check_clock(ts)?;
        let PlannedStrategyEntry { strategy_id, sized } = planned;
        let SizedEntry {
            trade_id,
            decision,
            risk_estimate,
            unit_min_capital,
            is_entry_clean: _,
        } = sized;
        if !self.strategy_stats.contains_key(&strategy_id) {
            return Err(unknown_strategy(&strategy_id));
        }
        let q = decision.final_contracts;
        if q == 0 || failure.scheduled_exit_time < ts {
            return Err(PortfolioError::InvalidInput(format!(
                "trade '{trade_id}' cannot be unresolved with {q} contracts and scheduled exit {}",
                failure.scheduled_exit_time
            )));
        }
        if self.open_positions.contains_key(&trade_id) {
            return Err(PortfolioError::DuplicateTradeId {
                trade_id,
                context: "Portfolio open positions",
            });
        }
        let c_min = unit_min_capital.ok_or_else(|| PortfolioError::MissingRequiredField {
            field: "unit_min_capital",
            trade_id: trade_id.clone(),
        })?;
        let capital_committed = c_min * Decimal::from(q);
        if failure.scheduled_exit_time > ts {
            self.open_positions.insert(
                trade_id.clone(),
                OpenPosition {
                    strategy_id: strategy_id.clone(),
                    exit_time: failure.scheduled_exit_time,
                    contracts: q,
                    capital_committed,
                    risk_committed: risk_estimate.map(|e| e.amount * f64::from(q)),
                    settlement: PositionSettlement::UnresolvedExit,
                },
            );
        }
        self.stats_mut(&strategy_id)?.trades_unresolved_exit += 1;
        self.unresolved_exits.push(UnresolvedExitRecord {
            strategy_id,
            trade_id,
            symbol: failure.symbol,
            vehicle_id: failure.vehicle_id,
            entry_time: decision.entry_time,
            scheduled_exit_time: failure.scheduled_exit_time,
            decision: decision.clone(),
            capital_committed,
            reason: failure.reason,
            details: failure.details,
            phase: failure.phase,
        });
        self.decisions.push(decision);
        self.last_event_ts = Some(ts);
        Ok(())
    }

    /// Book each open position's marks dated on or before `date`.
    pub(crate) fn book_daily_marks(&mut self, date: NaiveDate) {
        for pos in self.open_positions.values_mut() {
            match &mut pos.settlement {
                PositionSettlement::Resolved {
                    cum_mtm_booked,
                    daily_marks: Some(marks),
                    mark_cursor,
                    ..
                } => {
                    while let Some(mark) = marks.get(*mark_cursor).filter(|m| m.date <= date) {
                        let mtm = unit_daily_mtm(mark, self.config.include_hedge_pnl)
                            * Decimal::from(pos.contracts);
                        self.equity += mtm;
                        *cum_mtm_booked += mtm;
                        if let Some(stats) = self.strategy_stats.get_mut(&pos.strategy_id) {
                            stats.realized_pnl += mtm;
                        }
                        *mark_cursor += 1;
                    }
                }
                PositionSettlement::Resolved {
                    daily_marks: None, ..
                }
                | PositionSettlement::UnresolvedExit => {}
            }
        }
    }

    /// Append an end-of-day point on trading days, or on any day when `force_record`.
    pub(crate) fn record_eod(
        &mut self,
        date: NaiveDate,
        force_record: bool,
    ) -> Result<(), PortfolioError> {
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
    ) -> Result<(), PortfolioError> {
        for ts in schedule.timestamps_on(date) {
            self.settle_exits(ts, schedule.exits_at(ts))?;
            if let Some(batches) = schedule.entries_at(ts) {
                for planned in self.size_entries(ts, &batches, budget_policy)? {
                    let snap = schedule.snapshot(&planned.sized.trade_id).ok_or_else(|| {
                        PortfolioError::InvalidInput(format!(
                            "no snapshot scheduled for trade '{}'",
                            planned.sized.trade_id
                        ))
                    })?;
                    self.open_or_settle_position(ts, planned, snap, cost_override)?;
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
        self.unresolved_exits.sort_by(|a, b| {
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
            unresolved_exits: self.unresolved_exits,
        }
    }
}

fn unknown_strategy(id: &str) -> PortfolioError {
    PortfolioError::InvalidInput(format!("unknown strategy_id '{id}'"))
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
