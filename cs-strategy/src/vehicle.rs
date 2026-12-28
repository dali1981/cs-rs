//! Payoff vehicle specifications, declarative leg specs, expiry slot resolution,
//! and composed strategy adapter.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use cs_analytics::{
    delta_to_strike_with_iv, DeltaVolSurface, IVSurface, OptionDelta, DEFAULT_RISK_FREE_RATE,
};
use cs_domain::entities::{OptionLeg, StructuredTrade};
use cs_domain::strike_selection::{find_closest_strike, ExpirySchedule, SelectionError};
use cs_domain::trade::LegPosition;
use cs_domain::value_objects::{
    CallPut, LegSpec, LegStrikeSpec, SpotPrice, Strike, StructureKind, TradeDirection,
    ValidationError, WingSide, WingWidthSpec,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::rules::RuleEvaluator;
use crate::selection::StrikeSelector;
use crate::signal::SignalSpec;
use crate::strategy::{EntryMetrics, OptionsStrategy, StrategyContext, StrategyRejection};
use crate::surface_features::slice_covers_delta;
use crate::timing::TimingStrategy;

/// The one vehicle table: ID, structure, direction and option type.
const CANONICAL_VEHICLES: &[(&str, StructureKind, TradeDirection, CallPut)] = &[
    (
        "straddle-long",
        StructureKind::Straddle,
        TradeDirection::Long,
        CallPut::Call,
    ),
    (
        "straddle-short",
        StructureKind::Straddle,
        TradeDirection::Short,
        CallPut::Call,
    ),
    (
        "strangle-long",
        StructureKind::Strangle,
        TradeDirection::Long,
        CallPut::Call,
    ),
    (
        "strangle-short",
        StructureKind::Strangle,
        TradeDirection::Short,
        CallPut::Call,
    ),
    (
        "butterfly-call-long",
        StructureKind::Butterfly,
        TradeDirection::Long,
        CallPut::Call,
    ),
    (
        "butterfly-call-short",
        StructureKind::Butterfly,
        TradeDirection::Short,
        CallPut::Call,
    ),
    (
        "butterfly-put-long",
        StructureKind::Butterfly,
        TradeDirection::Long,
        CallPut::Put,
    ),
    (
        "butterfly-put-short",
        StructureKind::Butterfly,
        TradeDirection::Short,
        CallPut::Put,
    ),
    (
        "iron-butterfly-short",
        StructureKind::IronButterfly,
        TradeDirection::Short,
        CallPut::Call,
    ),
    (
        "iron-butterfly-long",
        StructureKind::IronButterfly,
        TradeDirection::Long,
        CallPut::Call,
    ),
    (
        "condor-call-long",
        StructureKind::Condor,
        TradeDirection::Long,
        CallPut::Call,
    ),
    (
        "condor-call-short",
        StructureKind::Condor,
        TradeDirection::Short,
        CallPut::Call,
    ),
    (
        "condor-put-long",
        StructureKind::Condor,
        TradeDirection::Long,
        CallPut::Put,
    ),
    (
        "condor-put-short",
        StructureKind::Condor,
        TradeDirection::Short,
        CallPut::Put,
    ),
    (
        "iron-condor-short",
        StructureKind::IronCondor,
        TradeDirection::Short,
        CallPut::Call,
    ),
    (
        "iron-condor-long",
        StructureKind::IronCondor,
        TradeDirection::Long,
        CallPut::Call,
    ),
    (
        "vertical-call-long",
        StructureKind::Vertical,
        TradeDirection::Long,
        CallPut::Call,
    ),
    (
        "vertical-call-short",
        StructureKind::Vertical,
        TradeDirection::Short,
        CallPut::Call,
    ),
    (
        "vertical-put-long",
        StructureKind::Vertical,
        TradeDirection::Long,
        CallPut::Put,
    ),
    (
        "vertical-put-short",
        StructureKind::Vertical,
        TradeDirection::Short,
        CallPut::Put,
    ),
    (
        "calendar-call",
        StructureKind::Calendar,
        TradeDirection::Long,
        CallPut::Call,
    ),
    (
        "calendar-call-short",
        StructureKind::Calendar,
        TradeDirection::Short,
        CallPut::Call,
    ),
    (
        "calendar-put",
        StructureKind::Calendar,
        TradeDirection::Long,
        CallPut::Put,
    ),
    (
        "calendar-put-short",
        StructureKind::Calendar,
        TradeDirection::Short,
        CallPut::Put,
    ),
    (
        "calendar-straddle",
        StructureKind::CalendarStraddle,
        TradeDirection::Long,
        CallPut::Call,
    ),
    (
        "calendar-straddle-short",
        StructureKind::CalendarStraddle,
        TradeDirection::Short,
        CallPut::Call,
    ),
];

/// Canonical payoff vehicle identifiers accepted by [`VehicleSpec::parse`], in table order.
pub const CANONICAL_VEHICLE_IDS: &[&str] = &{
    let mut ids = [""; CANONICAL_VEHICLES.len()];
    let mut i = 0;
    while i < CANONICAL_VEHICLES.len() {
        ids[i] = CANONICAL_VEHICLES[i].0;
        i += 1;
    }
    ids
};

const DEFAULT_SLOTS: &[&str] = &["e0", "e1"];

/// One resolved expiry slot: the chosen date, its valid strikes, and its ATM center strike.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSlot {
    pub expiration: NaiveDate,
    pub strikes: Vec<Strike>,
    pub center: Strike,
}

#[derive(Debug, Clone)]
enum SlotResolutionError {
    NoStrikes,
    NoExpirations,
    UnknownSlot(String),
    DependencyFailed { slot: String, dependency: String },
}

impl From<&SlotResolutionError> for SelectionError {
    fn from(err: &SlotResolutionError) -> Self {
        match err {
            SlotResolutionError::NoStrikes => SelectionError::NoStrikes,
            SlotResolutionError::NoExpirations => SelectionError::NoExpirations,
            SlotResolutionError::UnknownSlot(slot) => {
                SelectionError::UnsupportedStrategy(format!("unknown expiry slot '{slot}'"))
            }
            SlotResolutionError::DependencyFailed { slot, dependency } => {
                SelectionError::UnsupportedStrategy(format!(
                    "expiry slot '{slot}' could not resolve because dependency '{dependency}' failed"
                ))
            }
        }
    }
}

/// Per-event table of resolved expiry slots. Errors are stored per slot so an
/// unavailable later slot never drops vehicles that only use earlier slots.
#[derive(Debug, Clone)]
pub struct ResolvedExpiries {
    slots: BTreeMap<String, Result<ResolvedSlot, SlotResolutionError>>,
}

impl ResolvedExpiries {
    /// Look up a resolved slot, returning a `SelectionError` if absent or unresolved.
    pub fn get(&self, slot: &str) -> Result<&ResolvedSlot, SelectionError> {
        match self.slots.get(slot) {
            Some(Ok(resolved)) => Ok(resolved),
            Some(Err(err)) => Err(err.into()),
            None => Err(SelectionError::UnsupportedStrategy(format!(
                "unknown expiry slot '{slot}'"
            ))),
        }
    }
}

/// Declarative specification of a payoff vehicle, independent of entry timing and rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VehicleSpec {
    pub id: String,
    pub kind: StructureKind,
    pub direction: TradeDirection,
    pub option_type: CallPut,
    pub wing_width: WingWidthSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_width: Option<WingWidthSpec>,
    pub legs: Vec<LegSpec>,
}

impl VehicleSpec {
    /// Whether `token` identifies a 4-strike structure that requires an explicit `body_width`.
    pub fn requires_body_width(token: &str) -> Result<bool, String> {
        lookup_canonical_vehicle(token).map(|(_, kind, _, _)| kind.is_four_strike())
    }

    /// Parse a canonical vehicle ID bound to the default neutral two-slot names (`e0`, `e1`).
    pub fn parse(
        token: &str,
        wing_width: WingWidthSpec,
        body_width: Option<WingWidthSpec>,
    ) -> Result<Self, String> {
        Self::parse_with_slots(token, wing_width, body_width, DEFAULT_SLOTS)
    }

    /// Parse a canonical vehicle ID bound to the unique ordered chain of `schedule`.
    pub fn parse_for_schedule(
        token: &str,
        wing_width: WingWidthSpec,
        body_width: Option<WingWidthSpec>,
        schedule: &ExpirySchedule,
    ) -> Result<Self, String> {
        let chain = schedule.ordered_chain()?;
        let refs: Vec<&str> = chain.iter().map(String::as_str).collect();
        Self::parse_with_slots(token, wing_width, body_width, &refs)
    }

