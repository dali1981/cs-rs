//! Strictly causal ex-ante 1-contract unit risk estimation and snapshot conversion.

use chrono::{DateTime, NaiveDate, Utc};
use cs_analytics::stress_loss::{compute_bs_stress_loss, StressLegInput};
use cs_domain::datetime::EASTERN;
use cs_domain::portfolio::{
    EntryUnitSnapshot, RiskEstimateSource, TradeUnitSnapshot, UnitHygieneFlag, UnitRiskMeasure,
};
use cs_domain::trade::CompositeTrade;
use cs_domain::{
    has_entry_static_arb_violation, sample_std, CallPut, HedgeCapitalBasis, LegPosition, OptionLeg,
    Strike, StructuredTrade, StructuredTradeResult, SurfaceFeatureSnapshot, TradingCalendar,
    CONTRACT_MULTIPLIER,
};
use cs_domain::{LegExecutionRecord, PerContract, PerShare};
use cs_pricing::composite_pricer::CompositePricing;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use crate::settlement::structured_trade_impl::capital_required_per_contract;

const TRADING_DAYS_PER_YEAR: f64 = 252.0;

/// Realized 1-contract unit return paired with its trading-day holding horizon
/// for horizon-normalized causal rolling volatility estimation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClosedUnitReturn {
    pub unit_return: f64,
    pub hold_trading_days: u32,
}

impl ClosedUnitReturn {
    /// Normalize the holding-period unit return to a 1-trading-day equivalent return (`r / sqrt(H)`).
    pub fn daily_normalized(&self) -> f64 {
        let h = f64::from(self.hold_trading_days.max(1));
        self.unit_return / h.sqrt()
    }
}

/// Ex-ante 1-contract dollar risk estimate paired with explicit provenance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitRiskEstimate {
    pub amount: f64,
    pub source: RiskEstimateSource,
}

/// Strictly causal estimator for 1-contract (`100`-multiplier) unit risk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitRiskEstimator {
    pub risk_free_rate: f64,
}

impl UnitRiskEstimator {
    pub fn new(risk_free_rate: f64) -> Result<Self, String> {
        if !risk_free_rate.is_finite() {
            return Err(format!(
                "risk_free_rate must be finite, got {risk_free_rate}"
            ));
        }
        Ok(Self { risk_free_rate })
    }

    /// Estimate 1-contract dollar risk strictly from `snapshot` and `prior_closed_unit_returns`.
    ///
    /// Invariant: callers MUST pass only returns of trades with `exit_time <= snapshot.entry_time`.
    /// For `CausalRollingVol`, prior returns are normalized to 1-day vol via `r_i / sqrt(H_i)` and
    /// rescaled to the candidate trade's holding period via `sqrt(H_new)`.
    pub fn estimate_from_snapshot(
        &self,
        snapshot: &EntryUnitSnapshot,
        measure: UnitRiskMeasure,
        min_capital: Option<Decimal>,
        prior_closed_unit_returns: &[ClosedUnitReturn],
    ) -> Option<UnitRiskEstimate> {
        match measure {
            UnitRiskMeasure::BsStressLoss => snapshot
                .ex_ante_stress_loss
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|amount| UnitRiskEstimate {
                    amount,
                    source: RiskEstimateSource::BsStressLoss,
                }),
            UnitRiskMeasure::MaxLossOrMargin => {
                max_loss_or_margin_estimate(snapshot.theoretical_max_loss, min_capital)
            }
            UnitRiskMeasure::CausalRollingVol {
                window_trades,
                min_closed_trades,
            } => {
                if let Some(c_min) = min_capital
                    .filter(|c| *c > Decimal::ZERO)
                    .and_then(|c| c.to_f64())
                    .filter(|v| v.is_finite() && *v > 0.0)
                {
                    let slice = match window_trades {
                        Some(w) if prior_closed_unit_returns.len() > w => {
                            &prior_closed_unit_returns[prior_closed_unit_returns.len() - w..]
                        }
                        _ => prior_closed_unit_returns,
                    };
                    if slice.len() >= min_closed_trades {
                        let daily_rets: Vec<f64> = slice
                            .iter()
                            .map(ClosedUnitReturn::daily_normalized)
                            .filter(|v| v.is_finite())
                            .collect();
                        if daily_rets.len() >= min_closed_trades {
                            if let Some(daily_std) = sample_std(&daily_rets) {
                                let hold_scale =
                                    f64::from(snapshot.hold_trading_days.max(1)).sqrt();
                                let dollar_vol = daily_std * hold_scale * c_min;
                                if dollar_vol.is_finite() && dollar_vol > 0.0 {
                                    return Some(UnitRiskEstimate {
                                        amount: dollar_vol,
                                        source: RiskEstimateSource::CausalRollingVol,
                                    });
                                }
                            }
                        }
                    }
                }
                // Warm-up: explicitly tag fallback provenance rather than returning a silent guess.
                if let Some(stress) = snapshot
                    .ex_ante_stress_loss
                    .filter(|v| v.is_finite() && *v > 0.0)
                {
                    return Some(UnitRiskEstimate {
                        amount: stress,
                        source: RiskEstimateSource::WarmupStress,
                    });
                }
                max_loss_or_margin_estimate(snapshot.theoretical_max_loss, min_capital)
            }
        }
    }

    /// Estimate 1-contract dollar risk directly from a `StructuredTradeResult`.
    ///
    /// Computes exact Black-Scholes scenario stress-loss from entry legs when `BsStressLoss`
    /// or `CausalRollingVol` warm-up is requested.
    pub fn estimate_from_result(
        &self,
        result: &StructuredTradeResult,
        hedge_basis: HedgeCapitalBasis,
        hedge_margin_rate: f64,
        measure: UnitRiskMeasure,
        prior_closed_unit_returns: &[ClosedUnitReturn],
    ) -> Result<Option<UnitRiskEstimate>, String> {
        let snapshot = unit_snapshot_from_structured_result(
            result,
            hedge_basis,
            hedge_margin_rate,
            self.risk_free_rate,
        )?;
        let entry = snapshot.to_entry_snapshot();
        let min_capital = compute_entry_min_capital_floor(&entry);
        Ok(self.estimate_from_snapshot(&entry, measure, min_capital, prior_closed_unit_returns))
    }
}

