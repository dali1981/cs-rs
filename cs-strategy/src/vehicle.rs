//! Payoff vehicle specifications, strike/wing builder, and composed strategy adapter.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use cs_analytics::{delta_to_strike_with_iv, DeltaVolSurface, IVSurface};
use cs_domain::entities::{
    IronButterfly, LongIronButterfly, OptionLeg, StandardButterfly, StructuredTrade, VerticalSpread,
};
use cs_domain::strike_selection::{find_closest_strike, ExpirationCriteria, SelectionError};
use cs_domain::trade::{CompositeTrade, LegPosition};
use cs_domain::value_objects::{
    SpotPrice, Strike, StructureKind, TradeDirection, ValidationError, WingWidthSpec,
};
use finq_core::OptionType;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::rules::RuleEvaluator;
use crate::selection::StrikeSelector;
use crate::signal::SignalSpec;
use crate::strategy::{EntryMetrics, OptionsStrategy, StrategyContext, StrategyRejection};
use crate::surface_features::{slice_covers_delta, DEFAULT_RISK_FREE_RATE};
use crate::timing::TimingStrategy;

/// First expiration a straddle may use. `min_straddle_dte` (default 7) is a
/// floor on top of `min_short_dte`.
pub fn straddle_min_expiration(
    entry_date: NaiveDate,
    min_short_dte: i32,
    min_straddle_dte: i32,
) -> NaiveDate {
    let min_dte = min_short_dte.max(min_straddle_dte).max(0);
    entry_date + chrono::Duration::days(min_dte as i64)
}

/// Canonical payoff vehicle identifiers accepted by [`VehicleSpec::parse`].
pub const CANONICAL_VEHICLE_IDS: &[&str] = &[
    "straddle-long",
    "straddle-short",
    "strangle-long",
    "strangle-short",
    "butterfly-call-long",
    "butterfly-call-short",
    "butterfly-put-long",
    "butterfly-put-short",
    "iron-butterfly-short",
    "iron-butterfly-long",
    "vertical-call-long",
    "vertical-call-short",
    "vertical-put-long",
    "vertical-put-short",
    "calendar-call",
    "calendar-call-short",
    "calendar-put",
    "calendar-put-short",
    "calendar-straddle",
    "calendar-straddle-short",
];

/// Declarative specification of a payoff vehicle, independent of entry timing and rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VehicleSpec {
    pub id: String,
    pub kind: StructureKind,
    pub direction: TradeDirection,
    pub option_type: OptionType,
    pub wing_width: WingWidthSpec,
    pub min_straddle_dte: i32,
}

impl VehicleSpec {
    /// Parse a canonical vehicle ID with validated wing width and straddle DTE floor.
    pub fn parse(
        token: &str,
        wing_width: WingWidthSpec,
        min_straddle_dte: i32,
    ) -> Result<Self, String> {
        wing_width.validate()?;
        let normalized = token.trim().to_lowercase().replace('_', "-");
        let (id, kind, direction, option_type) = match normalized.as_str() {
            "straddle-long" => (
                "straddle-long",
                StructureKind::Straddle,
                TradeDirection::Long,
                OptionType::Call,
            ),
            "straddle-short" => (
                "straddle-short",
                StructureKind::Straddle,
                TradeDirection::Short,
                OptionType::Call,
            ),
            "strangle-long" => (
                "strangle-long",
                StructureKind::Strangle,
                TradeDirection::Long,
                OptionType::Call,
            ),
            "strangle-short" => (
                "strangle-short",
                StructureKind::Strangle,
                TradeDirection::Short,
                OptionType::Call,
            ),
            "butterfly-call-long" => (
                "butterfly-call-long",
                StructureKind::Butterfly,
                TradeDirection::Long,
                OptionType::Call,
            ),
            "butterfly-call-short" => (
                "butterfly-call-short",
                StructureKind::Butterfly,
                TradeDirection::Short,
                OptionType::Call,
            ),
            "butterfly-put-long" => (
                "butterfly-put-long",
                StructureKind::Butterfly,
                TradeDirection::Long,
                OptionType::Put,
            ),
            "butterfly-put-short" => (
                "butterfly-put-short",
                StructureKind::Butterfly,
                TradeDirection::Short,
                OptionType::Put,
            ),
            "iron-butterfly-short" => (
                "iron-butterfly-short",
                StructureKind::IronButterfly,
                TradeDirection::Short,
                OptionType::Call,
            ),
            "iron-butterfly-long" => (
                "iron-butterfly-long",
                StructureKind::IronButterfly,
                TradeDirection::Long,
                OptionType::Call,
            ),
            "vertical-call-long" => (
                "vertical-call-long",
                StructureKind::Vertical,
                TradeDirection::Long,
                OptionType::Call,
            ),
            "vertical-call-short" => (
                "vertical-call-short",
                StructureKind::Vertical,
                TradeDirection::Short,
                OptionType::Call,
            ),
            "vertical-put-long" => (
                "vertical-put-long",
                StructureKind::Vertical,
                TradeDirection::Long,
                OptionType::Put,
            ),
            "vertical-put-short" => (
                "vertical-put-short",
                StructureKind::Vertical,
                TradeDirection::Short,
                OptionType::Put,
            ),
            "calendar-call" => (
                "calendar-call",
                StructureKind::Calendar,
                TradeDirection::Long,
                OptionType::Call,
            ),
            "calendar-call-short" => (
                "calendar-call-short",
                StructureKind::Calendar,
                TradeDirection::Short,
                OptionType::Call,
            ),
            "calendar-put" => (
                "calendar-put",
                StructureKind::Calendar,
                TradeDirection::Long,
                OptionType::Put,
            ),
            "calendar-put-short" => (
                "calendar-put-short",
                StructureKind::Calendar,
                TradeDirection::Short,
                OptionType::Put,
            ),
            "calendar-straddle" => (
                "calendar-straddle",
                StructureKind::CalendarStraddle,
                TradeDirection::Long,
                OptionType::Call,
            ),
            "calendar-straddle-short" => (
                "calendar-straddle-short",
                StructureKind::CalendarStraddle,
                TradeDirection::Short,
                OptionType::Call,
            ),
            _ => {
                return Err(format!(
                    "unknown vehicle '{token}'; expected one of: {}",
                    CANONICAL_VEHICLE_IDS.join(", ")
                ));
            }
        };

        Ok(Self {
            id: id.to_string(),
            kind,
            direction,
            option_type,
            wing_width,
            min_straddle_dte,
        })
    }
}

/// Pure builder translating a [`VehicleSpec`] into a validated [`StructuredTrade`].
pub struct VehicleBuilder;