    /// Parse a canonical vehicle ID bound to caller-supplied ordered expiry slot names.
    pub fn parse_with_slots(
        token: &str,
        wing_width: WingWidthSpec,
        body_width: Option<WingWidthSpec>,
        slots: &[&str],
    ) -> Result<Self, String> {
        wing_width.validate()?;
        if let Some(bw) = body_width {
            bw.validate()?;
        }
        let (id, kind, direction, option_type) = lookup_canonical_vehicle(token)?;
        if kind.is_four_strike() {
            let bw = body_width.ok_or_else(|| {
                format!(
                    "4-strike vehicle '{id}' requires an explicit body_width (no implicit multiplier)"
                )
            })?;
            validate_four_strike_widths(id, bw, wing_width)?;
        } else if body_width.is_some() {
            return Err(format!(
                "vehicle '{id}' is not a 4-strike structure and does not accept body_width"
            ));
        }
        let legs = legs_for_vehicle(
            id,
            kind,
            direction,
            option_type,
            wing_width,
            body_width,
            slots,
        )?;
        for leg in &legs {
            leg.validate()?;
        }
        Ok(Self {
            id: id.to_string(),
            kind,
            direction,
            option_type,
            wing_width,
            body_width,
            legs,
        })
    }
}

fn validate_four_strike_widths(
    id: &str,
    body_width: WingWidthSpec,
    wing_width: WingWidthSpec,
) -> Result<(), String> {
    body_width.validate()?;
    wing_width.validate()?;
    if let (WingWidthSpec::TargetDelta(inner_d), WingWidthSpec::TargetDelta(outer_d)) =
        (body_width, wing_width)
    {
        if inner_d <= outer_d {
            return Err(format!(
                "4-strike vehicle '{id}' requires body TargetDelta > wing TargetDelta, got body={inner_d} <= wing={outer_d}"
            ));
        }
    }
    Ok(())
}

fn lookup_canonical_vehicle(
    token: &str,
) -> Result<(&'static str, StructureKind, TradeDirection, CallPut), String> {
    let normalized = token.trim().to_lowercase().replace('_', "-");
    CANONICAL_VEHICLES
        .iter()
        .copied()
        .find(|(id, ..)| *id == normalized)
        .ok_or_else(|| {
            format!(
                "unknown vehicle '{token}'; expected one of: {}",
                CANONICAL_VEHICLE_IDS.join(", ")
            )
        })
}

fn flip_position(pos: LegPosition) -> LegPosition {
    match pos {
        LegPosition::Long => LegPosition::Short,
        LegPosition::Short => LegPosition::Long,
    }
}

fn direction_position(direction: TradeDirection) -> LegPosition {
    match direction {
        TradeDirection::Long => LegPosition::Long,
        TradeDirection::Short => LegPosition::Short,
    }
}

fn legs_for_vehicle(
    id: &str,
    kind: StructureKind,
    direction: TradeDirection,
    option_type: CallPut,
    wing_width: WingWidthSpec,
    body_width: Option<WingWidthSpec>,
    slots: &[&str],
) -> Result<Vec<LegSpec>, String> {
    let s0 = slots
        .first()
        .copied()
        .ok_or_else(|| format!("vehicle '{id}' requires at least 1 expiry slot"))?;
    let require_s1 = || -> Result<&str, String> {
        slots.get(1).copied().ok_or_else(|| {
            format!(
                "vehicle '{id}' requires 2 expiry slots, but schedule defines {}",
                slots.len()
            )
        })
    };
    let lower = LegStrikeSpec::Offset {
        side: WingSide::Lower,
        width: wing_width,
    };
    let upper = LegStrikeSpec::Offset {
        side: WingSide::Upper,
        width: wing_width,
    };
    let pos = direction_position(direction);
    let opp = flip_position(pos);

    let legs = match kind {
        StructureKind::Straddle => vec![
            LegSpec::new(pos, 1, CallPut::Call, s0, LegStrikeSpec::Atm)?,
            LegSpec::new(pos, 1, CallPut::Put, s0, LegStrikeSpec::Atm)?,
        ],
        StructureKind::Strangle => vec![
            LegSpec::new(pos, 1, CallPut::Call, s0, upper)?,
            LegSpec::new(pos, 1, CallPut::Put, s0, lower)?,
        ],
        StructureKind::Vertical => {
            let wing = match option_type {
                CallPut::Call => upper,
                CallPut::Put => lower,
            };
            match direction {
                TradeDirection::Long => vec![
                    LegSpec::new(LegPosition::Long, 1, option_type, s0, LegStrikeSpec::Atm)?,
                    LegSpec::new(LegPosition::Short, 1, option_type, s0, wing)?,
                ],
                TradeDirection::Short => vec![
                    LegSpec::new(LegPosition::Long, 1, option_type, s0, wing)?,
                    LegSpec::new(LegPosition::Short, 1, option_type, s0, LegStrikeSpec::Atm)?,
                ],
            }
        }
        StructureKind::Butterfly => vec![
            LegSpec::new(pos, 1, option_type, s0, lower)?,
            LegSpec::new(opp, 2, option_type, s0, LegStrikeSpec::Atm)?,
            LegSpec::new(pos, 1, option_type, s0, upper)?,
        ],
        StructureKind::IronButterfly => vec![
            LegSpec::new(pos, 1, CallPut::Call, s0, LegStrikeSpec::Atm)?,
            LegSpec::new(pos, 1, CallPut::Put, s0, LegStrikeSpec::Atm)?,
            LegSpec::new(opp, 1, CallPut::Call, s0, upper)?,
            LegSpec::new(opp, 1, CallPut::Put, s0, lower)?,
        ],
        StructureKind::Calendar => {
            let s1 = require_s1()?;
            vec![
                LegSpec::new(opp, 1, option_type, s0, LegStrikeSpec::Atm)?,
                LegSpec::new(pos, 1, option_type, s1, LegStrikeSpec::Atm)?,
            ]
        }
        StructureKind::CalendarStraddle => {
            let s1 = require_s1()?;
            vec![
                LegSpec::new(opp, 1, CallPut::Call, s0, LegStrikeSpec::Atm)?,
                LegSpec::new(opp, 1, CallPut::Put, s0, LegStrikeSpec::Atm)?,
                LegSpec::new(pos, 1, CallPut::Call, s1, LegStrikeSpec::Atm)?,
                LegSpec::new(pos, 1, CallPut::Put, s1, LegStrikeSpec::Atm)?,
            ]
        }
        StructureKind::Condor => {
            let bw = body_width.ok_or_else(|| {
                format!("4-strike vehicle '{id}' requires an explicit body_width")
            })?;
            vec![
                LegSpec::new(
                    pos,
                    1,
                    option_type,
                    s0,
                    LegStrikeSpec::OuterOffset {
                        side: WingSide::Lower,
                        width: wing_width,
                    },
                )?,
                LegSpec::new(
                    opp,
                    1,
                    option_type,
                    s0,
                    LegStrikeSpec::Offset {
                        side: WingSide::Lower,
                        width: bw,
                    },
                )?,
                LegSpec::new(
                    opp,
                    1,
                    option_type,
                    s0,
                    LegStrikeSpec::Offset {
                        side: WingSide::Upper,
                        width: bw,
                    },
                )?,
                LegSpec::new(
                    pos,
                    1,
                    option_type,
                    s0,
                    LegStrikeSpec::OuterOffset {
                        side: WingSide::Upper,
                        width: wing_width,
                    },
                )?,
            ]
        }
        StructureKind::IronCondor => {
            let bw = body_width.ok_or_else(|| {
                format!("4-strike vehicle '{id}' requires an explicit body_width")
            })?;
            vec![
                LegSpec::new(
                    opp,
                    1,
                    CallPut::Put,
                    s0,
                    LegStrikeSpec::OuterOffset {
                        side: WingSide::Lower,
                        width: wing_width,
                    },
                )?,
                LegSpec::new(
                    pos,
                    1,
                    CallPut::Put,
                    s0,
                    LegStrikeSpec::Offset {
                        side: WingSide::Lower,
                        width: bw,
                    },
                )?,
                LegSpec::new(
                    pos,
                    1,
                    CallPut::Call,
                    s0,
                    LegStrikeSpec::Offset {
                        side: WingSide::Upper,
                        width: bw,
                    },
                )?,
                LegSpec::new(
                    opp,
                    1,
                    CallPut::Call,
                    s0,
                    LegStrikeSpec::OuterOffset {
                        side: WingSide::Upper,
                        width: wing_width,
                    },
                )?,
            ]
        }
    };
    Ok(legs)
}

/// Pure builder resolving named expiry slots once per event and translating a
/// declarative [`VehicleSpec`] into a validated [`StructuredTrade`].
pub struct VehicleBuilder;

