//! Unified completed-trade result record for all decoupled payoff vehicles.

use std::collections::BTreeSet;
use std::num::NonZeroU32;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::entities::CostSummary;
use crate::hedging::HedgePosition;
use crate::position::{DailyMarkSnapshot, PositionAttribution};
use crate::trade::{CompositeIV, LegPosition, TradeResult};
use crate::value_objects::{
    CallPut, EarningsTime, EnrichmentDegradation, LegSources, PerContract, PerShare, PriceSource,
    PricingConditionTag, Strike, StructureKind, SurfaceFeatureSnapshot, TradeDirection,
};
use crate::BprTimeline;

/// Per-leg execution prices, IVs, raw unsigned per-share entry Greeks, and price-source provenance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegExecutionRecord {
    pub symbol: String,
    pub strike: Strike,
    pub expiration: NaiveDate,
    pub option_type: CallPut,
    pub position: LegPosition,
    /// Number of contracts; JSON written before this field existed means one.
    #[serde(default = "default_leg_qty")]
    pub qty: NonZeroU32,
    pub entry_price: PerShare,
    pub exit_price: PerShare,
    pub entry_iv: Option<f64>,
    pub exit_iv: Option<f64>,
    /// Raw unsigned per-share option delta at entry (`None` when IV solve failed or non-finite).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_delta: Option<f64>,
    /// Raw unsigned per-share option gamma at entry (`None` when IV solve failed or non-finite).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_gamma: Option<f64>,
    /// Raw unsigned per-share option theta at entry (`None` when IV solve failed or non-finite).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_theta: Option<f64>,
    /// Raw unsigned per-share option vega at entry (`None` when IV solve failed or non-finite).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_vega: Option<f64>,
    pub entry_source: Option<PriceSource>,
    pub exit_source: Option<PriceSource>,
}

fn default_leg_qty() -> NonZeroU32 {
    NonZeroU32::MIN
}

impl LegExecutionRecord {
    /// Signed option P&L of this leg's contracts, before trading costs.
    pub fn gross_pnl(&self) -> PerContract {
        let per_contract = PerShare::new(self.signed_move()).to_per_contract();
        PerContract::new(per_contract.value() * Decimal::from(self.qty.get()))
    }

    /// Signed price move as a percentage of the entry price; `None` when the
    /// entry price is zero.
    pub fn return_pct(&self) -> Option<Decimal> {
        let entry = self.entry_price.value();
        (!entry.is_zero()).then(|| self.signed_move() / entry.abs() * Decimal::ONE_HUNDRED)
    }

    fn signed_move(&self) -> Decimal {
        (self.exit_price.value() - self.entry_price.value()) * self.position.sign_decimal()
    }
}

/// Unified completed-trade record emitted by `StructuredTrade` execution.
///
/// Sign convention (uniform across all structures and directions):
/// - `entry_net_cost`: signed per-contract entry cost (`> 0` debit paid, `< 0` credit received).
/// - `exit_net_cost`: signed per-contract close value (`gross_pnl = exit_net_cost - entry_net_cost`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructuredTradeResult {
    // Identity & structure metadata
    pub signal_name: String,
    pub vehicle_id: String,
    pub structure_kind: StructureKind,
    pub direction: TradeDirection,
    pub option_type: CallPut,
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_time: Option<EarningsTime>,
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub n_legs: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center_strike: Option<Strike>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lower_strike: Option<Strike>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upper_strike: Option<Strike>,
    pub front_expiry: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back_expiry: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wing_width_abs: Option<PerShare>,
    /// Wing width as percentage points of entry spot (e.g. `5.0` = `5%`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wing_width_pct_spot: Option<f64>,
    pub is_asymmetric_wings: bool,

    // Organic surface features
    pub surface_features: SurfaceFeatureSnapshot,
    pub iv_entry: Option<f64>,
    pub iv_exit: Option<f64>,
    pub iv_change: Option<f64>,

    // Spot & timing
    pub spot_at_entry: f64,
    pub spot_at_exit: f64,
    pub spot_ret_pct: Option<f64>,
    pub is_0dte_exit: bool,

    // Execution & provenance
    pub entry_net_cost: PerContract,
    pub exit_net_cost: PerContract,
    pub capital_required_val: Option<PerContract>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theoretical_max_loss: Option<PerContract>,
    pub has_static_arb_violation: bool,
    #[serde(default)]
    pub entry_leg_sources: LegSources,
    #[serde(default)]
    pub exit_leg_sources: LegSources,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entry_pricing_conditions: Vec<PricingConditionTag>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit_pricing_conditions: Vec<PricingConditionTag>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_surface_time: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_surface_time: Option<DateTime<Utc>>,
    pub legs: Vec<LegExecutionRecord>,

    // Normalized Greeks (per share, plus dimensionless ratios)
    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,
    pub front_vega: Option<f64>,
    pub back_vega: Option<f64>,
    pub weighted_vega: Option<f64>,
    pub gamma_1pct_delta_drift: Option<f64>,
    pub vega_pct_spot: Option<f64>,
    pub theta_pct_spot: Option<f64>,

    // P&L, costs, hedging & attribution
    pub gross_pnl: PerContract,
    pub trading_costs: PerContract,
    pub pnl: PerContract,
    pub pnl_pct: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ret_on_max_loss_pct: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_position: Option<HedgePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_pnl: Option<PerContract>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pnl_with_hedge: Option<PerContract>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_summary: Option<CostSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_attribution: Option<PositionAttribution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bpr_timeline: Option<BprTimeline>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_marks: Option<Vec<DailyMarkSnapshot>>,
    pub delta_pnl: Option<PerContract>,
    pub gamma_pnl: Option<PerContract>,
    pub theta_pnl: Option<PerContract>,
    pub vega_pnl: Option<PerContract>,
    pub unexplained_pnl: Option<PerContract>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub degraded_enrichments: BTreeSet<EnrichmentDegradation>,
    pub success: bool,
}