impl VehicleBuilder {
    /// Build a [`StructuredTrade`] honoring `ctx.criteria` (exit horizon and `max_short_dte`).
    pub fn build_trade(
        spec: &VehicleSpec,
        ctx: &StrategyContext<'_>,
        selector: &dyn StrikeSelector,
    ) -> Result<StructuredTrade, SelectionError> {
        spec.wing_width
            .validate()
            .map_err(SelectionError::UnsupportedStrategy)?;

        let spot_f64 = ctx.spot.to_f64();
        if !spot_f64.is_finite() || spot_f64 <= 0.0 {
            return Err(SelectionError::NoStrikes);
        }

        let min_exit_exp = ctx.criteria.min_expiration_for_exit(ctx.exit_time);
        let entry_date = ctx.entry_time.date_naive();

        match spec.kind {
            StructureKind::Calendar => {
                let spread = selector.select_calendar_spread(
                    ctx.spot,
                    ctx.surface,
                    spec.option_type,
                    &ctx.criteria,
                )?;
                ensure_min_exit_expiry(spread.short_expiry(), min_exit_exp)?;
                let legs = flip_if_short(
                    spread
                        .legs()
                        .into_iter()
                        .map(|(l, p)| (l.clone(), p))
                        .collect(),
                    spec.direction,
                );
                StructuredTrade::new(
                    &spec.id,
                    spec.kind,
                    spec.direction,
                    spec.option_type,
                    legs,
                    None,
                    false,
                )
                .map_err(Into::into)
            }
            StructureKind::CalendarStraddle => {
                let spread =
                    selector.select_calendar_straddle(ctx.spot, ctx.surface, &ctx.criteria)?;
                ensure_min_exit_expiry(spread.short_expiry(), min_exit_exp)?;
                let legs = flip_if_short(
                    spread
                        .legs()
                        .into_iter()
                        .map(|(l, p)| (l.clone(), p))
                        .collect(),
                    spec.direction,
                );
                StructuredTrade::new(
                    &spec.id,
                    spec.kind,
                    spec.direction,
                    spec.option_type,
                    legs,
                    None,
                    false,
                )
                .map_err(Into::into)
            }
            StructureKind::Straddle => {
                let min_exp = straddle_min_expiration(
                    entry_date,
                    ctx.criteria.min_short_dte,
                    spec.min_straddle_dte,
                );
                let (legs, expiration) = match spec.direction {
                    TradeDirection::Long => {
                        let s = selector.select_long_straddle(ctx.spot, ctx.surface, min_exp)?;
                        let exp = s.expiration();
                        let l = s.legs().into_iter().map(|(l, p)| (l.clone(), p)).collect();
                        (l, exp)
                    }
                    TradeDirection::Short => {
                        let s = selector.select_short_straddle(ctx.spot, ctx.surface, min_exp)?;
                        let exp = s.expiration();
                        let l = s.legs().into_iter().map(|(l, p)| (l.clone(), p)).collect();
                        (l, exp)
                    }
                };
                ensure_min_exit_expiry(expiration, min_exit_exp)?;
                ensure_max_short_dte(expiration, entry_date, ctx.criteria.max_short_dte)?;
                StructuredTrade::new(
                    &spec.id,
                    spec.kind,
                    spec.direction,
                    spec.option_type,
                    legs,
                    None,
                    false,
                )
                .map_err(Into::into)
            }
            StructureKind::Strangle => {
                let (exp, strikes, center) = select_single_expiry_and_center(
                    ctx.spot,
                    ctx.surface,
                    entry_date,
                    &ctx.criteria,
                    min_exit_exp,
                )?;
                let (lower, upper) = resolve_both_wings(
                    spec.wing_width,
                    ctx.spot,
                    center,
                    exp,
                    ctx.surface,
                    &strikes,
                )?;
                let symbol = ctx.surface.underlying().to_string();
                let pos = match spec.direction {
                    TradeDirection::Long => LegPosition::Long,
                    TradeDirection::Short => LegPosition::Short,
                };
                let legs = vec![
                    (
                        OptionLeg::new(symbol.clone(), upper, exp, OptionType::Call),
                        pos,
                    ),
                    (OptionLeg::new(symbol, lower, exp, OptionType::Put), pos),
                ];
                let (width, asym) = wing_geometry(lower, center, upper);
                StructuredTrade::new(
                    &spec.id,
                    spec.kind,
                    spec.direction,
                    spec.option_type,
                    legs,
                    Some(width),
                    asym,
                )
                .map_err(Into::into)
            }
            StructureKind::Vertical => {
                let (exp, strikes, center) = select_single_expiry_and_center(
                    ctx.spot,
                    ctx.surface,
                    entry_date,
                    &ctx.criteria,
                    min_exit_exp,
                )?;
                let symbol = ctx.surface.underlying().to_string();
                let (long_strike, short_strike) = match spec.option_type {
                    OptionType::Call => {
                        let upper = resolve_single_wing(
                            spec.wing_width,
                            ctx.spot,
                            center,
                            exp,
                            ctx.surface,
                            &strikes,
                            true,
                        )?;
                        match spec.direction {
                            TradeDirection::Long => (center, upper),
                            TradeDirection::Short => (upper, center),
                        }
                    }
                    OptionType::Put => {
                        let lower = resolve_single_wing(
                            spec.wing_width,
                            ctx.spot,
                            center,
                            exp,
                            ctx.surface,
                            &strikes,
                            false,
                        )?;
                        match spec.direction {
                            TradeDirection::Long => (center, lower),
                            TradeDirection::Short => (lower, center),
                        }
                    }
                };
                let spread = VerticalSpread::new(
                    OptionLeg::new(symbol.clone(), long_strike, exp, spec.option_type),
                    OptionLeg::new(symbol, short_strike, exp, spec.option_type),
                )?;
                let width = spread.width();
                let legs = spread
                    .legs()
                    .into_iter()
                    .map(|(l, p)| (l.clone(), p))
                    .collect();
                StructuredTrade::new(
                    &spec.id,
                    spec.kind,
                    spec.direction,
                    spec.option_type,
                    legs,
                    Some(width),
                    false,
                )
                .map_err(Into::into)
            }
            StructureKind::Butterfly => {
                let (exp, strikes, center) = select_single_expiry_and_center(
                    ctx.spot,
                    ctx.surface,
                    entry_date,
                    &ctx.criteria,
                    min_exit_exp,
                )?;
                let (lower, upper) = resolve_both_wings(
                    spec.wing_width,
                    ctx.spot,
                    center,
                    exp,
                    ctx.surface,
                    &strikes,
                )?;
                let symbol = ctx.surface.underlying().to_string();
                let bfly = StandardButterfly::new(
                    OptionLeg::new(symbol.clone(), lower, exp, spec.option_type),
                    OptionLeg::new(symbol.clone(), center, exp, spec.option_type),
                    OptionLeg::new(symbol, upper, exp, spec.option_type),
                    spec.direction == TradeDirection::Long,
                )?;
                let width = bfly.wing_width();
                let asym = bfly.is_asymmetric();
                let legs = bfly
                    .legs()
                    .into_iter()
                    .map(|(l, p)| (l.clone(), p))
                    .collect();
                StructuredTrade::new(
                    &spec.id,
                    spec.kind,
                    spec.direction,
                    spec.option_type,
                    legs,
                    Some(width),
                    asym,
                )
                .map_err(Into::into)
            }
            StructureKind::IronButterfly => {
                let (exp, strikes, center) = select_single_expiry_and_center(
                    ctx.spot,
                    ctx.surface,
                    entry_date,
                    &ctx.criteria,
                    min_exit_exp,
                )?;
                let (lower, upper) = resolve_both_wings(
                    spec.wing_width,
                    ctx.spot,
                    center,
                    exp,
                    ctx.surface,
                    &strikes,
                )?;
                let symbol = ctx.surface.underlying().to_string();
                let legs = match spec.direction {
                    TradeDirection::Short => {
                        let ib = IronButterfly::new(
                            OptionLeg::new(symbol.clone(), center, exp, OptionType::Call),
                            OptionLeg::new(symbol.clone(), center, exp, OptionType::Put),
                            OptionLeg::new(symbol.clone(), upper, exp, OptionType::Call),
                            OptionLeg::new(symbol, lower, exp, OptionType::Put),
                        )?;
                        ib.legs().into_iter().map(|(l, p)| (l.clone(), p)).collect()
                    }
                    TradeDirection::Long => {
                        let ib = LongIronButterfly::new(
                            OptionLeg::new(symbol.clone(), center, exp, OptionType::Call),
                            OptionLeg::new(symbol.clone(), center, exp, OptionType::Put),
                            OptionLeg::new(symbol.clone(), upper, exp, OptionType::Call),
                            OptionLeg::new(symbol, lower, exp, OptionType::Put),
                        )?;
                        ib.legs().into_iter().map(|(l, p)| (l.clone(), p)).collect()
                    }
                };
                let (width, asym) = wing_geometry(lower, center, upper);
                StructuredTrade::new(
                    &spec.id,
                    spec.kind,
                    spec.direction,
                    spec.option_type,
                    legs,
                    Some(width),
                    asym,
                )
                .map_err(Into::into)
            }
        }
    }
}