impl VehicleBuilder {
    /// Resolve every slot in `schedule` once against `ctx` in dependency order.
    pub fn resolve_expiries(
        ctx: &StrategyContext<'_>,
        schedule: &ExpirySchedule,
    ) -> Result<ResolvedExpiries, SelectionError> {
        let order = schedule
            .topological_order()
            .map_err(SelectionError::UnsupportedStrategy)?;

        let spot_f64 = ctx.spot.to_f64();
        if !spot_f64.is_finite() || spot_f64 <= 0.0 {
            return Err(SelectionError::NoStrikes);
        }

        let entry_date = ctx.entry_time.date_naive();
        let mut expirations = ctx.surface.expirations();
        expirations.sort();

        let mut resolved_map: BTreeMap<String, Result<ResolvedSlot, SlotResolutionError>> =
            BTreeMap::new();

        for slot_name in order {
            let Some(rule) = schedule.get(&slot_name) else {
                resolved_map.insert(
                    slot_name.clone(),
                    Err(SlotResolutionError::UnknownSlot(slot_name)),
                );
                continue;
            };

            let min_after = match rule.after.as_deref() {
                None => None,
                Some(dep) => match resolved_map.get(dep) {
                    Some(Ok(prev)) => Some(prev.expiration),
                    _ => {
                        resolved_map.insert(
                            slot_name.clone(),
                            Err(SlotResolutionError::DependencyFailed {
                                slot: slot_name,
                                dependency: dep.to_string(),
                            }),
                        );
                        continue;
                    }
                },
            };

            let min_exit_exp = rule.min_expiration_for_exit(ctx.exit_time);
            let expiration = expirations.iter().copied().find(|&exp| {
                let dte_entry = (exp - entry_date).num_days() as i32;
                dte_entry >= rule.min_entry_dte
                    && dte_entry <= rule.max_entry_dte
                    && exp >= min_exit_exp
                    && min_after.is_none_or(|prev| exp > prev)
            });

            let outcome = match expiration {
                None => Err(SlotResolutionError::NoExpirations),
                Some(exp) => {
                    let strikes = valid_strikes_at_expiry(ctx.surface, exp);
                    if strikes.is_empty() {
                        Err(SlotResolutionError::NoStrikes)
                    } else {
                        match find_closest_strike(&strikes, spot_f64) {
                            Ok(center) => Ok(ResolvedSlot {
                                expiration: exp,
                                strikes,
                                center,
                            }),
                            Err(_) => Err(SlotResolutionError::NoStrikes),
                        }
                    }
                }
            };
            resolved_map.insert(slot_name, outcome);
        }

        Ok(ResolvedExpiries {
            slots: resolved_map,
        })
    }

    /// Resolve `ctx.expiries` once and build `spec`.
    pub fn build_trade(
        spec: &VehicleSpec,
        ctx: &StrategyContext<'_>,
        selector: &dyn StrikeSelector,
    ) -> Result<StructuredTrade, SelectionError> {
        let resolved = Self::resolve_expiries(ctx, &ctx.expiries)?;
        Self::build_trade_with_expiries(spec, ctx, selector, &resolved)
    }

    /// Build a [`StructuredTrade`] from pre-resolved per-event expiry slots.
    pub fn build_trade_with_expiries(
        spec: &VehicleSpec,
        ctx: &StrategyContext<'_>,
        selector: &dyn StrikeSelector,
        resolved: &ResolvedExpiries,
    ) -> Result<StructuredTrade, SelectionError> {
        spec.wing_width
            .validate()
            .map_err(SelectionError::UnsupportedStrategy)?;
        if let Some(bw) = spec.body_width {
            bw.validate().map_err(SelectionError::UnsupportedStrategy)?;
        }

        if selector.is_delta_selector() && spec.kind != StructureKind::Calendar {
            return Err(SelectionError::UnsupportedStrategy(format!(
                "delta strike selection is only supported for calendar vehicles, not '{}'",
                spec.id
            )));
        }

        if spec.legs.is_empty() {
            return Err(SelectionError::UnsupportedStrategy(format!(
                "vehicle '{}' defines no legs",
                spec.id
            )));
        }

        let spot_f64 = ctx.spot.to_f64();
        if !spot_f64.is_finite() || spot_f64 <= 0.0 {
            return Err(SelectionError::NoStrikes);
        }

        if spec.kind.is_four_strike() {
            return build_four_strike_trade(spec, ctx, resolved);
        }
        if spec.body_width.is_some() {
            return Err(SelectionError::UnsupportedStrategy(format!(
                "vehicle '{}' is not a 4-strike structure and does not accept body_width",
                spec.id
            )));
        }

        if spec.kind == StructureKind::Calendar {
            return build_calendar_trade(spec, ctx, selector, resolved);
        }

        let symbol = ctx.surface.underlying().to_string();
        let mut delta_surface: Option<DeltaVolSurface> = None;
        let mut built_legs: Vec<(OptionLeg, LegPosition)> = Vec::new();
        let mut lower_wing: Option<Strike> = None;
        let mut upper_wing: Option<Strike> = None;
        let mut primary_center: Option<Strike> = None;

        for leg_spec in &spec.legs {
            leg_spec
                .validate()
                .map_err(SelectionError::UnsupportedStrategy)?;
            let slot = resolved.get(&leg_spec.expiry)?;
            primary_center.get_or_insert(slot.center);

            let strike = match leg_spec.strike {
                LegStrikeSpec::Atm => slot.center,
                LegStrikeSpec::OuterOffset { .. } => {
                    return Err(SelectionError::UnsupportedStrategy(format!(
                        "OuterOffset strike rule is only valid for 4-strike vehicles, not '{}'",
                        spec.id
                    )));
                }
                LegStrikeSpec::Offset { side, width } => {
                    let is_upper = matches!(side, WingSide::Upper);
                    let target_f64 = match width {
                        WingWidthSpec::TargetDelta(target_delta) => {
                            let ds = delta_surface.get_or_insert_with(|| {
                                DeltaVolSurface::from_iv_surface(
                                    ctx.surface,
                                    DEFAULT_RISK_FREE_RATE,
                                )
                            });
                            resolve_target_delta_strike(
                                target_delta,
                                slot.expiration,
                                ctx.surface,
                                ds,
                                is_upper,
                            )?
                        }
                        other => resolve_offset_target(other, ctx.spot, slot.center, is_upper)?,
                    };
                    let resolved_strike = find_closest_strike(&slot.strikes, target_f64)?;
                    if (is_upper && resolved_strike <= slot.center)
                        || (!is_upper && resolved_strike >= slot.center)
                    {
                        return Err(wing_crossed_error(
                            width,
                            is_upper,
                            resolved_strike,
                            slot.center,
                        ));
                    }
                    if is_upper {
                        upper_wing = Some(resolved_strike);
                    } else {
                        lower_wing = Some(resolved_strike);
                    }
                    resolved_strike
                }
            };

            for _ in 0..leg_spec.qty {
                built_legs.push((
                    OptionLeg::new(symbol.clone(), strike, slot.expiration, leg_spec.right),
                    leg_spec.side,
                ));
            }
        }

        let (wing_width_abs, is_asymmetric_wings) = match spec.kind {
            StructureKind::Vertical => match (primary_center, lower_wing, upper_wing) {
                (Some(center), Some(wing), None) | (Some(center), None, Some(wing)) => {
                    (Some((center.value() - wing.value()).abs()), false)
                }
                _ => (None, false),
            },
            StructureKind::Strangle | StructureKind::Butterfly | StructureKind::IronButterfly => {
                match (lower_wing, primary_center, upper_wing) {
                    (Some(lower), Some(center), Some(upper)) => {
                        let (w, asym) = wing_geometry(lower, center, upper);
                        (Some(w), asym)
                    }
                    _ => (None, false),
                }
            }
            StructureKind::Straddle
            | StructureKind::Calendar
            | StructureKind::CalendarStraddle
            | StructureKind::Condor
            | StructureKind::IronCondor => (None, false),
        };

        StructuredTrade::new(
            &spec.id,
            spec.kind,
            spec.direction,
            spec.option_type,
            built_legs,
            wing_width_abs,
            is_asymmetric_wings,
        )
        .map_err(Into::into)
    }
}

struct FourStrikeStrikes {
    lower_wing: Strike,
    lower_body: Strike,
    upper_body: Strike,
    upper_wing: Strike,
}