fn max_loss_or_margin_estimate(
    theoretical_max_loss: Option<Decimal>,
    min_capital: Option<Decimal>,
) -> Option<UnitRiskEstimate> {
    if let Some(ml) = theoretical_max_loss
        .filter(|v| *v > Decimal::ZERO)
        .and_then(|v| v.to_f64())
        .filter(|v| v.is_finite() && *v > 0.0)
    {
        return Some(UnitRiskEstimate {
            amount: ml,
            source: RiskEstimateSource::MaxLoss,
        });
    }
    min_capital
        .filter(|v| *v > Decimal::ZERO)
        .and_then(|v| v.to_f64())
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|amount| UnitRiskEstimate {
            amount,
            source: RiskEstimateSource::RegTMargin,
        })
}

/// Compute unavoidable minimum capital floor `C_min` for a single 1-contract lot.
///
/// Mirrors SPEC §3.1:
/// - Long debit (`entry_net_cost >= 0`): `max(entry_net_cost, theoretical_max_loss) + hedge_cap`
/// - Short defined-risk credit (`IronButterfly`, `Vertical`, `Butterfly`, or defined `theoretical_max_loss`):
///   `theoretical_max_loss + hedge_cap` (falling back to `capital_required_val` only when max-loss absent)
/// - Short undefined-risk (`Straddle`, `Strangle`, `Calendar`, `CalendarStraddle` with no max-loss):
///   `capital_required_val + hedge_cap` (where `capital_required_val` carries `max(RegT_Initial, BPR_Peak_Option)`)
///
/// Never clamps tiny floors up to `$50`; hygiene tagging flags `< min_capital_floor_threshold`.
/// When `include_hedge_pnl == true` and `hedge_pnl` is present while `hedge_capital` is missing,
/// returns `None` (never silently `$0`). When `include_hedge_pnl == false`, `hedge_capital` is
/// excluded so option-only returns share an option-only denominator.
pub fn compute_min_capital_floor(
    snapshot: &TradeUnitSnapshot,
    include_hedge_pnl: bool,
) -> Option<Decimal> {
    let hedge_cap = if include_hedge_pnl {
        match snapshot.hedge_capital {
            Some(cap) => cap,
            None if snapshot.hedge_pnl.is_some() => return None,
            None => Decimal::ZERO,
        }
    } else {
        Decimal::ZERO
    };
    if hedge_cap < Decimal::ZERO {
        return None;
    }

    let opt_floor = if snapshot.entry_net_cost >= Decimal::ZERO {
        match snapshot.theoretical_max_loss {
            Some(ml) => snapshot.entry_net_cost.max(ml),
            None => snapshot.entry_net_cost,
        }
    } else if let Some(ml) = snapshot.theoretical_max_loss {
        ml
    } else {
        snapshot.capital_required_val?
    };

    if opt_floor <= Decimal::ZERO {
        return None;
    }
    let total = opt_floor + hedge_cap;
    (total > Decimal::ZERO).then_some(total)
}

/// Compute strictly entry-observable minimum capital floor for Stage 2 causal sizing and BPR reservation.
///
/// Uses `snapshot.entry_initial_margin` directly (never falls back to ex-post `capital_required_val`,
/// post-entry `bpr_timeline` peaks, or post-entry `hedge_capital`).
pub fn compute_entry_min_capital_floor(snapshot: &EntryUnitSnapshot) -> Option<Decimal> {
    snapshot.entry_initial_margin.filter(|m| *m > Decimal::ZERO)
}

/// Compute 1-lot 1-sigma expected underlying dollar move: `100 * S_0 * sigma_ATM * sqrt(H / 252)`.
pub fn compute_expected_move_100x(
    spot_at_entry: f64,
    atm_iv_front: Option<f64>,
    hold_trading_days: u32,
) -> Option<f64> {
    if !spot_at_entry.is_finite() || spot_at_entry <= 0.0 || hold_trading_days == 0 {
        return None;
    }
    let iv = atm_iv_front.filter(|v| v.is_finite() && *v > 0.0)?;
    let em = f64::from(CONTRACT_MULTIPLIER)
        * spot_at_entry
        * iv
        * (f64::from(hold_trading_days) / TRADING_DAYS_PER_YEAR).sqrt();
    (em.is_finite() && em > 0.0).then_some(em)
}

/// Compute explicit hygiene exclusion flags for a single 1-contract snapshot.
pub fn hygiene_flags_for_snapshot(
    snapshot: &TradeUnitSnapshot,
    min_capital_floor_threshold: Decimal,
    include_hedge_pnl: bool,
) -> Vec<UnitHygieneFlag> {
    let mut flags = Vec::new();

    let invalid_timing_or_spot = !snapshot.spot_at_entry.is_finite()
        || snapshot.spot_at_entry <= 0.0
        || snapshot.exit_time < snapshot.entry_time
        || snapshot.exit_date < snapshot.entry_date
        || snapshot.hold_trading_days == 0
        || snapshot.n_legs == 0;
    if invalid_timing_or_spot {
        flags.push(UnitHygieneFlag::InvalidSpotOrTiming);
    }

    let unit_pnl = if include_hedge_pnl {
        snapshot.total_pnl_with_hedge.unwrap_or(snapshot.net_pnl)
    } else {
        snapshot.net_pnl
    };
    if unit_pnl.to_f64().is_none_or(|v| !v.is_finite()) {
        flags.push(UnitHygieneFlag::NonFinitePnl);
    }

    match compute_min_capital_floor(snapshot, include_hedge_pnl) {
        None => flags.push(UnitHygieneFlag::MissingMinCapital),
        Some(c_min) if c_min <= Decimal::ZERO => flags.push(UnitHygieneFlag::MissingMinCapital),
        Some(c_min) if c_min < min_capital_floor_threshold => {
            flags.push(UnitHygieneFlag::BelowMinCapitalFloor);
        }
        Some(_) => {}
    }

    if snapshot.has_static_arb_violation {
        flags.push(UnitHygieneFlag::StaticArbViolation);
    }

    if snapshot.is_0dte_exit {
        flags.push(UnitHygieneFlag::ZeroDteExit);
    }

    flags
}