/// Adapter pairing a structure-blind [`SignalSpec`] with a [`VehicleSpec`].
#[derive(Clone)]
pub struct ComposedStrategy {
    signal: SignalSpec,
    vehicle: VehicleSpec,
    min_iv_ratio: Option<f64>,
}

impl ComposedStrategy {
    pub fn new(signal: SignalSpec, vehicle: VehicleSpec) -> Self {
        Self {
            signal,
            vehicle,
            min_iv_ratio: None,
        }
    }

    pub fn with_min_iv_ratio(mut self, min_iv_ratio: Option<f64>) -> Self {
        self.min_iv_ratio = min_iv_ratio;
        self
    }

    pub fn min_iv_ratio(&self) -> Option<f64> {
        self.min_iv_ratio
    }

    pub fn signal(&self) -> &SignalSpec {
        &self.signal
    }

    pub fn vehicle(&self) -> &VehicleSpec {
        &self.vehicle
    }
}

impl OptionsStrategy for ComposedStrategy {
    type Trade = StructuredTrade;

    fn name(&self) -> &'static str {
        CANONICAL_VEHICLE_IDS
            .iter()
            .copied()
            .find(|&id| id == self.vehicle.id)
            .unwrap_or_else(|| self.vehicle.kind.as_str())
    }

    fn timing(&self) -> &TimingStrategy {
        &self.signal.timing
    }

    fn rules(&self) -> &RuleEvaluator {
        &self.signal.rules
    }

    fn select_trade(
        &self,
        ctx: &StrategyContext<'_>,
        selector: &dyn StrikeSelector,
    ) -> Result<Self::Trade, SelectionError> {
        VehicleBuilder::build_trade(&self.vehicle, ctx, selector)
    }

    /// `min_iv_ratio` on the traded-legs basis: front-leg IV over back-leg IV.
    /// A failed trade passes so it keeps its own failure reason; a priced trade
    /// without a ratio (missing leg IV) cannot be checked and fails.
    fn check_entry_metrics(&self, metrics: &EntryMetrics) -> Result<(), StrategyRejection> {
        let Some(min_ratio) = self.min_iv_ratio else {
            return Ok(());
        };
        if !metrics.success {
            return Ok(());
        }
        match metrics.iv_ratio_entry {
            Some(ratio) if ratio >= min_ratio => Ok(()),
            Some(ratio) => Err(StrategyRejection {
                reason: "IV_RATIO_BELOW_MIN",
                details: format!("iv_ratio_entry: {:.3}", ratio),
                phase: "filter",
            }),
            None => Err(StrategyRejection {
                reason: "IV_RATIO_UNAVAILABLE",
                details: "iv_ratio_entry: missing leg IV".to_string(),
                phase: "filter",
            }),
        }
    }
}

fn flip_if_short(
    legs: Vec<(OptionLeg, LegPosition)>,
    direction: TradeDirection,
) -> Vec<(OptionLeg, LegPosition)> {
    match direction {
        TradeDirection::Long => legs,
        TradeDirection::Short => legs
            .into_iter()
            .map(|(leg, pos)| {
                let flipped = match pos {
                    LegPosition::Long => LegPosition::Short,
                    LegPosition::Short => LegPosition::Long,
                };
                (leg, flipped)
            })
            .collect(),
    }
}

fn ensure_min_exit_expiry(
    expiration: NaiveDate,
    min_exit_exp: NaiveDate,
) -> Result<(), SelectionError> {
    if expiration < min_exit_exp {
        return Err(SelectionError::NoExpirations);
    }
    Ok(())
}

fn ensure_max_short_dte(
    expiration: NaiveDate,
    entry_date: NaiveDate,
    max_short_dte: i32,
) -> Result<(), SelectionError> {
    let dte = (expiration - entry_date).num_days() as i32;
    if dte > max_short_dte {
        return Err(SelectionError::NoExpirations);
    }
    Ok(())
}

fn select_single_expiry_and_center(
    spot: &SpotPrice,
    surface: &IVSurface,
    entry_date: NaiveDate,
    criteria: &ExpirationCriteria,
    min_exit_exp: NaiveDate,
) -> Result<(NaiveDate, Vec<Strike>, Strike), SelectionError> {
    let ref_date = surface.as_of_time().date_naive();
    let mut expirations = surface.expirations();
    expirations.sort();

    let expiration = expirations
        .into_iter()
        .find(|&exp| {
            // `dte_ref` enforces the floor against the surface date (matching tightened
            // `ctx.criteria`), while `dte_entry` caps DTE against the trade entry date.
            let dte_ref = (exp - ref_date).num_days() as i32;
            let dte_entry = (exp - entry_date).num_days() as i32;
            dte_ref >= criteria.min_short_dte
                && dte_entry <= criteria.max_short_dte
                && exp >= min_exit_exp
        })
        .ok_or(SelectionError::NoExpirations)?;

    let mut unique_strikes = BTreeSet::new();
    for pt in surface.points() {
        if pt.expiration == expiration && pt.iv.is_finite() && pt.iv > 0.0 {
            if let Ok(s) = Strike::new(pt.strike) {
                unique_strikes.insert(s);
            }
        }
    }
    let strikes: Vec<Strike> = unique_strikes.into_iter().collect();
    if strikes.is_empty() {
        return Err(SelectionError::NoStrikes);
    }

    let spot_f64 = spot.to_f64();
    if !spot_f64.is_finite() || spot_f64 <= 0.0 {
        return Err(SelectionError::NoStrikes);
    }
    let center = find_closest_strike(&strikes, spot_f64)?;
    Ok((expiration, strikes, center))
}

fn resolve_both_wings(
    spec: WingWidthSpec,
    spot: &SpotPrice,
    center: Strike,
    expiration: NaiveDate,
    surface: &IVSurface,
    strikes: &[Strike],
) -> Result<(Strike, Strike), SelectionError> {
    let (lower, upper) = match spec {
        WingWidthSpec::TargetDelta(target_delta) => {
            let delta_surface = DeltaVolSurface::from_iv_surface(surface, DEFAULT_RISK_FREE_RATE);
            let lower_target = resolve_target_delta_strike(
                target_delta,
                expiration,
                surface,
                &delta_surface,
                false,
            )?;
            let upper_target = resolve_target_delta_strike(
                target_delta,
                expiration,
                surface,
                &delta_surface,
                true,
            )?;
            (
                find_closest_strike(strikes, lower_target)?,
                find_closest_strike(strikes, upper_target)?,
            )
        }
        other => (
            find_closest_strike(strikes, resolve_offset_target(other, spot, center, false)?)?,
            find_closest_strike(strikes, resolve_offset_target(other, spot, center, true)?)?,
        ),
    };
    if lower >= center {
        return Err(wing_crossed_error(spec, false, lower, center));
    }
    if upper <= center {
        return Err(wing_crossed_error(spec, true, upper, center));
    }
    Ok((lower, upper))
}