/// Single localized strike-offset resolver for 4-strike `Condor` and `IronCondor` vehicles.
///
/// Convention:
/// - `Absolute` / `PctOfSpot`: inner strikes offset from `slot.center` by `body_width`,
///   outer strikes offset incrementally from the snapped inner strikes by `wing_width`.
/// - `TargetDelta`: direct delta targets for inner (`body_width`) and outer (`wing_width`)
///   strikes, requiring `inner_delta > outer_delta` when both use `TargetDelta`.
/// - Strict ordering `lower_wing < lower_body < slot.center < upper_body < upper_wing`.
fn resolve_four_strike_strikes(
    id: &str,
    slot: &ResolvedSlot,
    spot: &SpotPrice,
    surface: &IVSurface,
    body_width: WingWidthSpec,
    wing_width: WingWidthSpec,
) -> Result<FourStrikeStrikes, SelectionError> {
    validate_four_strike_widths(id, body_width, wing_width)
        .map_err(SelectionError::UnsupportedStrategy)?;

    let mut delta_surface: Option<DeltaVolSurface> = None;
    let resolve_leg_target = |spec: WingWidthSpec,
                              anchor: Strike,
                              is_upper: bool,
                              delta_surface: &mut Option<DeltaVolSurface>|
     -> Result<f64, SelectionError> {
        match spec {
            WingWidthSpec::TargetDelta(target_delta) => {
                let ds = delta_surface.get_or_insert_with(|| {
                    DeltaVolSurface::from_iv_surface(surface, DEFAULT_RISK_FREE_RATE)
                });
                resolve_target_delta_strike(target_delta, slot.expiration, surface, ds, is_upper)
            }
            other => resolve_offset_target(other, spot, anchor, is_upper),
        }
    };

    let lower_body_target = resolve_leg_target(body_width, slot.center, false, &mut delta_surface)?;
    let lower_body = find_closest_strike(&slot.strikes, lower_body_target)?;
    if lower_body >= slot.center {
        return Err(wing_crossed_error(
            body_width,
            false,
            lower_body,
            slot.center,
        ));
    }

    let upper_body_target = resolve_leg_target(body_width, slot.center, true, &mut delta_surface)?;
    let upper_body = find_closest_strike(&slot.strikes, upper_body_target)?;
    if upper_body <= slot.center {
        return Err(wing_crossed_error(
            body_width,
            true,
            upper_body,
            slot.center,
        ));
    }

    let lower_wing_target = resolve_leg_target(wing_width, lower_body, false, &mut delta_surface)?;
    let lower_wing = find_closest_strike(&slot.strikes, lower_wing_target)?;
    if lower_wing >= lower_body {
        return Err(SelectionError::SpreadCreation(
            ValidationError::InvalidStrikeOrder(format!(
                "Resolved lower outer wing collapsed/crossed onto lower body strike (vehicle='{id}', wing={}, body={})",
                lower_wing.value(),
                lower_body.value()
            )),
        ));
    }

    let upper_wing_target = resolve_leg_target(wing_width, upper_body, true, &mut delta_surface)?;
    let upper_wing = find_closest_strike(&slot.strikes, upper_wing_target)?;
    if upper_wing <= upper_body {
        return Err(SelectionError::SpreadCreation(
            ValidationError::InvalidStrikeOrder(format!(
                "Resolved upper outer wing collapsed/crossed onto upper body strike (vehicle='{id}', wing={}, body={})",
                upper_wing.value(),
                upper_body.value()
            )),
        ));
    }

    Ok(FourStrikeStrikes {
        lower_wing,
        lower_body,
        upper_body,
        upper_wing,
    })
}

fn build_four_strike_trade(
    spec: &VehicleSpec,
    ctx: &StrategyContext<'_>,
    resolved: &ResolvedExpiries,
) -> Result<StructuredTrade, SelectionError> {
    let body_width = spec.body_width.ok_or_else(|| {
        SelectionError::UnsupportedStrategy(format!(
            "4-strike vehicle '{}' requires an explicit body_width (no implicit multiplier)",
            spec.id
        ))
    })?;
    if spec.legs.len() != 4 {
        return Err(SelectionError::UnsupportedStrategy(format!(
            "4-strike vehicle '{}' requires exactly 4 legs, got {}",
            spec.id,
            spec.legs.len()
        )));
    }
    let expiry_slot = spec.legs[0].expiry.as_str();
    for leg_spec in &spec.legs {
        leg_spec
            .validate()
            .map_err(SelectionError::UnsupportedStrategy)?;
        if leg_spec.expiry != expiry_slot {
            return Err(SelectionError::UnsupportedStrategy(format!(
                "4-strike vehicle '{}' legs must share a single expiry slot",
                spec.id
            )));
        }
    }
    let slot = resolved.get(expiry_slot)?;
    let strikes = resolve_four_strike_strikes(
        &spec.id,
        slot,
        ctx.spot,
        ctx.surface,
        body_width,
        spec.wing_width,
    )?;

    let symbol = ctx.surface.underlying().to_string();
    let mut built_legs = Vec::with_capacity(4);
    for leg_spec in &spec.legs {
        let strike = match leg_spec.strike {
            LegStrikeSpec::OuterOffset {
                side: WingSide::Lower,
                ..
            } => strikes.lower_wing,
            LegStrikeSpec::Offset {
                side: WingSide::Lower,
                ..
            } => strikes.lower_body,
            LegStrikeSpec::Offset {
                side: WingSide::Upper,
                ..
            } => strikes.upper_body,
            LegStrikeSpec::OuterOffset {
                side: WingSide::Upper,
                ..
            } => strikes.upper_wing,
            LegStrikeSpec::Atm => {
                return Err(SelectionError::UnsupportedStrategy(format!(
                    "4-strike vehicle '{}' cannot use Atm leg strike spec",
                    spec.id
                )));
            }
        };
        for _ in 0..leg_spec.qty {
            built_legs.push((
                OptionLeg::new(symbol.clone(), strike, slot.expiration, leg_spec.right),
                leg_spec.side,
            ));
        }
    }

    let lower_width = strikes.lower_body.value() - strikes.lower_wing.value();
    let upper_width = strikes.upper_wing.value() - strikes.upper_body.value();
    let wing_width_abs = Some(lower_width.max(upper_width));
    let is_asymmetric_wings = lower_width != upper_width;

    StructuredTrade::new(
        &spec.id,
        spec.kind,
        spec.direction,
        spec.option_type,
        built_legs,
        wing_width_abs,
        is_asymmetric_wings,
    )
    .map_err(Into::into)
}