/// Compute strictly entry-observable hygiene exclusion flags for Stage 2 causal sizing.
///
/// Never inspects exit-time P&L (`net_pnl`, `total_pnl_with_hedge`), post-entry `bpr_timeline` peaks,
/// post-entry `hedge_capital`, or exit-derived `has_static_arb_violation`.
pub fn entry_hygiene_flags_for_snapshot(
    snapshot: &EntryUnitSnapshot,
    min_capital_floor_threshold: Decimal,
) -> Vec<UnitHygieneFlag> {
    let mut flags = Vec::new();

    let invalid_timing_or_spot = !snapshot.spot_at_entry.is_finite()
        || snapshot.spot_at_entry <= 0.0
        || snapshot.exit_time < snapshot.entry_time
        || snapshot.exit_date < snapshot.entry_date
        || snapshot.hold_trading_days == 0
        || snapshot.n_legs == 0;
    if invalid_timing_or_spot {
        flags.push(UnitHygieneFlag::InvalidSpotOrTiming);
    }

    match compute_entry_min_capital_floor(snapshot) {
        None => flags.push(UnitHygieneFlag::MissingMinCapital),
        Some(c_min) if c_min <= Decimal::ZERO => flags.push(UnitHygieneFlag::MissingMinCapital),
        Some(c_min) if c_min < min_capital_floor_threshold => {
            flags.push(UnitHygieneFlag::BelowMinCapitalFloor);
        }
        Some(_) => {}
    }

    if snapshot.entry_static_arb_violation {
        flags.push(UnitHygieneFlag::StaticArbViolation);
    }

    if snapshot.is_0dte_exit {
        flags.push(UnitHygieneFlag::ZeroDteExit);
    }

    flags
}

fn entry_static_arb_from_result(result: &StructuredTradeResult) -> bool {
    let legs: Vec<OptionLeg> = result
        .legs
        .iter()
        .map(|l| OptionLeg::new(l.symbol.clone(), l.strike, l.expiration, l.option_type))
        .collect();
    let leg_refs: Vec<(&OptionLeg, LegPosition)> = legs
        .iter()
        .zip(&result.legs)
        .map(|(leg, l)| (leg, l.position))
        .collect();
    has_entry_static_arb_violation(
        result.structure_kind,
        result.direction,
        result.option_type,
        &leg_refs,
        result.entry_net_cost.to_per_share(),
    )
}

fn is_pure_print_result(result: &StructuredTradeResult) -> bool {
    let pure =
        |s: &cs_domain::LegSources| s.print > 0 && s.parity == 0 && s.surface == 0 && s.stale == 0;
    pure(&result.entry_leg_sources) && pure(&result.exit_leg_sources)
}

fn format_trade_id(
    signal_name: &str,
    vehicle_id: &str,
    symbol: &str,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
) -> String {
    format!(
        "{signal_name}|{vehicle_id}|{symbol}|{}|{}",
        entry_time.timestamp(),
        exit_time.timestamp()
    )
}

/// ET entry and exit dates and the holding period in trading days (at least 1).
fn holding_period(
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
) -> (NaiveDate, NaiveDate, u32) {
    let entry_date = entry_time.with_timezone(&EASTERN).date_naive();
    let exit_date = exit_time.with_timezone(&EASTERN).date_naive();
    let days = TradingCalendar::trading_days_count(entry_date, exit_date).max(1) as u32;
    (entry_date, exit_date, days)
}

/// Option margin of one contract in dollars, from entry-time inputs only.
fn compute_entry_option_margin(
    entry_net_cost: Decimal,
    theoretical_max_loss: Option<Decimal>,
    engine_capital: Option<Decimal>,
) -> Option<Decimal> {
    match theoretical_max_loss {
        Some(ml) if entry_net_cost >= Decimal::ZERO => Some(entry_net_cost.max(ml)),
        Some(ml) => Some(ml),
        None if entry_net_cost >= Decimal::ZERO => Some(entry_net_cost),
        None => engine_capital,
    }
}

/// One leg's stress input; `None` when the leg lacks a usable IV or price.
fn stress_leg(
    strike: Strike,
    expiration: NaiveDate,
    option_type: CallPut,
    position: LegPosition,
    entry_iv: Option<f64>,
    entry_price: PerShare,
    entry_date: NaiveDate,
) -> Option<StressLegInput> {
    let strike = strike.value().to_f64()?;
    let entry_iv = entry_iv.filter(|v| v.is_finite() && *v > 0.0)?;
    let entry_price = entry_price.checked_to_f64()?;
    if !entry_price.is_finite() || entry_price < 0.0 {
        return None;
    }
    Some(StressLegInput {
        is_call: option_type == CallPut::Call,
        strike,
        dte_days_at_entry: (expiration - entry_date).num_days().max(0) as f64,
        entry_iv,
        signed_qty: match position {
            LegPosition::Long => 1,
            LegPosition::Short => -1,
        },
        entry_price,
    })
}

struct StressContext {
    spot_at_entry: f64,
    atm_iv_front: Option<f64>,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
    hold_trading_days: u32,
    risk_free_rate: f64,
    theoretical_max_loss: Option<PerContract>,
}

/// Black-Scholes scenario stress loss; `legs` is `None` when any leg was unusable.
fn compute_bs_stress_from_leg_inputs(
    ctx: StressContext,
    legs: Option<Vec<StressLegInput>>,
) -> Option<f64> {
    let atm_iv = ctx.atm_iv_front.filter(|v| v.is_finite() && *v > 0.0)?;
    let legs = legs.filter(|l| !l.is_empty())?;
    if !ctx.spot_at_entry.is_finite() || ctx.spot_at_entry <= 0.0 {
        return None;
    }
    let hold_calendar_days =
        (ctx.exit_time - ctx.entry_time).num_seconds().max(0) as f64 / 86_400.0;
    let max_loss = ctx
        .theoretical_max_loss
        .filter(|v| *v > PerContract::ZERO)
        .and_then(PerContract::checked_to_f64)
        .filter(|v| v.is_finite() && *v > 0.0);
    compute_bs_stress_loss(
        ctx.spot_at_entry,
        atm_iv,
        ctx.hold_trading_days,
        hold_calendar_days,
        ctx.risk_free_rate,
        f64::from(CONTRACT_MULTIPLIER),
        &legs,
        max_loss,
    )
    .ok()
}