fn resolve_single_wing(
    spec: WingWidthSpec,
    spot: &SpotPrice,
    center: Strike,
    expiration: NaiveDate,
    surface: &IVSurface,
    strikes: &[Strike],
    is_upper: bool,
) -> Result<Strike, SelectionError> {
    let target_f64 = match spec {
        WingWidthSpec::TargetDelta(target_delta) => {
            let delta_surface = DeltaVolSurface::from_iv_surface(surface, DEFAULT_RISK_FREE_RATE);
            resolve_target_delta_strike(
                target_delta,
                expiration,
                surface,
                &delta_surface,
                is_upper,
            )?
        }
        other => resolve_offset_target(other, spot, center, is_upper)?,
    };

    let wing = find_closest_strike(strikes, target_f64)?;
    if (is_upper && wing <= center) || (!is_upper && wing >= center) {
        return Err(wing_crossed_error(spec, is_upper, wing, center));
    }
    Ok(wing)
}

fn resolve_offset_target(
    spec: WingWidthSpec,
    spot: &SpotPrice,
    center: Strike,
    is_upper: bool,
) -> Result<f64, SelectionError> {
    let spot_f64 = spot.to_f64();
    match spec {
        WingWidthSpec::Absolute(width) => {
            let signed = if is_upper { width } else { -width };
            let target_dec = center.value() + signed;
            if target_dec <= Decimal::ZERO {
                return Err(SelectionError::SpreadCreation(
                    ValidationError::InvalidStrike(target_dec),
                ));
            }
            target_dec.try_into().map_err(|_| SelectionError::NoStrikes)
        }
        WingWidthSpec::PctOfSpot(pct) => {
            let offset = spot_f64 * pct;
            let center_f64: f64 = center.into();
            let target = if is_upper {
                center_f64 + offset
            } else {
                center_f64 - offset
            };
            if !target.is_finite() || target <= 0.0 {
                return Err(SelectionError::NoStrikes);
            }
            Ok(target)
        }
        WingWidthSpec::TargetDelta(_) => Err(SelectionError::UnsupportedStrategy(
            "TargetDelta must be resolved via DeltaVolSurface".to_string(),
        )),
    }
}

fn resolve_target_delta_strike(
    target_delta: f64,
    expiration: NaiveDate,
    surface: &IVSurface,
    delta_surface: &DeltaVolSurface,
    is_upper: bool,
) -> Result<f64, SelectionError> {
    // Use surface.spot_price() consistently with DeltaVolSurface smile indexing.
    let surface_spot: f64 = surface
        .spot_price()
        .try_into()
        .map_err(|_| SelectionError::NoIVSurface)?;
    if !surface_spot.is_finite() || surface_spot <= 0.0 {
        return Err(SelectionError::NoIVSurface);
    }
    let tte = delta_surface
        .tte(expiration)
        .ok_or(SelectionError::NoIVSurface)?;
    let slice = delta_surface
        .slice(expiration)
        .ok_or(SelectionError::NoIVSurface)?;
    let (call_delta_for_iv, signed_delta, is_call) = if is_upper {
        (target_delta, target_delta, true)
    } else {
        // VolSlice stores smiles indexed by call delta (0..1); -target_delta put sits at 1 - target_delta.
        (1.0 - target_delta, -target_delta, false)
    };
    if !slice_covers_delta(slice, call_delta_for_iv) {
        return Err(SelectionError::NoIVSurface);
    }
    let iv = slice
        .get_iv(call_delta_for_iv)
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or(SelectionError::NoIVSurface)?;
    delta_to_strike_with_iv(
        signed_delta,
        iv,
        surface_spot,
        tte,
        DEFAULT_RISK_FREE_RATE,
        is_call,
    )
    .ok_or(SelectionError::NoIVSurface)
}

fn wing_crossed_error(
    spec: WingWidthSpec,
    is_upper: bool,
    resolved: Strike,
    center: Strike,
) -> SelectionError {
    let side = if is_upper { "call" } else { "put" };
    let msg = match spec {
        WingWidthSpec::TargetDelta(target_delta) => format!(
            "Resolved {side} wing crossed/collapsed onto center strike (target_delta={target_delta}, resolved={}, center={})",
            resolved.value(),
            center.value()
        ),
        _ => format!(
            "Resolved {side} wing crossed/collapsed onto center strike (resolved={}, center={})",
            resolved.value(),
            center.value()
        ),
    };
    SelectionError::SpreadCreation(ValidationError::InvalidStrikeOrder(msg))
}