fn build_calendar_trade(
    spec: &VehicleSpec,
    ctx: &StrategyContext<'_>,
    selector: &dyn StrikeSelector,
    resolved: &ResolvedExpiries,
) -> Result<StructuredTrade, SelectionError> {
    if spec.legs.len() != 2 {
        return Err(SelectionError::UnsupportedStrategy(format!(
            "calendar vehicle '{}' requires exactly 2 legs, got {}",
            spec.id,
            spec.legs.len()
        )));
    }
    let first_exp = resolved.get(&spec.legs[0].expiry)?.expiration;
    let second_exp = resolved.get(&spec.legs[1].expiry)?.expiration;
    let (near_exp, far_exp) = match first_exp.cmp(&second_exp) {
        std::cmp::Ordering::Less => (first_exp, second_exp),
        std::cmp::Ordering::Greater => (second_exp, first_exp),
        std::cmp::Ordering::Equal => return Err(SelectionError::NoExpirations),
    };
    selector.select_calendar_spread_for_expiries(
        &spec.id,
        spec.direction,
        ctx.spot,
        ctx.surface,
        spec.option_type,
        near_exp,
        far_exp,
    )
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

fn valid_strikes_at_expiry(surface: &IVSurface, expiration: NaiveDate) -> Vec<Strike> {
    let mut unique_strikes = BTreeSet::new();
    for pt in surface.points() {
        if pt.expiration == expiration && pt.iv.is_finite() && pt.iv > 0.0 {
            if let Ok(s) = Strike::new(pt.strike) {
                unique_strikes.insert(s);
            }
        }
    }
    unique_strikes.into_iter().collect()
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
            let center_f64 = center.to_f64().ok_or(SelectionError::NoStrikes)?;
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
    let opt_delta =
        OptionDelta::from_magnitude(target_delta, is_upper).ok_or(SelectionError::NoIVSurface)?;
    let call_delta_for_iv = opt_delta.as_call_delta();
    if !slice_covers_delta(slice, call_delta_for_iv) {
        return Err(SelectionError::NoIVSurface);
    }
    let iv = slice
        .get_iv(call_delta_for_iv)
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or(SelectionError::NoIVSurface)?;
    delta_to_strike_with_iv(opt_delta, iv, surface_spot, tte, DEFAULT_RISK_FREE_RATE)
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
    (
        cs_domain::payoff::wider_wing_width(lower, center, upper),
        upper_dist != lower_dist,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::ATMStrategy;
    use cs_analytics::IVPoint;
    use cs_domain::entities::EarningsEvent;
    use cs_domain::strike_selection::{ExpirationCriteria, ExpiryRule, TradeSelectionCriteria};
    use cs_domain::trade::CompositeTrade;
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

    fn body_for(id: &str, body: WingWidthSpec) -> Option<WingWidthSpec> {
        matches!(
            id,
            "condor-call-long"
                | "condor-call-short"
                | "condor-put-long"
                | "condor-put-short"
                | "iron-condor-short"
                | "iron-condor-long"
        )
        .then_some(body)
    }

    #[test]
    fn vehicle_table_keeps_its_26_ids_in_order_and_round_trips_through_parse() {
        let expected = [
            (
                "straddle-long",
                StructureKind::Straddle,
                TradeDirection::Long,
                CallPut::Call,
            ),
            (
                "straddle-short",
                StructureKind::Straddle,
                TradeDirection::Short,
                CallPut::Call,
            ),
            (
                "strangle-long",
                StructureKind::Strangle,
                TradeDirection::Long,
                CallPut::Call,
            ),
            (
                "strangle-short",
                StructureKind::Strangle,
                TradeDirection::Short,
                CallPut::Call,
            ),
            (
                "butterfly-call-long",
                StructureKind::Butterfly,
                TradeDirection::Long,
                CallPut::Call,
            ),
            (
                "butterfly-call-short",
                StructureKind::Butterfly,
                TradeDirection::Short,
                CallPut::Call,
            ),
            (
                "butterfly-put-long",
                StructureKind::Butterfly,
                TradeDirection::Long,
                CallPut::Put,
            ),
            (
                "butterfly-put-short",
                StructureKind::Butterfly,
                TradeDirection::Short,
                CallPut::Put,
            ),
            (
                "iron-butterfly-short",
                StructureKind::IronButterfly,
                TradeDirection::Short,
                CallPut::Call,
            ),
            (
                "iron-butterfly-long",
                StructureKind::IronButterfly,
                TradeDirection::Long,
                CallPut::Call,
            ),
            (
                "condor-call-long",
                StructureKind::Condor,
                TradeDirection::Long,
                CallPut::Call,
            ),
            (
                "condor-call-short",
                StructureKind::Condor,
                TradeDirection::Short,
                CallPut::Call,
            ),
            (
                "condor-put-long",
                StructureKind::Condor,
                TradeDirection::Long,
                CallPut::Put,
            ),
            (
                "condor-put-short",
                StructureKind::Condor,
                TradeDirection::Short,
                CallPut::Put,
            ),
            (
                "iron-condor-short",
                StructureKind::IronCondor,
                TradeDirection::Short,
                CallPut::Call,
            ),
            (
                "iron-condor-long",
                StructureKind::IronCondor,
                TradeDirection::Long,
                CallPut::Call,
            ),
            (
                "vertical-call-long",
                StructureKind::Vertical,
                TradeDirection::Long,
                CallPut::Call,
            ),
            (
                "vertical-call-short",
                StructureKind::Vertical,
                TradeDirection::Short,
                CallPut::Call,
            ),
            (
                "vertical-put-long",
                StructureKind::Vertical,
                TradeDirection::Long,
                CallPut::Put,
            ),
            (
                "vertical-put-short",
                StructureKind::Vertical,
                TradeDirection::Short,
                CallPut::Put,
            ),
            (
                "calendar-call",
                StructureKind::Calendar,
                TradeDirection::Long,
                CallPut::Call,
            ),
            (
                "calendar-call-short",
                StructureKind::Calendar,
                TradeDirection::Short,
                CallPut::Call,
            ),
            (
                "calendar-put",
                StructureKind::Calendar,
                TradeDirection::Long,
                CallPut::Put,
            ),
            (
                "calendar-put-short",
                StructureKind::Calendar,
                TradeDirection::Short,
                CallPut::Put,
            ),
            (
                "calendar-straddle",
                StructureKind::CalendarStraddle,
                TradeDirection::Long,
                CallPut::Call,
            ),
            (
                "calendar-straddle-short",
                StructureKind::CalendarStraddle,
                TradeDirection::Short,
                CallPut::Call,
            ),
        ];
        assert_eq!(CANONICAL_VEHICLE_IDS, expected.map(|row| row.0));

        let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
        for (id, kind, direction, option_type) in expected {
            let spec = VehicleSpec::parse(id, wing, body_for(id, wing)).unwrap();
            assert_eq!(
                (
                    spec.id.as_str(),
                    spec.kind,
                    spec.direction,
                    spec.option_type
                ),
                (id, kind, direction, option_type)
            );
        }
    }

    #[test]
    fn vehicle_spec_parse_covers_all_canonical_ids_and_rejects_invalid() {
        let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
        let body = WingWidthSpec::pct_of_spot(0.05).unwrap();
        for &id in CANONICAL_VEHICLE_IDS {
            let parsed = VehicleSpec::parse(id, wing, body_for(id, body))
                .unwrap_or_else(|e| panic!("failed to parse {id}: {e}"));
            assert_eq!(parsed.id, id);
            assert!(!parsed.legs.is_empty());
        }
        assert!(VehicleSpec::parse("not-a-vehicle", wing, None).is_err());
        assert!(
            VehicleSpec::parse("butterfly-call-long", WingWidthSpec::PctOfSpot(0.0), None).is_err()
        );
        assert!(
            VehicleSpec::parse("strangle-long", WingWidthSpec::TargetDelta(0.5), None).is_err()
        );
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
            None,
        )
        .unwrap();
        let t50 = VehicleBuilder::build_trade(&ib_pct, &ctx_50, &selector).unwrap();
        let t2000 = VehicleBuilder::build_trade(&ib_pct, &ctx_2000, &selector).unwrap();
        assert_eq!(t50.center_strike().unwrap().value(), Decimal::from(50));
        assert!(t50.lower_strike().unwrap().value() < Decimal::from(50));
        assert!(t50.upper_strike().unwrap().value() > Decimal::from(50));
        let pct_w50: f64 = f64::try_from(t50.wing_width_abs.unwrap()).unwrap() / 50.0;
        let pct_w2000: f64 = f64::try_from(t2000.wing_width_abs.unwrap()).unwrap() / 2000.0;
        assert!((pct_w50 - 0.05).abs() <= 0.02);
        assert!((pct_w2000 - 0.05).abs() <= 0.01);

        let bfly_delta = VehicleSpec::parse(
            "butterfly-call-long",
            WingWidthSpec::target_delta(0.25).unwrap(),
            None,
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
                VehicleSpec::parse(id, WingWidthSpec::pct_of_spot(0.01).unwrap(), None).unwrap();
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
            let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
            let spec = VehicleSpec::parse(id, wing, body_for(id, wing)).unwrap();
            let trade = VehicleBuilder::build_trade(&spec, &ctx, &selector)
                .unwrap_or_else(|e| panic!("{id} failed unexpectedly: {e}"));
            assert!(
                trade.front_expiry().unwrap() >= valid_front,
                "{id} selected {} < {valid_front}",
                trade.front_expiry().unwrap()
            );
        }

        let only_soon = make_surface(entry, 100.0, &[too_soon], &strikes, 0.35);
        let ctx_fail = StrategyContext::new(&event, entry, exit, &spot, &only_soon, &criteria);
        for &id in CANONICAL_VEHICLE_IDS {
            let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
            let spec = VehicleSpec::parse(id, wing, body_for(id, wing)).unwrap();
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

        let leg_sig = |t: &StructuredTrade| -> Vec<(Decimal, NaiveDate, CallPut, LegPosition)> {
            let mut v: Vec<_> = t
                .legs
                .iter()
                .map(|(l, p)| (l.strike.value(), l.expiration, l.option_type, *p))
                .collect();
            v.sort_by_key(|&(k, exp, opt, pos)| {
                (
                    exp,
                    k,
                    matches!(opt, CallPut::Put),
                    matches!(pos, LegPosition::Short),
                )
            });
            v
        };

        let build = |id: &str| {
            let spec = VehicleSpec::parse(id, abs5, None).unwrap();
            VehicleBuilder::build_trade(&spec, &ctx, &selector).unwrap()
        };

        assert_eq!(
            leg_sig(&build("vertical-call-long")),
            vec![
                (Decimal::from(100), front, CallPut::Call, LegPosition::Long),
                (Decimal::from(105), front, CallPut::Call, LegPosition::Short),
            ]
        );
        assert_eq!(
            leg_sig(&build("vertical-call-short")),
            vec![
                (Decimal::from(100), front, CallPut::Call, LegPosition::Short),
                (Decimal::from(105), front, CallPut::Call, LegPosition::Long),
            ]
        );
        assert_eq!(
            leg_sig(&build("vertical-put-long")),
            vec![
                (Decimal::from(95), front, CallPut::Put, LegPosition::Short),
                (Decimal::from(100), front, CallPut::Put, LegPosition::Long),
            ]
        );
        assert_eq!(
            leg_sig(&build("vertical-put-short")),
            vec![
                (Decimal::from(95), front, CallPut::Put, LegPosition::Long),
                (Decimal::from(100), front, CallPut::Put, LegPosition::Short),
            ]
        );

        assert_eq!(
            leg_sig(&build("calendar-call-short")),
            vec![
                (Decimal::from(100), front, CallPut::Call, LegPosition::Long),
                (Decimal::from(100), back, CallPut::Call, LegPosition::Short),
            ]
        );
        assert_eq!(
            leg_sig(&build("calendar-put-short")),
            vec![
                (Decimal::from(100), front, CallPut::Put, LegPosition::Long),
                (Decimal::from(100), back, CallPut::Put, LegPosition::Short),
            ]
        );
        assert_eq!(
            leg_sig(&build("calendar-straddle-short")),
            vec![
                (Decimal::from(100), front, CallPut::Call, LegPosition::Long),
                (Decimal::from(100), front, CallPut::Put, LegPosition::Long),
                (Decimal::from(100), back, CallPut::Call, LegPosition::Short),
                (Decimal::from(100), back, CallPut::Put, LegPosition::Short),
            ]
        );

        assert_eq!(
            leg_sig(&build("butterfly-call-short")),
            vec![
                (Decimal::from(95), front, CallPut::Call, LegPosition::Short),
                (Decimal::from(100), front, CallPut::Call, LegPosition::Long),
                (Decimal::from(100), front, CallPut::Call, LegPosition::Long),
                (Decimal::from(105), front, CallPut::Call, LegPosition::Short),
            ]
        );
        assert_eq!(
            leg_sig(&build("butterfly-put-short")),
            vec![
                (Decimal::from(95), front, CallPut::Put, LegPosition::Short),
                (Decimal::from(100), front, CallPut::Put, LegPosition::Long),
                (Decimal::from(100), front, CallPut::Put, LegPosition::Long),
                (Decimal::from(105), front, CallPut::Put, LegPosition::Short),
            ]
        );

        assert_eq!(
            leg_sig(&build("iron-butterfly-long")),
            vec![
                (Decimal::from(95), front, CallPut::Put, LegPosition::Short),
                (Decimal::from(100), front, CallPut::Call, LegPosition::Long),
                (Decimal::from(100), front, CallPut::Put, LegPosition::Long),
                (Decimal::from(105), front, CallPut::Call, LegPosition::Short),
            ]
        );

        assert_eq!(
            leg_sig(&build("strangle-short")),
            vec![
                (Decimal::from(95), front, CallPut::Put, LegPosition::Short),
                (Decimal::from(105), front, CallPut::Call, LegPosition::Short),
            ]
        );
    }

    #[test]
    fn target_delta_crossing_sparse_smile_and_surface_spot_consistency() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 2, 12).and_hms_opt(15, 30, 0).unwrap().and_utc();
        let front = ymd(2025, 6, 20);
        let event = dummy_event();
        let selector = ATMStrategy::new(TradeSelectionCriteria::default());
        let criteria = ExpirationCriteria::new(1, 200, 14, 300);

        let strikes: Vec<f64> = (40..=180).step_by(5).map(|x| x as f64).collect();
        let high_iv_surface = make_surface(entry, 100.0, &[front], &strikes, 1.20);
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let ctx_high_iv =
            StrategyContext::new(&event, entry, exit, &spot, &high_iv_surface, &criteria);
        let spec_45d = VehicleSpec::parse(
            "butterfly-call-long",
            WingWidthSpec::target_delta(0.45).unwrap(),
            None,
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

        let sparse_surface = make_surface(entry, 100.0, &[front], &[99.0, 100.0, 101.0], 0.35);
        let ctx_sparse =
            StrategyContext::new(&event, entry, exit, &spot, &sparse_surface, &criteria);
        let spec_25d = VehicleSpec::parse(
            "strangle-long",
            WingWidthSpec::target_delta(0.25).unwrap(),
            None,
        )
        .unwrap();
        assert!(matches!(
            VehicleBuilder::build_trade(&spec_25d, &ctx_sparse, &selector),
            Err(SelectionError::NoIVSurface)
        ));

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
                VehicleSpec::parse(id, WingWidthSpec::absolute(Decimal::from(5)).unwrap(), None)
                    .unwrap();
            assert!(
                matches!(
                    VehicleBuilder::build_trade(&spec, &ctx_tight, &selector),
                    Err(SelectionError::NoExpirations)
                ),
                "{id} should reject expiry exceeding max_entry_dte"
            );
        }

        let criteria = ExpirationCriteria::new(1, 45, 14, 90);
        let ctx = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria);
        let too_wide_abs = VehicleSpec::parse(
            "strangle-long",
            WingWidthSpec::absolute(Decimal::from(100)).unwrap(),
            None,
        )
        .unwrap();
        assert!(matches!(
            VehicleBuilder::build_trade(&too_wide_abs, &ctx, &selector),
            Err(SelectionError::SpreadCreation(ValidationError::InvalidStrike(d))) if d == Decimal::ZERO
        ));
        let wide_gap_surface = make_surface(entry, 100.0, &[front], &[50.0, 160.0], 0.35);
        let ctx_gap =
            StrategyContext::new(&event, entry, exit, &spot, &wide_gap_surface, &criteria);
        let too_wide_pct = VehicleSpec::parse(
            "strangle-long",
            WingWidthSpec::pct_of_spot(0.6).unwrap(),
            None,
        )
        .unwrap();
        assert!(matches!(
            VehicleBuilder::build_trade(&too_wide_pct, &ctx_gap, &selector),
            Err(SelectionError::NoStrikes)
        ));

        for bad_spot in [Decimal::ZERO, Decimal::from(-10)] {
            let zero_spot = SpotPrice::new(bad_spot, entry);
            let ctx_bad =
                StrategyContext::new(&event, entry, exit, &zero_spot, &surface, &criteria);
            for id in ["straddle-long", "calendar-call", "calendar-straddle"] {
                let spec = VehicleSpec::parse(id, WingWidthSpec::pct_of_spot(0.05).unwrap(), None)
                    .unwrap();
                assert!(
                    matches!(
                        VehicleBuilder::build_trade(&spec, &ctx_bad, &selector),
                        Err(SelectionError::NoStrikes)
                    ),
                    "{id} should reject non-positive spot {bad_spot}"
                );
            }
        }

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
            None,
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
            None,
        )
        .unwrap();
        let composed = ComposedStrategy::new(signal, vehicle);
        assert_eq!(composed.name(), "butterfly-put-short");
        assert_eq!(composed.signal().name, "organic");
        assert_eq!(composed.vehicle().id, "butterfly-put-short");
        assert_eq!(composed.min_iv_ratio(), None);
    }

    #[test]
    fn long_straddle_honors_expiry_rule_min_and_max_dte_bounds() {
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
        let selector = ATMStrategy::default();
        let signal = SignalSpec::new(
            "straddle",
            TimingStrategy::for_straddle(cs_domain::TimingConfig::default(), 5, 1),
            RuleEvaluator::new(cs_domain::RulesConfig::default()),
        );
        let wing = WingWidthSpec::absolute(Decimal::from(10)).unwrap();

        let sched_ok = ExpirySchedule::single("main", ExpiryRule::new(7, 30, 0));
        let ctx_ok = StrategyContext::with_expiries(
            &event,
            entry,
            exit,
            &spot,
            &surface,
            &criteria,
            sched_ok.clone(),
        );
        let strat_ok = ComposedStrategy::new(
            signal.clone(),
            VehicleSpec::parse_for_schedule("straddle-long", wing, None, &sched_ok).unwrap(),
        );
        let trade = strat_ok.select_trade(&ctx_ok, &selector).unwrap();
        assert_eq!(trade.front_expiry(), Some(ymd(2025, 1, 24)));

        let sched_too_far = ExpirySchedule::single("main", ExpiryRule::new(20, 30, 0));
        let ctx_too_far = StrategyContext::with_expiries(
            &event,
            entry,
            exit,
            &spot,
            &surface,
            &criteria,
            sched_too_far.clone(),
        );
        let strat_too_far = ComposedStrategy::new(
            signal,
            VehicleSpec::parse_for_schedule("straddle-long", wing, None, &sched_too_far).unwrap(),
        );
        assert!(matches!(
            strat_too_far.select_trade(&ctx_too_far, &selector),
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
            let spec = VehicleSpec::parse(id, wing, None).unwrap();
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
            let spec = VehicleSpec::parse(id, wing, None).unwrap();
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
            None,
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

    #[test]
    fn single_expiry_vehicles_share_expiry_on_4_and_11_day_chain() {
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 1, 29).and_hms_opt(15, 30, 0).unwrap().and_utc();
        let exp_4d = ymd(2025, 1, 31);
        let exp_11d = ymd(2025, 2, 7);
        let exp_32d = ymd(2025, 2, 28);
        let strikes: Vec<f64> = (85..=115).step_by(5).map(|x| x as f64).collect();
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let event = dummy_event();
        let selector = ATMStrategy::new(TradeSelectionCriteria::default());
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        let wing = WingWidthSpec::absolute(Decimal::from(5)).unwrap();

        // 1-slot custom-named schedule: all 14 single-expiry vehicles pick exp_11d and same center;
        // multi-expiry vehicles are rejected at parse time.
        let one_slot = ExpirySchedule::single("single", ExpiryRule::new(7, 45, 0));
        let surf_two = make_surface(entry, 100.0, &[exp_4d, exp_11d], &strikes, 0.40);
        let ctx_one = StrategyContext::with_expiries(
            &event,
            entry,
            exit,
            &spot,
            &surf_two,
            &criteria,
            one_slot.clone(),
        );
        let resolved_one = VehicleBuilder::resolve_expiries(&ctx_one, &one_slot).unwrap();
        let mut single_count = 0usize;
        for &id in CANONICAL_VEHICLE_IDS {
            let parsed = VehicleSpec::parse_for_schedule(id, wing, body_for(id, wing), &one_slot);
            if id.starts_with("calendar-") {
                assert!(parsed.is_err(), "{id} should require 2 slots");
                continue;
            }
            single_count += 1;
            let spec = parsed.unwrap();
            let trade = VehicleBuilder::build_trade_with_expiries(
                &spec,
                &ctx_one,
                &selector,
                &resolved_one,
            )
            .unwrap();
            assert_eq!(trade.front_expiry(), Some(exp_11d), "{id}");
            if !matches!(
                spec.kind,
                StructureKind::Strangle
                    | StructureKind::Vertical
                    | StructureKind::Condor
                    | StructureKind::IronCondor
            ) {
                assert_eq!(
                    trade.center_strike().map(|s| s.value()),
                    Some(Decimal::from(100)),
                    "{id}"
                );
            }
        }
        assert_eq!(single_count, 20);

        // 2-slot custom-named schedule: all 20 vehicles share front_expiry = exp_11d;
        // when exp_32d is absent, single-expiry vehicles still succeed while calendars fail.
        let mut slots = BTreeMap::new();
        slots.insert("near".to_string(), ExpiryRule::new(7, 45, 0));
        slots.insert(
            "far".to_string(),
            ExpiryRule::new(14, 90, 0).with_after("near"),
        );
        let two_slot = ExpirySchedule::new(slots);
        let surf_three = make_surface(entry, 100.0, &[exp_4d, exp_11d, exp_32d], &strikes, 0.40);
        let ctx_two = StrategyContext::with_expiries(
            &event,
            entry,
            exit,
            &spot,
            &surf_three,
            &criteria,
            two_slot.clone(),
        );
        let resolved_two = VehicleBuilder::resolve_expiries(&ctx_two, &two_slot).unwrap();
        for &id in CANONICAL_VEHICLE_IDS {
            let spec =
                VehicleSpec::parse_for_schedule(id, wing, body_for(id, wing), &two_slot).unwrap();
            let trade = VehicleBuilder::build_trade_with_expiries(
                &spec,
                &ctx_two,
                &selector,
                &resolved_two,
            )
            .unwrap();
            assert_eq!(trade.front_expiry(), Some(exp_11d), "{id}");
            if spec.kind.is_multi_expiry() {
                assert_eq!(trade.back_expiry(), Some(exp_32d), "{id}");
            }
        }

        let ctx_missing_far = StrategyContext::with_expiries(
            &event,
            entry,
            exit,
            &spot,
            &surf_two,
            &criteria,
            two_slot.clone(),
        );
        let resolved_missing_far =
            VehicleBuilder::resolve_expiries(&ctx_missing_far, &two_slot).unwrap();
        let straddle =
            VehicleSpec::parse_for_schedule("straddle-short", wing, None, &two_slot).unwrap();
        let calendar =
            VehicleSpec::parse_for_schedule("calendar-call", wing, None, &two_slot).unwrap();
        assert_eq!(
            VehicleBuilder::build_trade_with_expiries(
                &straddle,
                &ctx_missing_far,
                &selector,
                &resolved_missing_far
            )
            .unwrap()
            .front_expiry(),
            Some(exp_11d)
        );
        assert!(matches!(
            VehicleBuilder::build_trade_with_expiries(
                &calendar,
                &ctx_missing_far,
                &selector,
                &resolved_missing_far
            ),
            Err(SelectionError::NoExpirations)
        ));
    }

    #[test]
    fn delta_selector_rejected_for_non_calendar_vehicles_and_accepted_for_calendars() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 2, 12).and_hms_opt(15, 30, 0).unwrap().and_utc();
        let near = ymd(2025, 3, 12);
        let far = ymd(2025, 4, 11);
        let strikes: Vec<f64> = (70..=130).step_by(5).map(|x| x as f64).collect();
        let surface = make_surface(entry, 100.0, &[near, far], &strikes, 0.35);
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let event = dummy_event();
        let criteria = ExpirationCriteria::new(1, 45, 14, 90);
        let ctx = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria);
        let delta_selector =
            crate::selection::DeltaStrategy::fixed(0.30, TradeSelectionCriteria::default());
        let wing = WingWidthSpec::absolute(Decimal::from(5)).unwrap();

        for &id in CANONICAL_VEHICLE_IDS {
            let spec = VehicleSpec::parse(id, wing, body_for(id, wing)).unwrap();
            let res = VehicleBuilder::build_trade(&spec, &ctx, &delta_selector);
            if spec.kind == StructureKind::Calendar {
                if spec.option_type == CallPut::Call {
                    assert!(res.is_ok(), "{id} should accept DeltaStrategy: {res:?}");
                } else {
                    // Positive target_delta on puts currently hits PRC-01 (S03); S01 only checks
                    // that calendars are not rejected as UnsupportedStrategy.
                    assert!(
                        !matches!(res, Err(SelectionError::UnsupportedStrategy(_))),
                        "{id} should not reject DeltaStrategy as unsupported: {res:?}"
                    );
                }
            } else {
                assert!(
                    matches!(res, Err(SelectionError::UnsupportedStrategy(_))),
                    "{id} should reject DeltaStrategy, got {res:?}"
                );
            }
        }
    }

    #[test]
    fn four_strike_vehicles_require_explicit_body_width_and_reject_on_others() {
        let abs5 = WingWidthSpec::absolute(Decimal::from(5)).unwrap();
        for id in [
            "condor-call-long",
            "condor-call-short",
            "condor-put-long",
            "condor-put-short",
            "iron-condor-short",
            "iron-condor-long",
        ] {
            assert_eq!(VehicleSpec::requires_body_width(id), Ok(true), "{id}");
            assert!(
                VehicleSpec::parse(id, abs5, None).is_err(),
                "{id} must reject missing body_width"
            );
            assert!(
                VehicleSpec::parse(id, abs5, Some(abs5)).is_ok(),
                "{id} must accept explicit body_width"
            );
        }

        for id in [
            "straddle-long",
            "iron-butterfly-short",
            "butterfly-call-long",
        ] {
            assert_eq!(VehicleSpec::requires_body_width(id), Ok(false), "{id}");
            assert!(
                VehicleSpec::parse(id, abs5, Some(abs5)).is_err(),
                "{id} must reject body_width"
            );
        }

        // TargetDelta body must be strictly closer to ATM than wing (inner_delta > outer_delta).
        let d25 = WingWidthSpec::target_delta(0.25).unwrap();
        let d20 = WingWidthSpec::target_delta(0.20).unwrap();
        assert!(VehicleSpec::parse("iron-condor-short", d25, Some(d25)).is_err());
        assert!(VehicleSpec::parse("iron-condor-short", d25, Some(d20)).is_err());
        assert!(VehicleSpec::parse("iron-condor-short", d20, Some(d25)).is_ok());
    }

    #[test]
    fn four_strike_geometry_modes_asymmetry_and_collapse_rejections() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 2, 12).and_hms_opt(15, 30, 0).unwrap().and_utc();
        let front = ymd(2025, 3, 12);
        let strikes: Vec<f64> = (70..=130).step_by(5).map(|x| x as f64).collect();
        let surface = make_surface(entry, 100.0, &[front], &strikes, 0.35);
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let event = dummy_event();
        let selector = ATMStrategy::new(TradeSelectionCriteria::default());
        let criteria = ExpirationCriteria::new(1, 45, 14, 90);
        let ctx = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria);
        let abs5 = WingWidthSpec::absolute(Decimal::from(5)).unwrap();
        let pct5 = WingWidthSpec::pct_of_spot(0.05).unwrap();

        let leg_sig = |t: &StructuredTrade| -> Vec<(Decimal, CallPut, LegPosition)> {
            let mut v: Vec<_> = t
                .legs
                .iter()
                .map(|(l, p)| (l.strike.value(), l.option_type, *p))
                .collect();
            v.sort_by_key(|&(k, opt, _)| (k, matches!(opt, CallPut::Put)));
            v
        };

        // Incremental Absolute: body=5 => 95/105; wing=5 => 90/110.
        let cases = [
            (
                "condor-call-long",
                vec![
                    (Decimal::from(90), CallPut::Call, LegPosition::Long),
                    (Decimal::from(95), CallPut::Call, LegPosition::Short),
                    (Decimal::from(105), CallPut::Call, LegPosition::Short),
                    (Decimal::from(110), CallPut::Call, LegPosition::Long),
                ],
            ),
            (
                "condor-call-short",
                vec![
                    (Decimal::from(90), CallPut::Call, LegPosition::Short),
                    (Decimal::from(95), CallPut::Call, LegPosition::Long),
                    (Decimal::from(105), CallPut::Call, LegPosition::Long),
                    (Decimal::from(110), CallPut::Call, LegPosition::Short),
                ],
            ),
            (
                "condor-put-long",
                vec![
                    (Decimal::from(90), CallPut::Put, LegPosition::Long),
                    (Decimal::from(95), CallPut::Put, LegPosition::Short),
                    (Decimal::from(105), CallPut::Put, LegPosition::Short),
                    (Decimal::from(110), CallPut::Put, LegPosition::Long),
                ],
            ),
            (
                "condor-put-short",
                vec![
                    (Decimal::from(90), CallPut::Put, LegPosition::Short),
                    (Decimal::from(95), CallPut::Put, LegPosition::Long),
                    (Decimal::from(105), CallPut::Put, LegPosition::Long),
                    (Decimal::from(110), CallPut::Put, LegPosition::Short),
                ],
            ),
            (
                "iron-condor-short",
                vec![
                    (Decimal::from(90), CallPut::Put, LegPosition::Long),
                    (Decimal::from(95), CallPut::Put, LegPosition::Short),
                    (Decimal::from(105), CallPut::Call, LegPosition::Short),
                    (Decimal::from(110), CallPut::Call, LegPosition::Long),
                ],
            ),
            (
                "iron-condor-long",
                vec![
                    (Decimal::from(90), CallPut::Put, LegPosition::Short),
                    (Decimal::from(95), CallPut::Put, LegPosition::Long),
                    (Decimal::from(105), CallPut::Call, LegPosition::Long),
                    (Decimal::from(110), CallPut::Call, LegPosition::Short),
                ],
            ),
        ];
        for (id, expected) in cases {
            let spec = VehicleSpec::parse(id, abs5, Some(abs5)).unwrap();
            let trade = VehicleBuilder::build_trade(&spec, &ctx, &selector).unwrap();
            assert_eq!(leg_sig(&trade), expected, "{id} absolute");
            assert_eq!(trade.center_strike(), None, "{id}");
            assert_eq!(trade.lower_strike().unwrap().value(), Decimal::from(90));
            assert_eq!(trade.upper_strike().unwrap().value(), Decimal::from(110));
            assert_eq!(trade.wing_width_abs, Some(Decimal::from(5)));
            assert!(!trade.is_asymmetric_wings);

            // PctOfSpot (0.05 on spot=100) produces identical strikes
            let spec_pct = VehicleSpec::parse(id, pct5, Some(pct5)).unwrap();
            let trade_pct = VehicleBuilder::build_trade(&spec_pct, &ctx, &selector).unwrap();
            assert_eq!(leg_sig(&trade_pct), expected, "{id} pct_of_spot");
        }

        // Pure TargetDelta (inner=0.35, outer=0.15) and mixed modes
        let d35 = WingWidthSpec::target_delta(0.35).unwrap();
        let d15 = WingWidthSpec::target_delta(0.15).unwrap();
        for (wing, body, label) in [
            (d15, d35, "delta/delta"),
            (abs5, d35, "delta body + abs wing"),
            (d15, pct5, "pct body + delta wing"),
        ] {
            let spec = VehicleSpec::parse("iron-condor-short", wing, Some(body)).unwrap();
            let trade = VehicleBuilder::build_trade(&spec, &ctx, &selector)
                .unwrap_or_else(|e| panic!("{label} failed: {e}"));
            let mut ks: Vec<Decimal> = trade.legs.iter().map(|(l, _)| l.strike.value()).collect();
            ks.sort();
            assert!(
                ks[0] < ks[1]
                    && ks[1] < Decimal::from(100)
                    && Decimal::from(100) < ks[2]
                    && ks[2] < ks[3],
                "{label} ordering invalid: {ks:?}"
            );
        }

        // Asymmetric strike grid: [80, 95, 100, 105, 110] with body=5, wing=10 => 80/95/105/110
        // (lower_wing_target=85 snaps to 80 => put_wing=15; upper_wing_target=115 snaps to 110 => call_wing=5)
        let abs10 = WingWidthSpec::absolute(Decimal::from(10)).unwrap();
        let asym_surf = make_surface(
            entry,
            100.0,
            &[front],
            &[80.0, 95.0, 100.0, 105.0, 110.0],
            0.35,
        );
        let ctx_asym = StrategyContext::new(&event, entry, exit, &spot, &asym_surf, &criteria);
        let ic_spec = VehicleSpec::parse("iron-condor-short", abs10, Some(abs5)).unwrap();
        let asym_trade = VehicleBuilder::build_trade(&ic_spec, &ctx_asym, &selector).unwrap();
        assert_eq!(
            asym_trade.lower_strike().unwrap().value(),
            Decimal::from(80)
        );
        assert_eq!(
            asym_trade.upper_strike().unwrap().value(),
            Decimal::from(110)
        );
        assert_eq!(asym_trade.wing_width_abs, Some(Decimal::from(15)));
        assert!(asym_trade.is_asymmetric_wings);

        // Collapsed inner-to-ATM: [90, 100, 110] with body=1, wing=5
        let coarse_surf = make_surface(entry, 100.0, &[front], &[90.0, 100.0, 110.0], 0.35);
        let ctx_coarse = StrategyContext::new(&event, entry, exit, &spot, &coarse_surf, &criteria);
        let tiny = WingWidthSpec::absolute(Decimal::from(1)).unwrap();
        let collapsed_inner = VehicleSpec::parse("condor-call-long", abs5, Some(tiny)).unwrap();
        assert!(matches!(
            VehicleBuilder::build_trade(&collapsed_inner, &ctx_coarse, &selector),
            Err(SelectionError::SpreadCreation(
                ValidationError::InvalidStrikeOrder(_)
            ))
        ));

        // Collapsed outer-to-inner: [95, 100, 105] with body=5, wing=1
        let narrow_surf = make_surface(entry, 100.0, &[front], &[95.0, 100.0, 105.0], 0.35);
        let ctx_narrow = StrategyContext::new(&event, entry, exit, &spot, &narrow_surf, &criteria);
        let collapsed_outer = VehicleSpec::parse("iron-condor-short", tiny, Some(abs5)).unwrap();
        assert!(matches!(
            VehicleBuilder::build_trade(&collapsed_outer, &ctx_narrow, &selector),
            Err(SelectionError::SpreadCreation(
                ValidationError::InvalidStrikeOrder(_)
            ))
        ));

        // High IV / long TTE causing 0.45d put inner strike to cross above ATM
        let far_front = ymd(2025, 6, 20);
        let wide_strikes: Vec<f64> = (40..=180).step_by(5).map(|x| x as f64).collect();
        let high_iv = make_surface(entry, 100.0, &[far_front], &wide_strikes, 1.20);
        let crit_long = ExpirationCriteria::new(1, 200, 14, 300);
        let ctx_hi = StrategyContext::new(&event, entry, exit, &spot, &high_iv, &crit_long);
        let crossed_delta = VehicleSpec::parse(
            "iron-condor-short",
            WingWidthSpec::target_delta(0.15).unwrap(),
            Some(WingWidthSpec::target_delta(0.45).unwrap()),
        )
        .unwrap();
        assert!(matches!(
            VehicleBuilder::build_trade(&crossed_delta, &ctx_hi, &selector),
            Err(SelectionError::SpreadCreation(
                ValidationError::InvalidStrikeOrder(_)
            ))
        ));
    }
}