/// Everything known at entry about a priced but not yet simulated trade.
pub struct PreparedEntrySnapshotInput<'a> {
    pub signal_name: &'a str,
    pub trade: &'a StructuredTrade,
    pub entry_pricing: &'a CompositePricing,
    /// Used when the trade's legs carry no symbol.
    pub event_symbol: &'a str,
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub entry_spot: f64,
    pub surface_features: &'a SurfaceFeatureSnapshot,
    pub risk_free_rate: f64,
}

/// The entry snapshot of a priced trade, equal to the one its finished result would give.
/// The margin is option margin only: no hedge capital exists before the lifecycle runs.
pub fn entry_snapshot_from_prepared(input: PreparedEntrySnapshotInput<'_>) -> EntryUnitSnapshot {
    let PreparedEntrySnapshotInput {
        signal_name,
        trade,
        entry_pricing,
        event_symbol,
        entry_time,
        exit_time,
        entry_spot,
        surface_features,
        risk_free_rate,
    } = input;
    let (entry_date, exit_date, hold_trading_days) = holding_period(entry_time, exit_time);
    let symbol = CompositeTrade::symbol(trade).unwrap_or(event_symbol);
    let entry_net_cost = entry_pricing.net_cost.to_per_contract();
    let max_loss = trade
        .theoretical_max_loss_per_share(entry_pricing.net_cost)
        .map(PerShare::to_per_contract);
    let engine_capital =
        capital_required_per_contract(trade, entry_pricing, entry_net_cost, max_loss, entry_spot);
    let legs: Vec<(&OptionLeg, LegPosition)> = trade
        .legs_slice()
        .iter()
        .map(|(leg, position)| (leg, *position))
        .collect();
    let stress_legs = legs
        .iter()
        .zip(&entry_pricing.legs)
        .map(|(&(leg, position), (priced, _))| {
            stress_leg(
                leg.strike,
                leg.expiration,
                leg.option_type,
                position,
                priced.iv,
                priced.price,
                entry_date,
            )
        })
        .collect();
    let ex_ante_stress_loss = compute_bs_stress_from_leg_inputs(
        StressContext {
            spot_at_entry: entry_spot,
            atm_iv_front: surface_features.atm_iv_front.or(entry_pricing.avg_iv),
            entry_time,
            exit_time,
            hold_trading_days,
            risk_free_rate,
            theoretical_max_loss: max_loss,
        },
        stress_legs,
    );

    EntryUnitSnapshot {
        trade_id: format_trade_id(
            signal_name,
            trade.vehicle_id(),
            symbol,
            entry_time,
            exit_time,
        ),
        symbol: symbol.to_string(),
        entry_time,
        exit_time,
        entry_date,
        exit_date,
        hold_trading_days,
        n_legs: trade.legs_slice().len(),
        spot_at_entry: entry_spot,
        entry_initial_margin: compute_entry_option_margin(
            entry_net_cost.value(),
            max_loss.map(PerContract::value),
            engine_capital.map(PerContract::value),
        )
        .filter(|m| *m > Decimal::ZERO),
        theoretical_max_loss: max_loss.map(PerContract::value),
        entry_static_arb_violation: has_entry_static_arb_violation(
            trade.structure_kind(),
            trade.direction(),
            trade.option_type(),
            &legs,
            entry_pricing.net_cost,
        ),
        is_0dte_exit: trade
            .front_expiry()
            .is_some_and(|exp| exp == exit_time.date_naive()),
        ex_ante_stress_loss,
        entry_score: surface_features.iv_term_ratio,
    }
}

