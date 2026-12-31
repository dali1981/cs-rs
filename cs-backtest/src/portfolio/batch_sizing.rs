//! Single owner of sizing one strategy's simultaneous entries from entry-observable data.

use cs_domain::portfolio::{
    EntryOrdering, EntryUnitSnapshot, RiskTargetPolicy, SizingDecision, SkipReason, UnitRiskMeasure,
};
use cs_position::sizing::{
    compute_entry_min_capital_floor, entry_hygiene_flags_for_snapshot, ClosedUnitReturn,
    PositionSizer, SizingBudgetContext, UnitRiskEstimate, UnitRiskEstimator,
};
use rust_decimal::Decimal;

const DEFAULT_PAIRWISE_CORR: f64 = 0.35;

pub(crate) struct PolicyLimits {
    pub max_bpr_utilization: f64,
    pub max_open_risk_pct: Option<f64>,
    pub assumed_pairwise_corr: f64,
}

pub(crate) fn policy_limits(policy: &RiskTargetPolicy) -> PolicyLimits {
    let (max_bpr_utilization, max_open_risk_pct, assumed_pairwise_corr) = match *policy {
        RiskTargetPolicy::TargetAnnualizedVol {
            assumed_pairwise_corr,
            max_bpr_utilization,
            ..
        } => (max_bpr_utilization, None, assumed_pairwise_corr),
        RiskTargetPolicy::FixedFractionalRisk {
            max_open_risk_pct,
            max_bpr_utilization,
            ..
        } => (
            max_bpr_utilization,
            Some(max_open_risk_pct),
            DEFAULT_PAIRWISE_CORR,
        ),
        RiskTargetPolicy::BprCapped {
            max_bpr_utilization,
            ..
        } => (max_bpr_utilization, None, DEFAULT_PAIRWISE_CORR),
    };
    PolicyLimits {
        max_bpr_utilization,
        max_open_risk_pct,
        assumed_pairwise_corr,
    }
}

/// The capital pool one strategy sizes against at one instant.
pub(crate) enum StrategyBudget<'a> {
    /// The allocator gave this strategy nothing; every entry is skipped.
    ZeroWeight { allocated_equity: Decimal },
    Active {
        equity: Decimal,
        available_bpr: Decimal,
        available_risk_budget: Option<f64>,
        policy: &'a RiskTargetPolicy,
        assumed_pairwise_corr: f64,
    },
}

pub(crate) struct BatchSizingParams<'a> {
    pub budget: StrategyBudget<'a>,
    pub open_count: usize,
    pub unit_risk_measure: UnitRiskMeasure,
    pub entry_ordering: EntryOrdering,
    pub min_capital_floor: Decimal,
    pub risk_estimator: &'a UnitRiskEstimator,
    pub sizer: &'a PositionSizer,
    pub closed_unit_returns: &'a [ClosedUnitReturn],
}

pub(crate) struct SizedEntry {
    pub trade_id: String,
    pub decision: SizingDecision,
    pub risk_estimate: Option<UnitRiskEstimate>,
    pub unit_min_capital: Option<Decimal>,
    pub is_entry_clean: bool,
}

struct Prepared<'a> {
    snap: &'a EntryUnitSnapshot,
    is_clean: bool,
    min_capital: Option<Decimal>,
    risk_est: Option<UnitRiskEstimate>,
}

impl<'a> Prepared<'a> {
    fn sized(&self, decision: SizingDecision) -> SizedEntry {
        SizedEntry {
            trade_id: self.snap.trade_id.clone(),
            decision,
            risk_estimate: self.risk_est,
            unit_min_capital: self.min_capital,
            is_entry_clean: self.is_clean,
        }
    }
}

/// Capital still unspent in the pool.
struct Remaining {
    bpr: Decimal,
    risk: Option<f64>,
}

impl Remaining {
    fn spend(
        &mut self,
        contracts: u32,
        min_capital: Option<Decimal>,
        risk_est: Option<UnitRiskEstimate>,
    ) {
        if contracts == 0 {
            return;
        }
        if let Some(c_min) = min_capital {
            self.bpr = (self.bpr - c_min * Decimal::from(contracts)).max(Decimal::ZERO);
        }
        if let (Some(rem), Some(r)) = (&mut self.risk, risk_est) {
            *rem = (*rem - r.amount * f64::from(contracts)).max(0.0);
        }
    }
}