fn wing_geometry(lower: Strike, center: Strike, upper: Strike) -> (Decimal, bool) {
    let upper_dist = upper.value() - center.value();
    let lower_dist = center.value() - lower.value();
    (upper_dist.max(lower_dist), upper_dist != lower_dist)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::ATMStrategy;
    use cs_analytics::IVPoint;
    use cs_domain::entities::EarningsEvent;
    use cs_domain::strike_selection::TradeSelectionCriteria;
    use cs_domain::value_objects::EarningsTime;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn make_surface(
        as_of: chrono::DateTime<chrono::Utc>,
        spot: f64,
        expiries: &[NaiveDate],
        strikes: &[f64],
        iv: f64,
    ) -> IVSurface {
        let spot_dec = Decimal::from_f64_retain(spot).unwrap();
        let mut points = Vec::new();
        for &exp in expiries {
            for &k in strikes {
                let k_dec = Decimal::from_f64_retain(k).unwrap();
                for is_call in [true, false] {
                    points.push(IVPoint {
                        strike: k_dec,
                        expiration: exp,
                        iv,
                        timestamp: as_of,
                        underlying_price: spot_dec,
                        is_call,
                        contract_ticker: format!("TEST{exp}{k}{is_call}"),
                    });
                }
            }
        }
        IVSurface::new(points, "TEST".to_string(), as_of, spot_dec)
    }

    fn dummy_event() -> EarningsEvent {
        EarningsEvent::new(
            "TEST".to_string(),
            ymd(2025, 2, 11),
            EarningsTime::AfterMarketClose,
        )
    }

    #[test]
    fn vehicle_spec_parse_covers_all_canonical_ids_and_rejects_invalid() {
        for &id in CANONICAL_VEHICLE_IDS {
            let parsed = VehicleSpec::parse(id, WingWidthSpec::pct_of_spot(0.05).unwrap(), 7)
                .unwrap_or_else(|e| panic!("failed to parse {id}: {e}"));
            assert_eq!(parsed.id, id);
        }
        assert!(VehicleSpec::parse(
            "not-a-vehicle",
            WingWidthSpec::pct_of_spot(0.05).unwrap(),
            7
        )
        .is_err());
        assert!(
            VehicleSpec::parse("butterfly-call-long", WingWidthSpec::PctOfSpot(0.0), 7).is_err()
        );
        assert!(VehicleSpec::parse("strangle-long", WingWidthSpec::TargetDelta(0.5), 7).is_err());
    }

    #[test]
    fn pct_of_spot_and_target_delta_scale_from_50_to_2000_spot() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 2, 12).and_hms_opt(15, 30, 0).unwrap().and_utc();
        let front = ymd(2025, 3, 12); // 30 DTE
        let event = dummy_event();
        let selector = ATMStrategy::new(TradeSelectionCriteria::default());
        let criteria = ExpirationCriteria::new(1, 45, 14, 90).with_min_exit_dte(1);

        // $50 stock with $1 grid
        let strikes_50: Vec<f64> = (35..=65).map(|x| x as f64).collect();
        let surf_50 = make_surface(entry, 50.0, &[front], &strikes_50, 0.35);
        let spot_50 = SpotPrice::new(Decimal::from(50), entry);
        let ctx_50 = StrategyContext::new(&event, entry, exit, &spot_50, &surf_50, &criteria);

        // $2,000 stock with $10 grid
        let strikes_2000: Vec<f64> = (140..=260).map(|x| (x * 10) as f64).collect();
        let surf_2000 = make_surface(entry, 2000.0, &[front], &strikes_2000, 0.35);
        let spot_2000 = SpotPrice::new(Decimal::from(2000), entry);
        let ctx_2000 = StrategyContext::new(&event, entry, exit, &spot_2000, &surf_2000, &criteria);

        let ib_pct = VehicleSpec::parse(
            "iron-butterfly-short",
            WingWidthSpec::pct_of_spot(0.05).unwrap(),
            7,
        )
        .unwrap();
        let t50 = VehicleBuilder::build_trade(&ib_pct, &ctx_50, &selector).unwrap();
        let t2000 = VehicleBuilder::build_trade(&ib_pct, &ctx_2000, &selector).unwrap();
        assert_eq!(t50.center_strike().unwrap().value(), Decimal::from(50));
        assert!(t50.lower_strike().unwrap().value() < Decimal::from(50));
        assert!(t50.upper_strike().unwrap().value() > Decimal::from(50));
        // 5% of $50 is ~$2.50 -> strikes 48 / 50 / 53 (or 47 / 50 / 53)
        let pct_w50: f64 = f64::try_from(t50.wing_width_abs.unwrap()).unwrap() / 50.0;
        let pct_w2000: f64 = f64::try_from(t2000.wing_width_abs.unwrap()).unwrap() / 2000.0;
        assert!((pct_w50 - 0.05).abs() <= 0.02);
        assert!((pct_w2000 - 0.05).abs() <= 0.01);

        // TargetDelta 0.25 works on both spots and picks strictly OTM put < center < OTM call
        let bfly_delta = VehicleSpec::parse(
            "butterfly-call-long",
            WingWidthSpec::target_delta(0.25).unwrap(),
            7,
        )
        .unwrap();
        let d50 = VehicleBuilder::build_trade(&bfly_delta, &ctx_50, &selector).unwrap();
        let d2000 = VehicleBuilder::build_trade(&bfly_delta, &ctx_2000, &selector).unwrap();
        assert!(d50.lower_strike().unwrap() < d50.center_strike().unwrap());
        assert!(d50.center_strike().unwrap() < d50.upper_strike().unwrap());
        assert!(d2000.lower_strike().unwrap() < d2000.center_strike().unwrap());
        assert!(d2000.center_strike().unwrap() < d2000.upper_strike().unwrap());
        assert_eq!(d50.leg_count(), 4);
    }

    #[test]
    fn duplicate_strike_collapse_is_rejected_loudly() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 2, 12).and_hms_opt(15, 30, 0).unwrap().and_utc();
        let front = ymd(2025, 3, 12);
        let event = dummy_event();
        let selector = ATMStrategy::new(TradeSelectionCriteria::default());
        let criteria = ExpirationCriteria::new(1, 45, 14, 90);

        // Coarse $10 grid with 1% wing ($1 offset) snaps wings straight back onto center 100.
        let surface = make_surface(entry, 100.0, &[front], &[90.0, 100.0, 110.0], 0.30);
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let ctx = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria);

        for id in [
            "vertical-call-long",
            "vertical-put-short",
            "butterfly-call-long",
            "iron-butterfly-short",
            "strangle-long",
        ] {
            let spec =
                VehicleSpec::parse(id, WingWidthSpec::pct_of_spot(0.01).unwrap(), 7).unwrap();
            let err = VehicleBuilder::build_trade(&spec, &ctx, &selector)
                .expect_err(&format!("{id} should reject collapsed strikes"));
            assert!(
                matches!(
                    err,
                    SelectionError::SpreadCreation(ValidationError::InvalidStrikeOrder(_))
                ),
                "{id} returned unexpected error: {err}"
            );
        }
    }

    #[test]
    fn min_exit_dte_is_enforced_across_every_vehicle() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 2, 12).and_hms_opt(15, 30, 0).unwrap().and_utc();
        let too_soon = ymd(2025, 2, 12); // 0 DTE at exit
        let valid_front = ymd(2025, 2, 17); // 5 DTE at exit (>= 2)
        let valid_back = ymd(2025, 3, 7);
        let strikes: Vec<f64> = (80..=120).step_by(5).map(|x| x as f64).collect();
        let surface = make_surface(
            entry,
            100.0,
            &[too_soon, valid_front, valid_back],
            &strikes,
            0.35,
        );
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let event = dummy_event();
        let selector = ATMStrategy::new(TradeSelectionCriteria::default());
        let criteria = ExpirationCriteria::new(1, 45, 14, 90).with_min_exit_dte(2);
        let ctx = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria);

        for &id in CANONICAL_VEHICLE_IDS {
            let spec =
                VehicleSpec::parse(id, WingWidthSpec::pct_of_spot(0.05).unwrap(), 1).unwrap();
            let trade = VehicleBuilder::build_trade(&spec, &ctx, &selector)
                .unwrap_or_else(|e| panic!("{id} failed unexpectedly: {e}"));
            assert!(
                trade.front_expiry().unwrap() >= valid_front,
                "{id} selected {} < {valid_front}",
                trade.front_expiry().unwrap()
            );
        }

        // Only 0-DTE expiry present -> every vehicle fails loudly.
        let only_soon = make_surface(entry, 100.0, &[too_soon], &strikes, 0.35);
        let ctx_fail = StrategyContext::new(&event, entry, exit, &spot, &only_soon, &criteria);
        for &id in CANONICAL_VEHICLE_IDS {
            let spec =
                VehicleSpec::parse(id, WingWidthSpec::pct_of_spot(0.05).unwrap(), 1).unwrap();
            assert!(
                VehicleBuilder::build_trade(&spec, &ctx_fail, &selector).is_err(),
                "{id} should reject 0-DTE expiry"
            );
        }
    }

    #[test]
    fn exact_leg_strikes_and_signs_for_verticals_calendars_butterflies_ib_and_strangle() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 2, 12).and_hms_opt(15, 30, 0).unwrap().and_utc();
        let front = ymd(2025, 3, 12); // 30 DTE
        let back = ymd(2025, 4, 11); // 60 DTE
        let strikes: Vec<f64> = (80..=120).step_by(5).map(|x| x as f64).collect();
        let surface = make_surface(entry, 100.0, &[front, back], &strikes, 0.35);
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let event = dummy_event();
        let selector = ATMStrategy::new(TradeSelectionCriteria::default());
        let criteria = ExpirationCriteria::new(1, 45, 14, 90).with_min_exit_dte(1);
        let ctx = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria);
        let abs5 = WingWidthSpec::absolute(Decimal::from(5)).unwrap();

        let leg_sig = |t: &StructuredTrade| -> Vec<(Decimal, NaiveDate, OptionType, LegPosition)> {
            let mut v: Vec<_> = t
                .legs
                .iter()
                .map(|(l, p)| (l.strike.value(), l.expiration, l.option_type, *p))
                .collect();
            v.sort_by_key(|&(k, exp, opt, pos)| {
                (
                    exp,
                    k,
                    matches!(opt, OptionType::Put),
                    matches!(pos, LegPosition::Short),
                )
            });
            v
        };

        let build = |id: &str| {
            let spec = VehicleSpec::parse(id, abs5, 7).unwrap();
            VehicleBuilder::build_trade(&spec, &ctx, &selector).unwrap()
        };

        // All 4 verticals
        assert_eq!(
            leg_sig(&build("vertical-call-long")),
            vec![
                (
                    Decimal::from(100),
                    front,
                    OptionType::Call,
                    LegPosition::Long
                ),
                (
                    Decimal::from(105),
                    front,
                    OptionType::Call,
                    LegPosition::Short
                ),
            ]
        );
        assert_eq!(
            leg_sig(&build("vertical-call-short")),
            vec![
                (
                    Decimal::from(100),
                    front,
                    OptionType::Call,
                    LegPosition::Short
                ),
                (
                    Decimal::from(105),
                    front,
                    OptionType::Call,
                    LegPosition::Long
                ),
            ]
        );
        assert_eq!(
            leg_sig(&build("vertical-put-long")),
            vec![
                (
                    Decimal::from(95),
                    front,
                    OptionType::Put,
                    LegPosition::Short
                ),
                (
                    Decimal::from(100),
                    front,
                    OptionType::Put,
                    LegPosition::Long
                ),
            ]
        );
        assert_eq!(
            leg_sig(&build("vertical-put-short")),
            vec![
                (Decimal::from(95), front, OptionType::Put, LegPosition::Long),
                (
                    Decimal::from(100),
                    front,
                    OptionType::Put,
                    LegPosition::Short
                ),
            ]
        );

        // Short calendars (long front, short back)
        assert_eq!(
            leg_sig(&build("calendar-call-short")),
            vec![
                (
                    Decimal::from(100),
                    front,
                    OptionType::Call,
                    LegPosition::Long
                ),
                (
                    Decimal::from(100),
                    back,
                    OptionType::Call,
                    LegPosition::Short
                ),
            ]
        );
        assert_eq!(
            leg_sig(&build("calendar-put-short")),
            vec![
                (
                    Decimal::from(100),
                    front,
                    OptionType::Put,
                    LegPosition::Long
                ),
                (
                    Decimal::from(100),
                    back,
                    OptionType::Put,
                    LegPosition::Short
                ),
            ]
        );
        assert_eq!(
            leg_sig(&build("calendar-straddle-short")),
            vec![
                (
                    Decimal::from(100),
                    front,
                    OptionType::Call,
                    LegPosition::Long
                ),
                (
                    Decimal::from(100),
                    front,
                    OptionType::Put,
                    LegPosition::Long
                ),
                (
                    Decimal::from(100),
                    back,
                    OptionType::Call,
                    LegPosition::Short
                ),
                (
                    Decimal::from(100),
                    back,
                    OptionType::Put,
                    LegPosition::Short
                ),
            ]
        );

        // Short butterflies (-1/+2/-1)
        assert_eq!(
            leg_sig(&build("butterfly-call-short")),
            vec![
                (
                    Decimal::from(95),
                    front,
                    OptionType::Call,
                    LegPosition::Short
                ),
                (
                    Decimal::from(100),
                    front,
                    OptionType::Call,
                    LegPosition::Long
                ),
                (
                    Decimal::from(100),
                    front,
                    OptionType::Call,
                    LegPosition::Long
                ),
                (
                    Decimal::from(105),
                    front,
                    OptionType::Call,
                    LegPosition::Short
                ),
            ]
        );
        assert_eq!(
            leg_sig(&build("butterfly-put-short")),
            vec![
                (
                    Decimal::from(95),
                    front,
                    OptionType::Put,
                    LegPosition::Short
                ),
                (
                    Decimal::from(100),
                    front,
                    OptionType::Put,
                    LegPosition::Long
                ),
                (
                    Decimal::from(100),
                    front,
                    OptionType::Put,
                    LegPosition::Long
                ),
                (
                    Decimal::from(105),
                    front,
                    OptionType::Put,
                    LegPosition::Short
                ),
            ]
        );

        // Long iron butterfly (long ATM C/P, short wings)
        assert_eq!(
            leg_sig(&build("iron-butterfly-long")),
            vec![
                (
                    Decimal::from(95),
                    front,
                    OptionType::Put,
                    LegPosition::Short
                ),
                (
                    Decimal::from(100),
                    front,
                    OptionType::Call,
                    LegPosition::Long
                ),
                (
                    Decimal::from(100),
                    front,
                    OptionType::Put,
                    LegPosition::Long
                ),
                (
                    Decimal::from(105),
                    front,
                    OptionType::Call,
                    LegPosition::Short
                ),
            ]
        );

        // Short strangle (short 95P / short 105C)
        assert_eq!(
            leg_sig(&build("strangle-short")),
            vec![
                (
                    Decimal::from(95),
                    front,
                    OptionType::Put,
                    LegPosition::Short
                ),
                (
                    Decimal::from(105),
                    front,
                    OptionType::Call,
                    LegPosition::Short
                ),
            ]
        );
    }

    #[test]
    fn target_delta_crossing_sparse_smile_and_surface_spot_consistency() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 2, 12).and_hms_opt(15, 30, 0).unwrap().and_utc();
        let front = ymd(2025, 6, 20); // ~130 DTE
        let event = dummy_event();
        let selector = ATMStrategy::new(TradeSelectionCriteria::default());
        let criteria = ExpirationCriteria::new(1, 200, 14, 300);

        // High IV + long TTE shifts 0.45Δ put strike ABOVE spot (center=100) because of lognormal +r drift.
        let strikes: Vec<f64> = (40..=180).step_by(5).map(|x| x as f64).collect();
        let high_iv_surface = make_surface(entry, 100.0, &[front], &strikes, 1.20);
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let ctx_high_iv =
            StrategyContext::new(&event, entry, exit, &spot, &high_iv_surface, &criteria);
        let spec_45d = VehicleSpec::parse(
            "butterfly-call-long",
            WingWidthSpec::target_delta(0.45).unwrap(),
            7,
        )
        .unwrap();
        let err = VehicleBuilder::build_trade(&spec_45d, &ctx_high_iv, &selector)
            .expect_err("0.45d put wing should cross above center under high IV/TTE");
        let msg = err.to_string();
        assert!(
            matches!(
                err,
                SelectionError::SpreadCreation(ValidationError::InvalidStrikeOrder(_))
            ) && msg.contains("crossed/collapsed onto center strike")
                && msg.contains("target_delta=0.45"),
            "unexpected error: {msg}"
        );

        // Sparse smile that does not bracket 0.25/0.75 delta fails loudly with NoIVSurface.
        let sparse_surface = make_surface(entry, 100.0, &[front], &[99.0, 100.0, 101.0], 0.35);
        let ctx_sparse =
            StrategyContext::new(&event, entry, exit, &spot, &sparse_surface, &criteria);
        let spec_25d = VehicleSpec::parse(
            "strangle-long",
            WingWidthSpec::target_delta(0.25).unwrap(),
            7,
        )
        .unwrap();
        assert!(matches!(
            VehicleBuilder::build_trade(&spec_25d, &ctx_sparse, &selector),
            Err(SelectionError::NoIVSurface)
        ));

        // When ctx.spot differs from surface.spot_price(), TargetDelta inversion uses surface.spot_price()
        // consistently with DeltaVolSurface indexing (so strikes match surface_spot=100, not ctx.spot=130).
        let base_surface = make_surface(entry, 100.0, &[ymd(2025, 3, 12)], &strikes, 0.35);
        let crit_short = ExpirationCriteria::new(1, 45, 14, 90);
        let ctx_aligned =
            StrategyContext::new(&event, entry, exit, &spot, &base_surface, &crit_short);
        let drifted_spot = SpotPrice::new(Decimal::from(104), entry);
        let ctx_drifted = StrategyContext::new(
            &event,
            entry,
            exit,
            &drifted_spot,
            &base_surface,
            &crit_short,
        );
        let t_aligned = VehicleBuilder::build_trade(&spec_25d, &ctx_aligned, &selector).unwrap();
        let t_drifted = VehicleBuilder::build_trade(&spec_25d, &ctx_drifted, &selector).unwrap();
        assert_eq!(t_drifted.lower_strike(), t_aligned.lower_strike());
        assert_eq!(t_drifted.upper_strike(), t_aligned.upper_strike());
    }

    #[test]
    fn max_short_dte_non_positive_targets_spot_zero_and_invalid_iv_filtering() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 2, 12).and_hms_opt(15, 30, 0).unwrap().and_utc();
        let front = ymd(2025, 3, 12); // 30 DTE
        let back = ymd(2025, 4, 11); // 60 DTE
        let strikes: Vec<f64> = (80..=120).step_by(5).map(|x| x as f64).collect();
        let surface = make_surface(entry, 100.0, &[front, back], &strikes, 0.35);
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let event = dummy_event();
        let selector = ATMStrategy::new(TradeSelectionCriteria::default());

        // max_short_dte = 20 rejects 30-DTE expiry across every single-expiry vehicle.
        let tight_criteria = ExpirationCriteria::new(1, 20, 14, 90);
        let ctx_tight = StrategyContext::new(&event, entry, exit, &spot, &surface, &tight_criteria);
        for id in [
            "straddle-long",
            "straddle-short",
            "strangle-short",
            "vertical-call-long",
            "butterfly-call-long",
            "iron-butterfly-short",
        ] {
            let spec =
                VehicleSpec::parse(id, WingWidthSpec::absolute(Decimal::from(5)).unwrap(), 7)
                    .unwrap();
            assert!(
                matches!(
                    VehicleBuilder::build_trade(&spec, &ctx_tight, &selector),
                    Err(SelectionError::NoExpirations)
                ),
                "{id} should reject expiry exceeding max_short_dte"
            );
        }

        // Absolute and PctOfSpot producing target <= 0 fail loudly.
        let criteria = ExpirationCriteria::new(1, 45, 14, 90);
        let ctx = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria);
        let too_wide_abs = VehicleSpec::parse(
            "strangle-long",
            WingWidthSpec::absolute(Decimal::from(100)).unwrap(),
            7,
        )
        .unwrap();
        assert!(matches!(
            VehicleBuilder::build_trade(&too_wide_abs, &ctx, &selector),
            Err(SelectionError::SpreadCreation(ValidationError::InvalidStrike(d))) if d == Decimal::ZERO
        ));
        // Center=50 with spot=100 (closest strike to 100 on [50, 160] is 50) and pct=0.6 yields 50 - 60 = -10 <= 0.
        let wide_gap_surface = make_surface(entry, 100.0, &[front], &[50.0, 160.0], 0.35);
        let ctx_gap =
            StrategyContext::new(&event, entry, exit, &spot, &wide_gap_surface, &criteria);
        let too_wide_pct =
            VehicleSpec::parse("strangle-long", WingWidthSpec::pct_of_spot(0.6).unwrap(), 7)
                .unwrap();
        assert!(matches!(
            VehicleBuilder::build_trade(&too_wide_pct, &ctx_gap, &selector),
            Err(SelectionError::NoStrikes)
        ));

        // spot == 0 and negative spot rejected at top of build_trade for Straddle/Calendar/CalendarStraddle.
        for bad_spot in [Decimal::ZERO, Decimal::from(-10)] {
            let zero_spot = SpotPrice::new(bad_spot, entry);
            let ctx_bad =
                StrategyContext::new(&event, entry, exit, &zero_spot, &surface, &criteria);
            for id in ["straddle-long", "calendar-call", "calendar-straddle"] {
                let spec =
                    VehicleSpec::parse(id, WingWidthSpec::pct_of_spot(0.05).unwrap(), 7).unwrap();
                assert!(
                    matches!(
                        VehicleBuilder::build_trade(&spec, &ctx_bad, &selector),
                        Err(SelectionError::NoStrikes)
                    ),
                    "{id} should reject non-positive spot {bad_spot}"
                );
            }
        }

        // Non-finite/non-positive IV points are excluded from candidate strikes.
        let mut pts = surface.points().to_vec();
        for (idx, iv) in [(100, f64::NAN), (105, -0.1), (95, 0.0)] {
            pts.retain(|p| p.strike != Decimal::from(idx));
            pts.push(IVPoint {
                strike: Decimal::from(idx),
                expiration: front,
                iv,
                timestamp: entry,
                underlying_price: Decimal::from(100),
                is_call: true,
                contract_ticker: format!("BAD{idx}"),
            });
        }
        let filtered_surf = IVSurface::new(pts, "TEST".to_string(), entry, Decimal::from(100));
        let ctx_filt = StrategyContext::new(&event, entry, exit, &spot, &filtered_surf, &criteria);
        let bfly = VehicleSpec::parse(
            "butterfly-call-long",
            WingWidthSpec::absolute(Decimal::from(20)).unwrap(),
            7,
        )
        .unwrap();
        let trade = VehicleBuilder::build_trade(&bfly, &ctx_filt, &selector).unwrap();
        assert_eq!(trade.center_strike().unwrap().value(), Decimal::from(90));
        assert_eq!(trade.lower_strike().unwrap().value(), Decimal::from(80));
        assert_eq!(trade.upper_strike().unwrap().value(), Decimal::from(110));
    }

    #[test]
    fn composed_strategy_exposes_signal_and_vehicle() {
        let timing = TimingStrategy::for_earnings(cs_domain::TimingConfig::default());
        let rules = RuleEvaluator::new(cs_domain::RulesConfig::default());
        let signal = SignalSpec::new("organic", timing, rules);
        let vehicle = VehicleSpec::parse(
            "butterfly-put-short",
            WingWidthSpec::pct_of_spot(0.05).unwrap(),
            7,
        )
        .unwrap();
        let composed = ComposedStrategy::new(signal, vehicle);
        assert_eq!(composed.name(), "butterfly-put-short");
        assert_eq!(composed.signal().name, "organic");
        assert_eq!(composed.vehicle().id, "butterfly-put-short");
        assert_eq!(composed.min_iv_ratio(), None);
    }

    #[test]
    fn long_straddle_honors_min_and_max_dte_bounds() {
        let entry = ymd(2025, 1, 10).and_hms_opt(15, 45, 0).unwrap().and_utc();
        let exit = ymd(2025, 1, 17).and_hms_opt(19, 55, 0).unwrap().and_utc();
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 20),
            EarningsTime::AfterMarketClose,
        );
        let spot = SpotPrice::new(Decimal::new(100, 0), entry);
        let surface = make_surface(
            entry,
            100.0,
            &[ymd(2025, 1, 24), ymd(2025, 3, 21)],
            &[90.0, 100.0, 110.0],
            0.40,
        );
        let criteria = ExpirationCriteria::new(1, 30, 14, 90);
        let ctx = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria);
        let selector = ATMStrategy::default();
        let signal = SignalSpec::new(
            "straddle",
            TimingStrategy::for_straddle(cs_domain::TimingConfig::default(), 5, 1),
            RuleEvaluator::new(cs_domain::RulesConfig::default()),
        );
        let wing = WingWidthSpec::absolute(Decimal::from(10)).unwrap();

        // min_straddle_dte=7 -> 2025-01-24 (14 DTE) is selected and passes max_short_dte=30
        let strat_ok = ComposedStrategy::new(
            signal.clone(),
            VehicleSpec::parse("straddle-long", wing, 7).unwrap(),
        );
        let trade = strat_ok.select_trade(&ctx, &selector).unwrap();
        assert_eq!(trade.front_expiry(), Some(ymd(2025, 1, 24)));

        // min_straddle_dte=20 -> skips 2025-01-24, picks 2025-03-21 (70 DTE), rejected by max_short_dte=30
        let strat_too_far = ComposedStrategy::new(
            signal,
            VehicleSpec::parse("straddle-long", wing, 20).unwrap(),
        );
        assert!(matches!(
            strat_too_far.select_trade(&ctx, &selector),
            Err(SelectionError::NoExpirations)
        ));
    }

    fn assert_core_vehicles_select_short_expiry(
        ctx: &StrategyContext<'_>,
        expected_short: NaiveDate,
        expected_long: NaiveDate,
    ) {
        let selector = ATMStrategy::default();
        let wing = WingWidthSpec::absolute(Decimal::new(10, 0)).unwrap();

        for id in ["calendar-call", "calendar-straddle"] {
            let spec = VehicleSpec::parse(id, wing, 3).unwrap();
            let trade = VehicleBuilder::build_trade(&spec, ctx, &selector).unwrap();
            assert_eq!(trade.front_expiry(), Some(expected_short), "{id}");
            assert_eq!(trade.back_expiry(), Some(expected_long), "{id}");
        }
        for id in [
            "straddle-long",
            "straddle-short",
            "iron-butterfly-short",
            "iron-butterfly-long",
        ] {
            let spec = VehicleSpec::parse(id, wing, 3).unwrap();
            let trade = VehicleBuilder::build_trade(&spec, ctx, &selector).unwrap();
            assert_eq!(trade.front_expiry(), Some(expected_short), "{id}");
        }
    }

    #[test]
    fn min_exit_dte_zero_skips_before_exit_and_permits_exit_date() {
        let entry = ymd(2025, 7, 7).and_hms_opt(19, 45, 0).unwrap().and_utc();
        let exit = ymd(2025, 7, 14).and_hms_opt(19, 55, 0).unwrap().and_utc();
        let event = EarningsEvent::new(
            "ASML".into(),
            ymd(2025, 7, 16),
            EarningsTime::BeforeMarketOpen,
        );
        let spot = SpotPrice::new(Decimal::new(100, 0), entry);
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);

        let surface_no_same_day = make_surface(
            entry,
            100.0,
            &[ymd(2025, 7, 11), ymd(2025, 7, 18), ymd(2025, 8, 15)],
            &[90.0, 100.0, 110.0],
            0.40,
        );
        let ctx = StrategyContext::new(&event, entry, exit, &spot, &surface_no_same_day, &criteria);
        assert_core_vehicles_select_short_expiry(&ctx, ymd(2025, 7, 18), ymd(2025, 8, 15));

        let surface_with_same_day = make_surface(
            entry,
            100.0,
            &[
                ymd(2025, 7, 11),
                ymd(2025, 7, 14),
                ymd(2025, 7, 18),
                ymd(2025, 8, 15),
            ],
            &[90.0, 100.0, 110.0],
            0.40,
        );
        let ctx_same_day = StrategyContext::new(
            &event,
            entry,
            exit,
            &spot,
            &surface_with_same_day,
            &criteria,
        );
        assert_core_vehicles_select_short_expiry(&ctx_same_day, ymd(2025, 7, 14), ymd(2025, 8, 15));
    }

    #[test]
    fn min_exit_dte_positive_skips_zero_dte_and_enforces_remaining_maturity() {
        let entry = ymd(2025, 7, 7).and_hms_opt(19, 45, 0).unwrap().and_utc();
        let exit = ymd(2025, 7, 14).and_hms_opt(19, 55, 0).unwrap().and_utc();
        let event = EarningsEvent::new(
            "ASML".into(),
            ymd(2025, 7, 16),
            EarningsTime::BeforeMarketOpen,
        );
        let spot = SpotPrice::new(Decimal::new(100, 0), entry);
        let surface = make_surface(
            entry,
            100.0,
            &[
                ymd(2025, 7, 11),
                ymd(2025, 7, 14),
                ymd(2025, 7, 15),
                ymd(2025, 7, 16),
                ymd(2025, 8, 15),
            ],
            &[90.0, 100.0, 110.0],
            0.40,
        );

        let criteria_1 = ExpirationCriteria::new(3, 45, 14, 90).with_min_exit_dte(1);
        let ctx_1 = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria_1);
        assert_core_vehicles_select_short_expiry(&ctx_1, ymd(2025, 7, 15), ymd(2025, 8, 15));

        let criteria_2 = ExpirationCriteria::new(3, 45, 14, 90).with_min_exit_dte(2);
        let ctx_2 = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria_2);
        assert_core_vehicles_select_short_expiry(&ctx_2, ymd(2025, 7, 16), ymd(2025, 8, 15));
    }

    #[test]
    fn composed_strategy_checks_traded_leg_iv_ratio() {
        let signal = SignalSpec::new(
            "calendar_spread",
            TimingStrategy::for_earnings(cs_domain::TimingConfig::default()),
            RuleEvaluator::new(cs_domain::RulesConfig::default()),
        );
        let vehicle = VehicleSpec::parse(
            "calendar-call",
            WingWidthSpec::absolute(Decimal::ONE).unwrap(),
            7,
        )
        .unwrap();
        let strat = ComposedStrategy::new(signal, vehicle).with_min_iv_ratio(Some(1.10));

        assert!(strat
            .check_entry_metrics(&EntryMetrics {
                success: true,
                iv_ratio_entry: Some(1.15),
            })
            .is_ok());
        assert_eq!(
            strat
                .check_entry_metrics(&EntryMetrics {
                    success: true,
                    iv_ratio_entry: Some(1.05),
                })
                .unwrap_err()
                .reason,
            "IV_RATIO_BELOW_MIN"
        );
        assert_eq!(
            strat
                .check_entry_metrics(&EntryMetrics {
                    success: true,
                    iv_ratio_entry: None,
                })
                .unwrap_err()
                .reason,
            "IV_RATIO_UNAVAILABLE"
        );
        assert!(strat
            .check_entry_metrics(&EntryMetrics {
                success: false,
                iv_ratio_entry: None,
            })
            .is_ok());
    }
}