/// Convert a `StructuredTradeResult` into a validated self-contained `TradeUnitSnapshot`.
pub fn unit_snapshot_from_structured_result(
    result: &StructuredTradeResult,
    hedge_basis: HedgeCapitalBasis,
    hedge_margin_rate: f64,
    risk_free_rate: f64,
) -> Result<TradeUnitSnapshot, String> {
    let (entry_date, exit_date, hold_trading_days) =
        holding_period(result.entry_time, result.exit_time);
    let atm_iv_front = result
        .surface_features
        .atm_iv_front
        .or(result.iv_entry)
        .filter(|v| v.is_finite() && *v > 0.0);

    let entry_cost = result.entry_net_cost.value();
    let max_loss = result.theoretical_max_loss.map(PerContract::value);
    let engine_capital = result.capital_required_val.map(PerContract::value);
    let (gross_leg_premium_entry, gross_leg_premium_exit) = if result.legs.is_empty() {
        (None, None)
    } else {
        let premium = |price: fn(&LegExecutionRecord) -> PerShare| {
            let sum = result.legs.iter().fold(Decimal::ZERO, |acc, l| {
                acc + price(l).abs().value() * Decimal::from(l.qty.get())
            });
            PerShare::new(sum).to_per_contract().value()
        };
        (
            Some(premium(|l| l.entry_price)),
            Some(premium(|l| l.exit_price)),
        )
    };

    let hedge_capital = match result.hedge_position.as_ref() {
        None if result.hedge_pnl.is_some() => None,
        None => Some(Decimal::ZERO),
        Some(hp) => {
            let cap = hp
                .capital_required(hedge_basis, hedge_margin_rate)
                .ok_or_else(|| {
                    format!(
                        "non-finite hedge capital for {} {}",
                        result.symbol, result.vehicle_id
                    )
                })?;
            Some(cap)
        }
    };

    // Stage 1 ex-post floor: for undefined-risk shorts, take max(RegT_Initial, BPR_Peak_Option)
    // without double-counting hedge.
    let bpr_peak_option = result
        .bpr_timeline
        .as_ref()
        .and_then(|tl| tl.snapshots.iter().map(|s| s.option_initial).max())
        .filter(|v| *v > Decimal::ZERO);
    let capital_required_val = match (engine_capital, bpr_peak_option) {
        (Some(cap), Some(bpr)) => Some(cap.max(bpr)),
        (Some(cap), None) => Some(cap),
        (None, Some(bpr)) => Some(bpr),
        (None, None) => None,
    };

    // Stage 2 strictly entry-observable initial margin (NEVER post-entry BPR peaks or hedge rebalances).
    let entry_opt_margin = compute_entry_option_margin(entry_cost, max_loss, engine_capital);
    let entry_hedge_cap = match result.hedge_position.as_ref() {
        None => Some(Decimal::ZERO),
        Some(hp) => {
            let mut net_shares = 0i64;
            let mut valid = true;
            for h in &hp.hedges {
                if h.timestamp <= result.entry_time {
                    net_shares += i64::from(h.shares);
                }
            }
            if net_shares == 0 {
                Some(Decimal::ZERO)
            } else if !result.spot_at_entry.is_finite()
                || result.spot_at_entry <= 0.0
                || !hedge_margin_rate.is_finite()
                || hedge_margin_rate < 0.0
            {
                valid = false;
                None
            } else {
                let spot_dec = Decimal::try_from(result.spot_at_entry).ok();
                let rate_dec = Decimal::try_from(hedge_margin_rate).ok();
                match (spot_dec, rate_dec) {
                    (Some(s), Some(_)) if net_shares > 0 => Some(Decimal::from(net_shares) * s),
                    (Some(s), Some(r)) => Some(Decimal::from(net_shares.unsigned_abs()) * s * r),
                    _ => {
                        valid = false;
                        None
                    }
                }
            }
            .filter(|_| valid)
        }
    };
    let entry_initial_margin = match (entry_opt_margin, entry_hedge_cap) {
        (Some(opt), Some(h)) if opt > Decimal::ZERO && h >= Decimal::ZERO => Some(opt + h),
        _ => None,
    };

    let ex_ante_stress_loss = compute_bs_stress_from_leg_inputs(
        StressContext {
            spot_at_entry: result.spot_at_entry,
            atm_iv_front,
            entry_time: result.entry_time,
            exit_time: result.exit_time,
            hold_trading_days,
            risk_free_rate,
            theoretical_max_loss: result.theoretical_max_loss,
        },
        result
            .legs
            .iter()
            .map(|leg| {
                stress_leg(
                    leg.strike,
                    leg.expiration,
                    leg.option_type,
                    leg.position,
                    leg.entry_iv,
                    leg.entry_price,
                    entry_date,
                )
            })
            .collect(),
    );

    let trade_id = format_trade_id(
        &result.signal_name,
        &result.vehicle_id,
        &result.symbol,
        result.entry_time,
        result.exit_time,
    );
    let signal_name = if result.signal_name.trim().is_empty() {
        "unnamed_signal".to_string()
    } else {
        result.signal_name.clone()
    };
    let entry_static_arb_violation = entry_static_arb_from_result(result);

    let snapshot = TradeUnitSnapshot {
        trade_id,
        signal_name,
        vehicle_id: result.vehicle_id.clone(),
        symbol: result.symbol.clone(),
        structure_kind: result.structure_kind,
        direction: result.direction,
        entry_time: result.entry_time,
        exit_time: result.exit_time,
        entry_date,
        exit_date,
        hold_trading_days,
        n_legs: result.n_legs,
        spot_at_entry: result.spot_at_entry,
        atm_iv_front,
        entry_net_cost: entry_cost,
        gross_leg_premium_entry,
        gross_leg_premium_exit,
        capital_required_val,
        entry_initial_margin,
        theoretical_max_loss: max_loss,
        hedge_capital,
        gross_pnl: result.gross_pnl.value(),
        trading_costs: result.trading_costs.value(),
        net_pnl: result.pnl.value(),
        hedge_pnl: result.hedge_pnl.map(PerContract::value),
        total_pnl_with_hedge: result.total_pnl_with_hedge.map(PerContract::value),
        has_static_arb_violation: result.has_static_arb_violation,
        entry_static_arb_violation,
        is_0dte_exit: result.is_0dte_exit,
        is_pure_print: is_pure_print_result(result),
        ex_ante_stress_loss,
        entry_score: result.surface_features.iv_term_ratio,
        daily_marks: result.daily_marks.clone(),
    };
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use cs_domain::{StructureKind, TradeDirection};

    fn sample_snapshot(
        structure_kind: StructureKind,
        direction: TradeDirection,
        entry_net_cost: Decimal,
        cap_req: Option<Decimal>,
        max_loss: Option<Decimal>,
        stress: Option<f64>,
    ) -> TradeUnitSnapshot {
        let entry = chrono::Utc.with_ymd_and_hms(2025, 8, 1, 19, 55, 0).unwrap();
        let exit = chrono::Utc.with_ymd_and_hms(2025, 8, 6, 19, 55, 0).unwrap();
        TradeUnitSnapshot {
            trade_id: "t1".to_string(),
            signal_name: "sig".to_string(),
            vehicle_id: "veh".to_string(),
            symbol: "AAPL".to_string(),
            structure_kind,
            direction,
            entry_time: entry,
            exit_time: exit,
            entry_date: entry.date_naive(),
            exit_date: exit.date_naive(),
            hold_trading_days: 3,
            n_legs: 2,
            spot_at_entry: 200.0,
            atm_iv_front: Some(0.35),
            entry_net_cost,
            gross_leg_premium_entry: Some(Decimal::from(800)),
            gross_leg_premium_exit: Some(Decimal::from(500)),
            capital_required_val: cap_req,
            entry_initial_margin: cap_req,
            theoretical_max_loss: max_loss,
            hedge_capital: Some(Decimal::ZERO),
            gross_pnl: Decimal::from(300),
            trading_costs: Decimal::new(260, 2),
            net_pnl: Decimal::new(29740, 2),
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            has_static_arb_violation: false,
            entry_static_arb_violation: false,
            is_0dte_exit: false,
            is_pure_print: true,
            ex_ante_stress_loss: stress,
            entry_score: None,
            daily_marks: None,
        }
    }

    #[test]
    fn min_capital_floor_and_hygiene_flags_exact() {
        // Broken-wing long debit where max loss exceeds debit
        let debit = sample_snapshot(
            StructureKind::Butterfly,
            TradeDirection::Long,
            Decimal::from(100),
            Some(Decimal::from(100)),
            Some(Decimal::from(300)),
            Some(250.0),
        );
        assert_eq!(
            compute_min_capital_floor(&debit, true),
            Some(Decimal::from(300))
        );
        assert!(hygiene_flags_for_snapshot(&debit, Decimal::from(50), true).is_empty());

        // Short iron butterfly uses max loss, never credit
        let ib = sample_snapshot(
            StructureKind::IronButterfly,
            TradeDirection::Short,
            Decimal::from(-400),
            Some(Decimal::from(600)),
            Some(Decimal::from(600)),
            Some(500.0),
        );
        assert_eq!(
            compute_min_capital_floor(&ib, true),
            Some(Decimal::from(600))
        );

        // Tiny $20 floor is NOT clamped up; flagged BelowMinCapitalFloor
        let tiny = sample_snapshot(
            StructureKind::Vertical,
            TradeDirection::Short,
            Decimal::from(-30),
            Some(Decimal::from(20)),
            Some(Decimal::from(20)),
            Some(15.0),
        );
        assert_eq!(
            compute_min_capital_floor(&tiny, true),
            Some(Decimal::from(20))
        );
        assert_eq!(
            hygiene_flags_for_snapshot(&tiny, Decimal::from(50), true),
            vec![UnitHygieneFlag::BelowMinCapitalFloor]
        );

        // Missing entry_initial_margin never falls back to ex-post capital_required_val/hedge_capital
        let mut no_entry_margin = sample_snapshot(
            StructureKind::Straddle,
            TradeDirection::Short,
            Decimal::from(-800),
            Some(Decimal::from(5000)),
            None,
            Some(1200.0),
        );
        no_entry_margin.entry_initial_margin = None;
        no_entry_margin.hedge_capital = Some(Decimal::from(8000));
        assert_eq!(
            compute_entry_min_capital_floor(&no_entry_margin.to_entry_snapshot()),
            None
        );
        assert_eq!(
            entry_hygiene_flags_for_snapshot(
                &no_entry_margin.to_entry_snapshot(),
                Decimal::from(50)
            ),
            vec![UnitHygieneFlag::MissingMinCapital]
        );

        // Option-only denominator excludes hedge_capital and ignores missing hedge_capital
        let mut hedged = sample_snapshot(
            StructureKind::Straddle,
            TradeDirection::Short,
            Decimal::from(-800),
            Some(Decimal::from(2500)),
            None,
            Some(1200.0),
        );
        hedged.hedge_capital = Some(Decimal::from(8000));
        hedged.hedge_pnl = Some(Decimal::from(200));
        assert_eq!(
            compute_min_capital_floor(&hedged, true),
            Some(Decimal::from(10500))
        );
        assert_eq!(
            compute_min_capital_floor(&hedged, false),
            Some(Decimal::from(2500))
        );
        hedged.hedge_capital = None;
        assert_eq!(compute_min_capital_floor(&hedged, true), None);
        assert_eq!(
            compute_min_capital_floor(&hedged, false),
            Some(Decimal::from(2500))
        );
        assert!(hygiene_flags_for_snapshot(&hedged, Decimal::from(50), false).is_empty());
    }

    #[test]
    fn causal_rolling_vol_tags_warmup_explicitly() {
        let est = UnitRiskEstimator::new(0.05).unwrap();
        let snap = sample_snapshot(
            StructureKind::Straddle,
            TradeDirection::Short,
            Decimal::from(-800),
            Some(Decimal::from(2500)),
            None,
            Some(1200.0),
        );
        let c_min = compute_min_capital_floor(&snap, true);
        let measure = UnitRiskMeasure::CausalRollingVol {
            window_trades: Some(25),
            min_closed_trades: 20,
        };

        // Only 5 prior closed trades -> WarmupStress
        let few: Vec<ClosedUnitReturn> = [0.05, -0.02, 0.03, -0.04, 0.01]
            .into_iter()
            .map(|unit_return| ClosedUnitReturn {
                unit_return,
                hold_trading_days: 1,
            })
            .collect();
        let warm = est
            .estimate_from_snapshot(&snap.to_entry_snapshot(), measure, c_min, &few)
            .unwrap();
        assert_eq!(warm.source, RiskEstimateSource::WarmupStress);
        assert_eq!(warm.amount, 1200.0);

        // 20 prior closed trades with hold_trading_days = 1 -> rescale by sqrt(3) for 3-day candidate
        let enough_1d: Vec<ClosedUnitReturn> = (0..20)
            .map(|i| ClosedUnitReturn {
                unit_return: if i % 2 == 0 { 0.10 } else { -0.10 },
                hold_trading_days: 1,
            })
            .collect();
        let rolling = est
            .estimate_from_snapshot(&snap.to_entry_snapshot(), measure, c_min, &enough_1d)
            .unwrap();
        assert_eq!(rolling.source, RiskEstimateSource::CausalRollingVol);

        // Equivalent 4-day trades with scaled return 0.10 * sqrt(4) = 0.20 produce identical vol
        let enough_4d: Vec<ClosedUnitReturn> = (0..20)
            .map(|i| ClosedUnitReturn {
                unit_return: if i % 2 == 0 { 0.20 } else { -0.20 },
                hold_trading_days: 4,
            })
            .collect();
        let rolling_4d = est
            .estimate_from_snapshot(&snap.to_entry_snapshot(), measure, c_min, &enough_4d)
            .unwrap();
        assert!(
            (rolling.amount - rolling_4d.amount).abs() < 1e-10,
            "horizon-normalized rolling vol mismatch: {} vs {}",
            rolling.amount,
            rolling_4d.amount
        );

        // Missing hedge_capital when hedge_pnl is present returns None (no silent $0 fallback)
        let mut missing_hedge_cap = snap.clone();
        missing_hedge_cap.hedge_pnl = Some(Decimal::from(50));
        missing_hedge_cap.hedge_capital = None;
        assert_eq!(compute_min_capital_floor(&missing_hedge_cap, true), None);
        assert!(
            hygiene_flags_for_snapshot(&missing_hedge_cap, Decimal::from(50), true)
                .contains(&UnitHygieneFlag::MissingMinCapital)
        );
    }

    #[test]
    fn unit_snapshot_from_structured_result_separates_entry_and_ex_post_fields() {
        use chrono::{NaiveDate, Utc};
        use cs_domain::{
            BprSnapshot, BprTimeline, HedgeAction, HedgePosition, LegExecutionRecord, LegSources,
            PriceSource, Strike, SurfaceFeatureSnapshot,
        };

        let entry = Utc.with_ymd_and_hms(2025, 8, 1, 19, 55, 0).unwrap(); // Fri
        let exit = Utc.with_ymd_and_hms(2025, 8, 4, 19, 55, 0).unwrap(); // Mon
        let exp = NaiveDate::from_ymd_opt(2025, 8, 15).unwrap();
        let mut hp = HedgePosition::new();
        // Post-entry hedge rebalance on Mon morning (MUST NOT leak into entry_initial_margin)
        hp.add_hedge(HedgeAction {
            timestamp: Utc.with_ymd_and_hms(2025, 8, 4, 14, 0, 0).unwrap(),
            shares: 50,
            spot_price: 210.0,
            delta_before: -0.5,
            delta_after: 0.0,
            cost: Decimal::new(50, 2),
        });
        let bpr = BprTimeline::new(vec![
            BprSnapshot {
                ts: entry,
                option_initial: Decimal::from(2500),
                option_maint: Decimal::from(2200),
                hedge_initial: Decimal::ZERO,
                hedge_maint: Decimal::ZERO,
            },
            BprSnapshot {
                ts: exit,
                option_initial: Decimal::from(6000),
                option_maint: Decimal::from(5500),
                hedge_initial: Decimal::from(10500),
                hedge_maint: Decimal::from(10500),
            },
        ]);
        let res = StructuredTradeResult {
            signal_name: "earnings_pre".to_string(),
            vehicle_id: "straddle-short".to_string(),
            structure_kind: StructureKind::Straddle,
            direction: TradeDirection::Short,
            option_type: CallPut::Call,
            symbol: "AAPL".to_string(),
            earnings_date: Some(NaiveDate::from_ymd_opt(2025, 8, 4).unwrap()),
            earnings_time: None,
            entry_time: entry,
            exit_time: exit,
            n_legs: 2,
            center_strike: Some(Strike::new(Decimal::from(200)).unwrap()),
            lower_strike: None,
            upper_strike: None,
            front_expiry: Some(exp),
            back_expiry: None,
            wing_width_abs: None,
            wing_width_pct_spot: None,
            is_asymmetric_wings: false,
            surface_features: SurfaceFeatureSnapshot {
                atm_iv_front: Some(0.40),
                ..SurfaceFeatureSnapshot::default()
            },
            iv_entry: Some(0.40),
            iv_exit: Some(0.25),
            iv_change: Some(-0.15),
            spot_at_entry: 200.0,
            spot_at_exit: 202.0,
            spot_ret_pct: Some(1.0),
            is_0dte_exit: false,
            entry_net_cost: PerContract::new(Decimal::from(-800)),
            exit_net_cost: PerContract::new(Decimal::from(-500)),
            capital_required_val: Some(PerContract::new(Decimal::from(2500))),
            theoretical_max_loss: None,
            has_static_arb_violation: true, // Exit-only arb flag
            entry_leg_sources: LegSources {
                print: 2,
                ..LegSources::default()
            },
            exit_leg_sources: LegSources {
                print: 2,
                ..LegSources::default()
            },
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            entry_surface_time: None,
            exit_surface_time: None,
            legs: vec![
                LegExecutionRecord {
                    symbol: "AAPL".to_string(),
                    strike: Strike::new(Decimal::from(200)).unwrap(),
                    expiration: exp,
                    option_type: CallPut::Call,
                    position: LegPosition::Short,
                    qty: std::num::NonZeroU32::MIN,
                    entry_price: PerShare::new(Decimal::from(4)),
                    exit_price: PerShare::new(Decimal::new(250, 2)),
                    entry_iv: Some(0.40),
                    exit_iv: Some(0.25),
                    entry_delta: None,
                    entry_gamma: None,
                    entry_theta: None,
                    entry_vega: None,
                    entry_source: Some(PriceSource::Print),
                    exit_source: Some(PriceSource::Print),
                },
                LegExecutionRecord {
                    symbol: "AAPL".to_string(),
                    strike: Strike::new(Decimal::from(200)).unwrap(),
                    expiration: exp,
                    option_type: CallPut::Put,
                    position: LegPosition::Short,
                    qty: std::num::NonZeroU32::MIN,
                    entry_price: PerShare::new(Decimal::from(4)),
                    exit_price: PerShare::new(Decimal::new(250, 2)),
                    entry_iv: Some(0.40),
                    exit_iv: Some(0.25),
                    entry_delta: None,
                    entry_gamma: None,
                    entry_theta: None,
                    entry_vega: None,
                    entry_source: Some(PriceSource::Print),
                    exit_source: Some(PriceSource::Print),
                },
            ],
            net_delta: Some(0.0),
            net_gamma: Some(-0.05),
            net_theta: Some(0.20),
            net_vega: Some(-0.30),
            front_vega: Some(-0.30),
            back_vega: None,
            weighted_vega: None,
            gamma_1pct_delta_drift: None,
            vega_pct_spot: None,
            theta_pct_spot: None,
            gross_pnl: PerContract::new(Decimal::from(300)),
            trading_costs: PerContract::new(Decimal::new(260, 2)),
            pnl: PerContract::new(Decimal::new(29740, 2)),
            pnl_pct: Decimal::ZERO,
            ret_on_max_loss_pct: None,
            hedge_position: Some(hp),
            hedge_pnl: Some(PerContract::new(Decimal::from(-400))),
            total_pnl_with_hedge: Some(PerContract::new(Decimal::new(-10310, 2))),
            cost_summary: None,
            position_attribution: None,
            bpr_timeline: Some(bpr),
            daily_marks: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            degraded_enrichments: std::collections::BTreeSet::new(),
            success: true,
        };

        let snap =
            unit_snapshot_from_structured_result(&res, HedgeCapitalBasis::PeakMargin, 0.5, 0.05)
                .unwrap();
        assert!(snap.validate().is_ok());
        // Fri -> Mon = 1 trading day (C1 fix)
        assert_eq!(snap.hold_trading_days, 1);
        // trade_id includes both entry_time and exit_time timestamps (C6)
        assert_eq!(
            snap.trade_id,
            format!(
                "earnings_pre|straddle-short|AAPL|{}|{}",
                entry.timestamp(),
                exit.timestamp()
            )
        );
        // Stage 1 ex-post floor includes BPR peak option (6000) + peak hedge (10500) = 16500
        assert_eq!(snap.capital_required_val, Some(Decimal::from(6000)));
        assert_eq!(snap.hedge_capital, Some(Decimal::from(10500)));
        assert_eq!(
            compute_min_capital_floor(&snap, true),
            Some(Decimal::from(16500))
        );
        // Stage 2 entry floor strictly uses entry Reg-T initial (2500), ZERO post-entry leak
        assert_eq!(snap.entry_initial_margin, Some(Decimal::from(2500)));
        assert_eq!(
            compute_entry_min_capital_floor(&snap.to_entry_snapshot()),
            Some(Decimal::from(2500))
        );
        // Pure print & BS stress loss computed
        assert!(snap.is_pure_print);
        assert!(snap.ex_ante_stress_loss.unwrap() > 0.0);
        // Entry hygiene ignores exit-only has_static_arb_violation
        assert!(snap.has_static_arb_violation);
        assert!(!snap.entry_static_arb_violation);
        assert!(
            entry_hygiene_flags_for_snapshot(&snap.to_entry_snapshot(), Decimal::from(50))
                .is_empty()
        );
        assert!(hygiene_flags_for_snapshot(&snap, Decimal::from(50), true)
            .contains(&UnitHygieneFlag::StaticArbViolation));
    }

    #[test]
    fn prepared_entry_snapshot_equals_the_one_from_the_finished_result() {
        use crate::{ExecutableTrade, SimulationOutput};
        use cs_domain::{OptionLeg, PriceSource, Strike, StructuredTrade, SurfaceFeatureSnapshot};
        use cs_pricing::composite_pricer::CompositePricing;
        use cs_pricing::LegPricing;

        let entry = chrono::Utc
            .with_ymd_and_hms(2025, 2, 10, 20, 55, 0)
            .unwrap();
        let next_day = chrono::Utc
            .with_ymd_and_hms(2025, 2, 11, 14, 35, 0)
            .unwrap();
        let expiry = chrono::NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let zero_dte = chrono::NaiveDate::from_ymd_opt(2025, 2, 11).unwrap();
        use CallPut::{Call, Put};
        use LegPosition::{Long, Short};
        use StructureKind::{IronButterfly, Straddle};
        // (kind, direction, expiry, [(strike, right, position, price)])
        let cases = [
            (
                Straddle,
                TradeDirection::Long,
                expiry,
                vec![(100, Call, Long, 5), (100, Put, Long, 5)],
            ),
            (
                IronButterfly,
                TradeDirection::Short,
                expiry,
                vec![
                    (100, Call, Short, 5),
                    (100, Put, Short, 5),
                    (110, Call, Long, 1),
                    (90, Put, Long, 1),
                ],
            ),
            (
                Straddle,
                TradeDirection::Short,
                expiry,
                vec![(100, Call, Short, 5), (100, Put, Short, 5)],
            ),
            (
                Straddle,
                TradeDirection::Short,
                zero_dte,
                vec![(100, Call, Short, 2), (100, Put, Short, 2)],
            ),
        ];
        for (kind, direction, exp, legs) in cases {
            let trade = StructuredTrade::new(
                "case",
                kind,
                direction,
                Call,
                legs.iter()
                    .map(|&(k, right, pos, _)| {
                        let strike = Strike::new(Decimal::from(k)).unwrap();
                        (OptionLeg::new("TEST".to_string(), strike, exp, right), pos)
                    })
                    .collect(),
                None,
                false,
            )
            .unwrap();
            let pricing = CompositePricing::from_legs(
                legs.iter()
                    .map(|&(_, _, pos, px)| {
                        let leg = LegPricing {
                            price: PerShare::new(Decimal::from(px)),
                            iv: Some(0.40),
                            greeks: None,
                            expiration: exp,
                            source: PriceSource::Print,
                            conditions: Vec::new(),
                        };
                        (leg, pos)
                    })
                    .collect(),
            );
            let surface = SurfaceFeatureSnapshot {
                iv_term_ratio: Some(1.2),
                ..SurfaceFeatureSnapshot::default()
            };
            let out = SimulationOutput::new(entry, next_day, 100.0, 101.0, None, next_day);
            let mut result = trade.to_result(pricing.clone(), pricing.clone(), &out, None);
            result.signal_name = "sig".to_string();
            result.surface_features = surface;

            let from_result = unit_snapshot_from_structured_result(
                &result,
                HedgeCapitalBasis::default(),
                0.5,
                0.05,
            )
            .unwrap()
            .to_entry_snapshot();
            let prepared = entry_snapshot_from_prepared(PreparedEntrySnapshotInput {
                signal_name: "sig",
                trade: &trade,
                entry_pricing: &pricing,
                event_symbol: "TEST",
                entry_time: entry,
                exit_time: next_day,
                entry_spot: 100.0,
                surface_features: &surface,
                risk_free_rate: 0.05,
            });
            assert_eq!(prepared, from_result, "{kind} {direction:?}");
            assert_eq!(prepared.validate(), Ok(()));
            assert!(prepared.entry_initial_margin.is_some());
            assert!(prepared.ex_ante_stress_loss.is_some());
            assert_eq!(prepared.is_0dte_exit, exp == zero_dte);
        }
    }
}