/// Size `batch` in canonical `(symbol, trade_id)` order, so input row order never matters.
pub(crate) fn size_simultaneous_batch<'a>(
    batch: &[&'a EntryUnitSnapshot],
    params: BatchSizingParams<'_>,
) -> Vec<SizedEntry> {
    let mut sorted = batch.to_vec();
    sorted.sort_by(|a, b| {
        a.symbol
            .cmp(&b.symbol)
            .then_with(|| a.trade_id.cmp(&b.trade_id))
    });
    let mut prepared: Vec<Prepared<'a>> = sorted
        .into_iter()
        .map(|snap| {
            // Strictly entry-observable hygiene and margin fields (ZERO exit/peak look-ahead).
            let is_clean =
                entry_hygiene_flags_for_snapshot(snap, params.min_capital_floor).is_empty();
            let min_capital = compute_entry_min_capital_floor(snap);
            let risk_est = if is_clean {
                params.risk_estimator.estimate_from_snapshot(
                    snap,
                    params.unit_risk_measure,
                    min_capital,
                    params.closed_unit_returns,
                )
            } else {
                None
            };
            Prepared {
                snap,
                is_clean,
                min_capital,
                risk_est,
            }
        })
        .collect();

    match params.budget {
        StrategyBudget::ZeroWeight { allocated_equity } => prepared
            .iter()
            .map(|p| {
                let skip_reason = if p.is_clean {
                    SkipReason::ZeroAllocationWeight
                } else {
                    SkipReason::HygieneExcluded
                };
                p.sized(SizingDecision {
                    trade_id: p.snap.trade_id.clone(),
                    entry_time: p.snap.entry_time,
                    equity_at_entry: allocated_equity,
                    unit_min_capital: p.min_capital,
                    unit_risk_estimate: p.risk_est.map(|e| e.amount),
                    risk_estimate_source: p.risk_est.map(|e| e.source),
                    continuous_contracts: Some(0.0),
                    risk_limited_contracts: 0,
                    bpr_limited_contracts: 0,
                    final_contracts: 0,
                    skip_reason: Some(skip_reason),
                })
            })
            .collect(),
        StrategyBudget::Active {
            equity,
            available_bpr,
            available_risk_budget,
            policy,
            assumed_pairwise_corr,
        } => {
            let k_hat =
                (params.open_count + prepared.iter().filter(|p| p.is_clean).count()).max(1) as f64;
            let k_eff = k_hat * (1.0 + (k_hat - 1.0) * assumed_pairwise_corr);
            let decide = |p: &Prepared<'a>, bpr: Decimal, risk: Option<f64>| {
                params.sizer.decide(
                    policy,
                    p.snap,
                    p.is_clean,
                    p.min_capital,
                    p.risk_est,
                    SizingBudgetContext {
                        equity,
                        available_bpr: bpr,
                        available_risk_budget: risk,
                        effective_concurrent_slots: k_eff,
                    },
                )
            };

            match params.entry_ordering {
                EntryOrdering::EqualSharePreAllocate => {
                    let n_elig = prepared
                        .iter()
                        .filter(|p| p.is_clean && p.min_capital.is_some())
                        .count();
                    let share_bpr = if n_elig > 0 {
                        available_bpr / Decimal::from(n_elig as u64)
                    } else {
                        Decimal::ZERO
                    };
                    let share_risk =
                        available_risk_budget.map(
                            |r| {
                                if n_elig > 0 {
                                    r / n_elig as f64
                                } else {
                                    0.0
                                }
                            },
                        );

                    // Pass 1: symmetric equal-share pre-allocation across both BPR and risk pools.
                    let mut decisions: Vec<SizingDecision> = prepared
                        .iter()
                        .map(|p| decide(p, share_bpr, share_risk))
                        .collect();
                    let (mut used_bpr, mut used_risk) = (Decimal::ZERO, 0.0);
                    for (p, d) in prepared.iter().zip(&decisions) {
                        if d.final_contracts > 0 {
                            if let Some(c_min) = p.min_capital {
                                used_bpr += c_min * Decimal::from(d.final_contracts);
                            }
                            if let Some(r) = p.risk_est {
                                used_risk += r.amount * f64::from(d.final_contracts);
                            }
                        }
                    }

                    // Pass 2: one deterministic water-filling pass over the unused remainder,
                    // cheapest `entry_min_capital` first, then `trade_id`.
                    let mut rem = Remaining {
                        bpr: (available_bpr - used_bpr).max(Decimal::ZERO),
                        risk: available_risk_budget.map(|r| (r - used_risk).max(0.0)),
                    };
                    let has_rem_risk = rem.risk.is_some_and(|r| r > 0.0);
                    if rem.bpr > Decimal::ZERO || has_rem_risk {
                        let mut retry: Vec<usize> = (0..prepared.len())
                            .filter(|&i| {
                                let reason = decisions[i].skip_reason;
                                prepared[i].is_clean
                                    && (reason == Some(SkipReason::InsufficientBpr)
                                        || (has_rem_risk
                                            && reason == Some(SkipReason::MinLotExceedsRiskBudget)))
                            })
                            .collect();
                        retry.sort_by(|&a, &b| {
                            let ca = prepared[a].min_capital.unwrap_or(Decimal::MAX);
                            let cb = prepared[b].min_capital.unwrap_or(Decimal::MAX);
                            ca.cmp(&cb).then_with(|| {
                                prepared[a].snap.trade_id.cmp(&prepared[b].snap.trade_id)
                            })
                        });
                        for i in retry {
                            let p = &prepared[i];
                            let again = decide(p, rem.bpr, rem.risk);
                            if again.final_contracts > 0 {
                                rem.spend(again.final_contracts, p.min_capital, p.risk_est);
                                decisions[i] = again;
                            }
                        }
                    }
                    prepared
                        .iter()
                        .zip(decisions)
                        .map(|(p, d)| p.sized(d))
                        .collect()
                }
                EntryOrdering::Alphabetical | EntryOrdering::EntryScoreDesc => {
                    if params.entry_ordering == EntryOrdering::EntryScoreDesc {
                        prepared.sort_by(|a, b| {
                            let sa = a.snap.entry_score.unwrap_or(f64::NEG_INFINITY);
                            let sb = b.snap.entry_score.unwrap_or(f64::NEG_INFINITY);
                            sb.total_cmp(&sa)
                                .then_with(|| a.snap.symbol.cmp(&b.snap.symbol))
                                .then_with(|| a.snap.trade_id.cmp(&b.snap.trade_id))
                        });
                    }
                    let mut rem = Remaining {
                        bpr: available_bpr.max(Decimal::ZERO),
                        risk: available_risk_budget.map(|r| r.max(0.0)),
                    };
                    prepared
                        .iter()
                        .map(|p| {
                            let decision = decide(p, rem.bpr, rem.risk);
                            rem.spend(decision.final_contracts, p.min_capital, p.risk_est);
                            p.sized(decision)
                        })
                        .collect()
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portfolio::pnl::tests::snap;
    use cs_domain::portfolio::TradeUnitSnapshot;

    fn policy(max_single_trade_bpr_pct: f64) -> RiskTargetPolicy {
        RiskTargetPolicy::BprCapped {
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct,
            max_contracts_per_trade: None,
        }
    }

    fn size(
        batch: &[&TradeUnitSnapshot],
        ordering: EntryOrdering,
        budget: StrategyBudget<'_>,
    ) -> Vec<SizedEntry> {
        let owned: Vec<EntryUnitSnapshot> = batch.iter().map(|s| s.to_entry_snapshot()).collect();
        let batch: Vec<&EntryUnitSnapshot> = owned.iter().collect();
        let estimator = UnitRiskEstimator::new(0.05).unwrap();
        size_simultaneous_batch(
            &batch,
            BatchSizingParams {
                budget,
                open_count: 0,
                unit_risk_measure: UnitRiskMeasure::MaxLossOrMargin,
                entry_ordering: ordering,
                min_capital_floor: Decimal::from(50),
                risk_estimator: &estimator,
                sizer: &PositionSizer,
                closed_unit_returns: &[],
            },
        )
    }

    fn active(
        policy: &RiskTargetPolicy,
        bpr: i64,
        available_risk_budget: Option<f64>,
    ) -> StrategyBudget<'_> {
        StrategyBudget::Active {
            equity: Decimal::from(100_000),
            available_bpr: Decimal::from(bpr),
            available_risk_budget,
            policy,
            assumed_pairwise_corr: 0.35,
        }
    }

    fn contracts(out: &[SizedEntry]) -> Vec<(String, u32)> {
        out.iter()
            .map(|e| (e.trade_id.clone(), e.decision.final_contracts))
            .collect()
    }

    fn trade(id: &str, cap: i64) -> TradeUnitSnapshot {
        snap(id, 4, 6, Decimal::from(100), Decimal::from(cap))
    }

    #[test]
    fn zero_weight_skips_but_keeps_the_fields_causal_history_needs() {
        let clean = trade("a", 1000);
        let dirty = trade("b", 10); // below the 50 floor
        let out = size(
            &[&dirty, &clean],
            EntryOrdering::EqualSharePreAllocate,
            StrategyBudget::ZeroWeight {
                allocated_equity: Decimal::ZERO,
            },
        );
        let reasons: Vec<_> = out.iter().map(|e| e.decision.skip_reason).collect();
        assert_eq!(
            reasons,
            [
                Some(SkipReason::ZeroAllocationWeight),
                Some(SkipReason::HygieneExcluded)
            ]
        );
        assert!(out[0].is_entry_clean && !out[1].is_entry_clean);
        assert_eq!(out[0].unit_min_capital, Some(Decimal::from(1000)));
    }

    #[test]
    fn equal_share_retries_skipped_trades_cheapest_first_and_ignores_input_order() {
        let p = RiskTargetPolicy::FixedFractionalRisk {
            risk_pct_per_trade: 0.50,
            max_open_risk_pct: 1.0,
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct: 0.50,
            max_contracts_per_trade: None,
        };
        // Shares of 4000 buy 4 lots of "b" and none of "a" or "c". The 8000 left buys the cheaper
        // "c" first, although "a" sorts earlier, and then not "a".
        let (a, b, c) = (trade("a", 5000), trade("b", 1000), trade("c", 4500));
        for (bpr, risk, reason) in [
            (12_000, 1_000_000.0, SkipReason::InsufficientBpr),
            (1_000_000, 12_000.0, SkipReason::MinLotExceedsRiskBudget),
        ] {
            let run = |batch: [&TradeUnitSnapshot; 3]| {
                let out = size(
                    &batch,
                    EntryOrdering::EqualSharePreAllocate,
                    active(&p, bpr, Some(risk)),
                );
                (contracts(&out), out[0].decision.skip_reason)
            };
            let expected = [("a", 0), ("b", 4), ("c", 1)].map(|(id, n)| (id.to_string(), n));
            let (sized, skip_a) = run([&a, &b, &c]);
            assert_eq!(sized, expected);
            assert_eq!(skip_a, Some(reason));
            assert_eq!(run([&c, &b, &a]).0, expected);
        }
    }

    #[test]
    fn equal_share_does_not_retry_a_risk_labelled_skip_without_a_risk_budget() {
        // `BprCapped` labels a buying-power shortfall `MinLotExceedsRiskBudget`; with no risk
        // budget it is not retried, although 3000 is left over (owner decision, S02).
        let p = policy(0.50);
        let (cheap, dear) = (trade("b", 1000), trade("a", 3000));
        let out = size(
            &[&cheap, &dear],
            EntryOrdering::EqualSharePreAllocate,
            active(&p, 5000, None),
        );
        assert_eq!(
            contracts(&out),
            [("a".to_string(), 0), ("b".to_string(), 2)]
        );
    }

    #[test]
    fn sequential_orderings_allocate_in_their_own_order() {
        let p = policy(0.50);
        let a = trade("a", 1000);
        let mut b = trade("b", 1000);
        b.entry_score = Some(9.0);
        let out = size(
            &[&b, &a],
            EntryOrdering::Alphabetical,
            active(&p, 1500, None),
        );
        assert_eq!(
            contracts(&out),
            [("a".to_string(), 1), ("b".to_string(), 0)]
        );
        let out = size(
            &[&a, &b],
            EntryOrdering::EntryScoreDesc,
            active(&p, 1500, None),
        );
        assert_eq!(
            contracts(&out),
            [("b".to_string(), 1), ("a".to_string(), 0)]
        );
    }

    #[test]
    fn policy_limits_cover_every_variant() {
        let vol = RiskTargetPolicy::TargetAnnualizedVol {
            target_ann_vol: 0.15,
            assumed_pairwise_corr: 0.5,
            max_bpr_utilization: 0.7,
            max_single_trade_bpr_pct: 0.2,
            stress_to_sigma_divisor: 2.5,
            max_contracts_per_trade: None,
        };
        let fixed = RiskTargetPolicy::FixedFractionalRisk {
            risk_pct_per_trade: 0.02,
            max_open_risk_pct: 0.15,
            max_bpr_utilization: 0.6,
            max_single_trade_bpr_pct: 0.25,
            max_contracts_per_trade: None,
        };
        let limits = |p| {
            let l = policy_limits(p);
            (
                l.max_bpr_utilization,
                l.max_open_risk_pct,
                l.assumed_pairwise_corr,
            )
        };
        assert_eq!(limits(&vol), (0.7, None, 0.5));
        assert_eq!(limits(&fixed), (0.6, Some(0.15), 0.35));
        assert_eq!(limits(&policy(0.5)), (0.80, None, 0.35));
    }
}