impl StructuredTradeResult {
    /// Successful and positive after the hedge, when there was one.
    pub fn is_winner(&self) -> bool {
        self.success && self.net_total_pnl() > PerContract::ZERO
    }

    /// P&L with the hedge when the trade was hedged, else option P&L.
    pub fn net_total_pnl(&self) -> PerContract {
        self.total_pnl_with_hedge.unwrap_or(self.pnl)
    }

    /// Hedge P&L after hedge transaction costs; `None` when unhedged.
    pub fn net_hedge_pnl(&self) -> Option<PerContract> {
        let cost = self
            .hedge_position
            .as_ref()
            .map_or(Decimal::ZERO, |p| p.total_cost);
        self.hedge_pnl.map(|h| PerContract::new(h.value() - cost))
    }

    /// Record a degraded optional enrichment in sorted, deduplicated order.
    pub fn record_degraded_enrichment(&mut self, tag: EnrichmentDegradation) {
        self.degraded_enrichments.insert(tag);
    }

    /// Whether any optional enrichment failed or skipped part of the holding period.
    pub fn has_degraded_enrichments(&self) -> bool {
        !self.degraded_enrichments.is_empty()
    }

    fn mean_leg_iv<F>(&self, expiry: NaiveDate, get_iv: F) -> Option<f64>
    where
        F: Fn(&LegExecutionRecord) -> Option<f64>,
    {
        let mut sum = 0.0;
        let mut count = 0usize;
        for leg in &self.legs {
            if leg.expiration == expiry {
                if let Some(iv) = get_iv(leg).filter(|v| v.is_finite() && *v > 0.0) {
                    sum += iv;
                    count += 1;
                }
            }
        }
        if count == 0 {
            None
        } else {
            let mean = sum / count as f64;
            (mean.is_finite() && mean > 0.0).then_some(mean)
        }
    }

    fn calendar_composite_iv<F>(&self, get_iv: F) -> Option<CompositeIV>
    where
        F: Fn(&LegExecutionRecord) -> Option<f64>,
    {
        let front_expiry = self.front_expiry?;
        let back_expiry = self.back_expiry?;
        let front = self.mean_leg_iv(front_expiry, &get_iv)?;
        let back = self.mean_leg_iv(back_expiry, &get_iv)?;
        let ratio = front / back;
        ratio
            .is_finite()
            .then(|| CompositeIV::calendar(front, back))
    }

    /// Entry front/back IV ratio for multi-expiry structures, independent of exit IVs.
    pub fn entry_iv_ratio(&self) -> Option<f64> {
        if !self.structure_kind.is_multi_expiry() {
            return None;
        }
        self.calendar_composite_iv(|leg| leg.entry_iv)
            .and_then(|iv| iv.ratio)
    }

    fn calendar_iv_pair(&self) -> Option<(CompositeIV, CompositeIV)> {
        if !self.structure_kind.is_multi_expiry() {
            return None;
        }
        Some((
            self.calendar_composite_iv(|leg| leg.entry_iv)?,
            self.calendar_composite_iv(|leg| leg.exit_iv)?,
        ))
    }
}

impl StructuredTradeResult {
    /// Store the results of a finished hedging simulation.
    pub fn apply_hedge_results(
        &mut self,
        position: HedgePosition,
        hedge_pnl: PerContract,
        total_pnl: PerContract,
        attribution: Option<PositionAttribution>,
    ) {
        self.hedge_position = Some(position);
        self.hedge_pnl = Some(hedge_pnl);
        self.total_pnl_with_hedge = Some(total_pnl);
        self.position_attribution = attribution;
    }
}

impl TradeResult for StructuredTradeResult {
    fn symbol(&self) -> &str {
        &self.symbol
    }

    fn pnl(&self) -> Decimal {
        self.pnl.value()
    }

    fn entry_cost(&self) -> Decimal {
        self.entry_net_cost.value()
    }

    fn exit_value(&self) -> Decimal {
        self.exit_net_cost.value()
    }

    fn success(&self) -> bool {
        self.success
    }

    fn entry_time(&self) -> DateTime<Utc> {
        self.entry_time
    }

    fn exit_time(&self) -> DateTime<Utc> {
        self.exit_time
    }

    fn spot_at_entry(&self) -> f64 {
        self.spot_at_entry
    }

    fn spot_at_exit(&self) -> f64 {
        self.spot_at_exit
    }

    fn net_delta(&self) -> Option<f64> {
        self.net_delta
    }

    fn net_gamma(&self) -> Option<f64> {
        self.net_gamma
    }

    fn entry_iv(&self) -> Option<CompositeIV> {
        if let Some((entry, _)) = self.calendar_iv_pair() {
            return Some(entry);
        }
        self.iv_entry
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(CompositeIV::single)
    }

    fn exit_iv(&self) -> Option<CompositeIV> {
        if let Some((_, exit)) = self.calendar_iv_pair() {
            return Some(exit);
        }
        self.iv_exit
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(CompositeIV::single)
    }

    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl.map(PerContract::value)
    }

    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge.map(PerContract::value)
    }

    fn hedge_position(&self) -> Option<&HedgePosition> {
        self.hedge_position.as_ref()
    }
}

#[cfg(test)]
#[path = "structured_result_tests.rs"]
mod tests;
