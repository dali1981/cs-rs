//! Completed-trade result records, one per trade structure

use crate::value_objects::CallPut;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::*;

/// Completed trade result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarSpreadResult {
    // Identification
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_time: Option<EarningsTime>,
    pub strike: Strike,
    /// Long leg strike if different from short (diagonal spread)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_strike: Option<Strike>,
    pub option_type: CallPut,
    pub short_expiry: NaiveDate,
    pub long_expiry: NaiveDate,

    // Entry
    pub entry_time: DateTime<Utc>,
    pub short_entry_price: Decimal,
    pub long_entry_price: Decimal,
    pub entry_cost: Decimal,

    // Exit
    pub exit_time: DateTime<Utc>,
    pub short_exit_price: Decimal,
    pub long_exit_price: Decimal,
    pub exit_value: Decimal,

    // IV Surface timestamps (actual data used for pricing)
    /// Actual timestamp of IV surface used for entry pricing
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_surface_time: Option<DateTime<Utc>>,
    /// Legs of the entry priced by a print, parity or the surface
    #[serde(default)]
    pub entry_leg_sources: LegSources,
    /// Legs of the exit priced by a print, parity or the surface
    #[serde(default)]
    pub exit_leg_sources: LegSources,
    /// Non-standard pricing conditions triggered during entry pricing
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entry_pricing_conditions: Vec<PricingConditionTag>,
    /// Non-standard pricing conditions triggered during exit pricing
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit_pricing_conditions: Vec<PricingConditionTag>,
    /// Actual timestamp of IV surface used for exit pricing (may differ if forward-lookup was used)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_surface_time: Option<DateTime<Utc>>,

    // P&L
    pub pnl: Decimal,
    pub pnl_per_contract: Decimal,
    pub pnl_pct: Decimal,

    // Greeks at entry
    pub short_delta: Option<f64>,
    pub short_gamma: Option<f64>,
    pub short_theta: Option<f64>,
    pub short_vega: Option<f64>,
    pub long_delta: Option<f64>,
    pub long_gamma: Option<f64>,
    pub long_theta: Option<f64>,
    pub long_vega: Option<f64>,

    // IV at entry/exit
    pub iv_short_entry: Option<f64>,
    pub iv_long_entry: Option<f64>,
    pub iv_short_exit: Option<f64>,
    pub iv_long_exit: Option<f64>,
    /// IV ratio at entry (short_iv / long_iv) - used for filtering trades
    pub iv_ratio_entry: Option<f64>,

    // P&L Attribution
    pub delta_pnl: Option<Decimal>,
    pub gamma_pnl: Option<Decimal>,
    pub theta_pnl: Option<Decimal>,
    pub vega_pnl: Option<Decimal>,
    pub unexplained_pnl: Option<Decimal>,

    // Spot prices
    pub spot_at_entry: f64,
    pub spot_at_exit: f64,

    // Status
    pub success: bool,
    pub failure_reason: Option<FailureReason>,

    // Hedging fields (optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_position: Option<crate::hedging::HedgePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_pnl: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pnl_with_hedge: Option<Decimal>,

    // Integrated position attribution (when hedging is enabled)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_attribution: Option<crate::position::PositionAttribution>,

    // Trading costs (optional)
    /// Cost summary (gross P&L + trading costs breakdown)
    /// When present, pnl field represents NET P&L (after costs)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_summary: Option<CostSummary>,

    /// Buying power requirement snapshots (IBKR-like, optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bpr_timeline: Option<crate::BprTimeline>,
}

impl CalendarSpreadResult {
    pub fn iv_ratio(&self) -> Option<f64> {
        match (self.iv_short_entry, self.iv_long_entry) {
            (Some(short), Some(long)) if long > 0.0 => Some(short / long),
            _ => None,
        }
    }

    pub fn is_winner(&self) -> bool {
        self.success && self.pnl > Decimal::ZERO
    }

    /// Get effective long strike (falls back to short strike for calendars)
    pub fn long_strike_effective(&self) -> Strike {
        self.long_strike.unwrap_or(self.strike)
    }

    /// Whether this is a diagonal spread (different strikes)
    pub fn is_diagonal(&self) -> bool {
        self.long_strike.is_some_and(|ls| ls != self.strike)
    }
}

/// Iron butterfly trade result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IronButterflyResult {
    // Identification
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_time: Option<EarningsTime>,
    /// Trade direction (short = credit, long = debit)
    #[serde(default)]
    pub direction: IronButterflyDirection,
    pub center_strike: Strike,
    pub upper_strike: Strike,
    pub lower_strike: Strike,
    pub expiration: NaiveDate,
    pub wing_width: Decimal,

    // Entry (CREDIT for short, DEBIT for long)
    pub entry_time: DateTime<Utc>,
    pub short_call_entry: Decimal,
    pub short_put_entry: Decimal,
    pub long_call_entry: Decimal,
    pub long_put_entry: Decimal,
    pub entry_credit: Decimal,

    // Exit (cost to close)
    pub exit_time: DateTime<Utc>,
    pub short_call_exit: Decimal,
    pub short_put_exit: Decimal,
    pub long_call_exit: Decimal,
    pub long_put_exit: Decimal,
    pub exit_cost: Decimal,

    // IV Surface timestamps (actual data used for pricing)
    /// Actual timestamp of IV surface used for entry pricing
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_surface_time: Option<DateTime<Utc>>,
    /// Legs of the entry priced by a print, parity or the surface
    #[serde(default)]
    pub entry_leg_sources: LegSources,
    /// Legs of the exit priced by a print, parity or the surface
    #[serde(default)]
    pub exit_leg_sources: LegSources,
    /// Non-standard pricing conditions triggered during entry pricing
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entry_pricing_conditions: Vec<PricingConditionTag>,
    /// Non-standard pricing conditions triggered during exit pricing
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit_pricing_conditions: Vec<PricingConditionTag>,
    /// Actual timestamp of IV surface used for exit pricing (may differ if forward-lookup was used)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_surface_time: Option<DateTime<Utc>>,

    // P&L
    pub pnl: Decimal,
    pub pnl_pct: Decimal,
    pub max_loss: Decimal,

    // Greeks at entry (net position)
    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,

    // IV at entry/exit
    pub iv_entry: Option<f64>,
    pub iv_exit: Option<f64>,
    pub iv_crush: Option<f64>,

    // P&L Attribution
    pub delta_pnl: Option<Decimal>,
    pub gamma_pnl: Option<Decimal>,
    pub theta_pnl: Option<Decimal>,
    pub vega_pnl: Option<Decimal>,
    pub unexplained_pnl: Option<Decimal>,

    // Spot prices
    pub spot_at_entry: f64,
    pub spot_at_exit: f64,
    pub spot_move: f64,
    pub spot_move_pct: f64,

    // Breakeven analysis
    pub breakeven_up: f64,
    pub breakeven_down: f64,
    pub within_breakeven: bool,

    // Status
    pub success: bool,
    pub failure_reason: Option<FailureReason>,

    // Hedging fields (optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_position: Option<crate::hedging::HedgePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_pnl: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pnl_with_hedge: Option<Decimal>,

    // Integrated position attribution (when hedging is enabled)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_attribution: Option<crate::position::PositionAttribution>,

    // Trading costs (optional)
    /// Cost summary (gross P&L + trading costs breakdown)
    /// When present, pnl field represents NET P&L (after costs)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_summary: Option<CostSummary>,

    /// Buying power requirement snapshots (IBKR-like, optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bpr_timeline: Option<crate::BprTimeline>,
}

impl IronButterflyResult {
    pub fn is_winner(&self) -> bool {
        self.success && self.pnl > Decimal::ZERO
    }

    /// Distance from center to breakeven
    pub fn breakeven_width(&self) -> f64 {
        (self.breakeven_up - self.center_strike.value().try_into().unwrap_or(0.0)).abs()
    }
}

/// Indicates how exit prices were determined
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PricingSource {
    /// Prices from actual market data (minute bars)
    Market,
    /// Prices computed via Black-Scholes model
    Model,
}

/// Long straddle trade result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StraddleResult {
    // Identification
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_time: Option<EarningsTime>,
    pub strike: Strike,
    pub expiration: NaiveDate,

    // Entry (DEBIT paid)
    pub entry_time: DateTime<Utc>,
    pub call_entry_price: Decimal,
    pub put_entry_price: Decimal,
    pub entry_debit: Decimal, // Total premium paid

    // Exit (credit received)
    pub exit_time: DateTime<Utc>,
    pub call_exit_price: Decimal,
    pub put_exit_price: Decimal,
    pub exit_credit: Decimal,

    // IV Surface timestamps (actual data used for pricing)
    /// Actual timestamp of IV surface used for entry pricing
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_surface_time: Option<DateTime<Utc>>,
    /// Legs of the entry priced by a print, parity or the surface
    #[serde(default)]
    pub entry_leg_sources: LegSources,
    /// Legs of the exit priced by a print, parity or the surface
    #[serde(default)]
    pub exit_leg_sources: LegSources,
    /// Non-standard pricing conditions triggered during entry pricing
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entry_pricing_conditions: Vec<PricingConditionTag>,
    /// Non-standard pricing conditions triggered during exit pricing
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit_pricing_conditions: Vec<PricingConditionTag>,
    /// Actual timestamp of IV surface used for exit pricing (may differ if forward-lookup was used)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_surface_time: Option<DateTime<Utc>>,

    // Pricing method used at exit
    pub exit_pricing_method: PricingSource,

    // P&L
    pub pnl: Decimal,
    pub pnl_pct: Decimal,

    // Greeks at entry (net position)
    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,

    // IV at entry/exit
    pub iv_entry: Option<f64>,
    pub iv_exit: Option<f64>,
    pub iv_change: Option<f64>, // IV expansion (positive = good for long straddle)

    // P&L Attribution
    pub delta_pnl: Option<Decimal>,
    pub gamma_pnl: Option<Decimal>,
    pub theta_pnl: Option<Decimal>,
    pub vega_pnl: Option<Decimal>,
    pub unexplained_pnl: Option<Decimal>,

    // Spot prices
    pub spot_at_entry: f64,
    pub spot_at_exit: f64,
    pub spot_move: f64,
    pub spot_move_pct: f64,

    // Expected move context
    pub expected_move_pct: Option<f64>, // Straddle / Spot at entry

    // Status
    pub success: bool,
    pub failure_reason: Option<FailureReason>,

    // Hedging fields (optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_position: Option<crate::hedging::HedgePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_pnl: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pnl_with_hedge: Option<Decimal>,

    // Integrated position attribution (when hedging is enabled)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_attribution: Option<crate::position::PositionAttribution>,

    // Trading costs (optional)
    /// Cost summary (gross P&L + trading costs breakdown)
    /// When present, pnl field represents NET P&L (after costs)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_summary: Option<CostSummary>,

    /// Trade direction (long or short straddle)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<StraddleDirection>,

    /// Buying power requirement snapshots (IBKR-like, optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bpr_timeline: Option<crate::BprTimeline>,
}

impl StraddleResult {
    pub fn is_winner(&self) -> bool {
        self.success && self.pnl > Decimal::ZERO
    }
}

/// Calendar straddle trade result
/// (short near-term straddle + long far-term straddle)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarStraddleResult {
    // Identification
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_time: Option<EarningsTime>,
    pub short_strike: Strike,
    pub long_strike: Strike,
    pub short_expiry: NaiveDate,
    pub long_expiry: NaiveDate,

    // Entry (4 leg prices)
    pub entry_time: DateTime<Utc>,
    pub short_call_entry: Decimal,
    pub short_put_entry: Decimal,
    pub long_call_entry: Decimal,
    pub long_put_entry: Decimal,
    pub entry_cost: Decimal, // Net debit: (long_call + long_put) - (short_call + short_put)

    // Exit (4 leg prices)
    pub exit_time: DateTime<Utc>,
    pub short_call_exit: Decimal,
    pub short_put_exit: Decimal,
    pub long_call_exit: Decimal,
    pub long_put_exit: Decimal,
    pub exit_value: Decimal,

    // IV Surface timestamps (actual data used for pricing)
    /// Actual timestamp of IV surface used for entry pricing
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_surface_time: Option<DateTime<Utc>>,
    /// Legs of the entry priced by a print, parity or the surface
    #[serde(default)]
    pub entry_leg_sources: LegSources,
    /// Legs of the exit priced by a print, parity or the surface
    #[serde(default)]
    pub exit_leg_sources: LegSources,
    /// Non-standard pricing conditions triggered during entry pricing
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entry_pricing_conditions: Vec<PricingConditionTag>,
    /// Non-standard pricing conditions triggered during exit pricing
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exit_pricing_conditions: Vec<PricingConditionTag>,
    /// Actual timestamp of IV surface used for exit pricing (may differ if forward-lookup was used)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_surface_time: Option<DateTime<Utc>>,

    // P&L
    pub pnl: Decimal,
    pub pnl_pct: Decimal,

    // Greeks at entry (net position)
    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,

    // IV tracking (average of call/put at each expiration)
    pub short_iv_entry: Option<f64>,
    pub long_iv_entry: Option<f64>,
    pub short_iv_exit: Option<f64>,
    pub long_iv_exit: Option<f64>,
    pub iv_ratio_entry: Option<f64>, // short_iv / long_iv

    // P&L Attribution
    pub delta_pnl: Option<Decimal>,
    pub gamma_pnl: Option<Decimal>,
    pub theta_pnl: Option<Decimal>,
    pub vega_pnl: Option<Decimal>,
    pub unexplained_pnl: Option<Decimal>,

    // Spot prices
    pub spot_at_entry: f64,
    pub spot_at_exit: f64,

    // Status
    pub success: bool,
    pub failure_reason: Option<FailureReason>,

    // Hedging fields (optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_position: Option<crate::hedging::HedgePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_pnl: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pnl_with_hedge: Option<Decimal>,

    // Integrated position attribution (when hedging is enabled)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_attribution: Option<crate::position::PositionAttribution>,

    // Trading costs (optional)
    /// Cost summary (gross P&L + trading costs breakdown)
    /// When present, pnl field represents NET P&L (after costs)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_summary: Option<CostSummary>,

    /// Buying power requirement snapshots (IBKR-like, optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bpr_timeline: Option<crate::BprTimeline>,
}

impl CalendarStraddleResult {
    pub fn is_winner(&self) -> bool {
        self.success && self.pnl > Decimal::ZERO
    }

    pub fn iv_ratio(&self) -> Option<f64> {
        match (self.short_iv_entry, self.long_iv_entry) {
            (Some(short), Some(long)) if long > 0.0 => Some(short / long),
            _ => None,
        }
    }
}

/// Strangle trade result (long OTM call + long OTM put)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrangleResult {
    // Identification
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_time: Option<EarningsTime>,
    pub call_strike: Strike,
    pub put_strike: Strike,
    pub expiration: NaiveDate,

    // Entry (debit paid)
    pub entry_time: DateTime<Utc>,
    pub call_entry_price: Decimal,
    pub put_entry_price: Decimal,
    pub entry_debit: Decimal,

    // Exit (credit received)
    pub exit_time: DateTime<Utc>,
    pub call_exit_price: Decimal,
    pub put_exit_price: Decimal,
    pub exit_credit: Decimal,

    // P&L
    pub pnl: Decimal,
    pub pnl_pct: Decimal,

    // Greeks at entry
    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,

    // IV at entry/exit
    pub iv_entry: Option<f64>,
    pub iv_exit: Option<f64>,

    // Spot prices
    pub spot_at_entry: f64,
    pub spot_at_exit: f64,

    // Status
    pub success: bool,
    pub failure_reason: Option<FailureReason>,

    // Optional hedging fields
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_position: Option<crate::hedging::HedgePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_pnl: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pnl_with_hedge: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_attribution: Option<crate::position::PositionAttribution>,

    /// Cost summary (gross P&L + trading costs breakdown)
    /// When present, pnl field represents NET P&L (after costs)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_summary: Option<CostSummary>,
}

impl StrangleResult {
    pub fn is_winner(&self) -> bool {
        self.success && self.pnl > Decimal::ZERO
    }
}

impl crate::trade::TradeResult for StrangleResult {
    fn symbol(&self) -> &str {
        &self.symbol
    }
    fn pnl(&self) -> Decimal {
        self.pnl
    }
    fn entry_cost(&self) -> Decimal {
        self.entry_debit * Decimal::from(crate::CONTRACT_MULTIPLIER)
    }
    fn exit_value(&self) -> Decimal {
        self.exit_credit * Decimal::from(crate::CONTRACT_MULTIPLIER)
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
    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }
    fn hedge_position(&self) -> Option<&crate::hedging::HedgePosition> {
        self.hedge_position.as_ref()
    }
    /// Keeps the position: dropped, the roll periods reported 0 rehedges,
    /// $0 hedge cost and no hedge capital (RS-4.8)
    fn apply_hedge_results(
        &mut self,
        position: crate::hedging::HedgePosition,
        hedge_pnl: Decimal,
        total_pnl: Decimal,
        attribution: Option<crate::position::PositionAttribution>,
    ) {
        self.hedge_position = Some(position);
        self.hedge_pnl = Some(hedge_pnl);
        self.total_pnl_with_hedge = Some(total_pnl);
        self.position_attribution = attribution;
    }
}

/// Butterfly trade result (2x ATM ± OTM wings)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ButterflyResult {
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_time: Option<EarningsTime>,
    pub short_strike: Strike,
    pub upper_strike: Strike,
    pub lower_strike: Strike,
    pub expiration: NaiveDate,

    pub entry_time: DateTime<Utc>,
    pub entry_debit: Decimal,
    pub exit_time: DateTime<Utc>,
    pub exit_credit: Decimal,

    pub pnl: Decimal,
    pub pnl_pct: Decimal,

    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,

    pub iv_entry: Option<f64>,
    pub iv_exit: Option<f64>,

    pub spot_at_entry: f64,
    pub spot_at_exit: f64,

    pub success: bool,
    pub failure_reason: Option<FailureReason>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_position: Option<crate::hedging::HedgePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_pnl: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pnl_with_hedge: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_attribution: Option<crate::position::PositionAttribution>,

    /// Cost summary (gross P&L + trading costs breakdown)
    /// When present, pnl field represents NET P&L (after costs)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_summary: Option<CostSummary>,
}

impl ButterflyResult {
    pub fn is_winner(&self) -> bool {
        self.success && self.pnl > Decimal::ZERO
    }
}

impl crate::trade::TradeResult for ButterflyResult {
    fn symbol(&self) -> &str {
        &self.symbol
    }
    fn pnl(&self) -> Decimal {
        self.pnl
    }
    fn entry_cost(&self) -> Decimal {
        self.entry_debit * Decimal::from(crate::CONTRACT_MULTIPLIER)
    }
    fn exit_value(&self) -> Decimal {
        self.exit_credit * Decimal::from(crate::CONTRACT_MULTIPLIER)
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
    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }
    fn hedge_position(&self) -> Option<&crate::hedging::HedgePosition> {
        self.hedge_position.as_ref()
    }
    /// Keeps the position: dropped, the roll periods reported 0 rehedges,
    /// $0 hedge cost and no hedge capital (RS-4.8)
    fn apply_hedge_results(
        &mut self,
        position: crate::hedging::HedgePosition,
        hedge_pnl: Decimal,
        total_pnl: Decimal,
        attribution: Option<crate::position::PositionAttribution>,
    ) {
        self.hedge_position = Some(position);
        self.hedge_pnl = Some(hedge_pnl);
        self.total_pnl_with_hedge = Some(total_pnl);
        self.position_attribution = attribution;
    }
}

/// Condor trade result (near spread ± far wings)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CondorResult {
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_time: Option<EarningsTime>,
    pub near_call_strike: Strike,
    pub near_put_strike: Strike,
    pub far_call_strike: Strike,
    pub far_put_strike: Strike,
    pub expiration: NaiveDate,

    pub entry_time: DateTime<Utc>,
    pub entry_debit: Decimal,
    pub exit_time: DateTime<Utc>,
    pub exit_credit: Decimal,

    pub pnl: Decimal,
    pub pnl_pct: Decimal,

    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,

    pub iv_entry: Option<f64>,
    pub iv_exit: Option<f64>,

    pub spot_at_entry: f64,
    pub spot_at_exit: f64,

    pub success: bool,
    pub failure_reason: Option<FailureReason>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_position: Option<crate::hedging::HedgePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_pnl: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pnl_with_hedge: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_attribution: Option<crate::position::PositionAttribution>,

    /// Cost summary (gross P&L + trading costs breakdown)
    /// When present, pnl field represents NET P&L (after costs)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_summary: Option<CostSummary>,
}

impl CondorResult {
    pub fn is_winner(&self) -> bool {
        self.success && self.pnl > Decimal::ZERO
    }
}

impl crate::trade::TradeResult for CondorResult {
    fn symbol(&self) -> &str {
        &self.symbol
    }
    fn pnl(&self) -> Decimal {
        self.pnl
    }
    fn entry_cost(&self) -> Decimal {
        self.entry_debit * Decimal::from(crate::CONTRACT_MULTIPLIER)
    }
    fn exit_value(&self) -> Decimal {
        self.exit_credit * Decimal::from(crate::CONTRACT_MULTIPLIER)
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
    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }
    fn hedge_position(&self) -> Option<&crate::hedging::HedgePosition> {
        self.hedge_position.as_ref()
    }
    /// Keeps the position: dropped, the roll periods reported 0 rehedges,
    /// $0 hedge cost and no hedge capital (RS-4.8)
    fn apply_hedge_results(
        &mut self,
        position: crate::hedging::HedgePosition,
        hedge_pnl: Decimal,
        total_pnl: Decimal,
        attribution: Option<crate::position::PositionAttribution>,
    ) {
        self.hedge_position = Some(position);
        self.hedge_pnl = Some(hedge_pnl);
        self.total_pnl_with_hedge = Some(total_pnl);
        self.position_attribution = attribution;
    }
}

/// Iron Condor trade result (near spread ± far wings, credit spread)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IronCondorResult {
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_date: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_time: Option<EarningsTime>,
    pub near_call_strike: Strike,
    pub near_put_strike: Strike,
    pub far_call_strike: Strike,
    pub far_put_strike: Strike,
    pub expiration: NaiveDate,

    pub entry_time: DateTime<Utc>,
    pub entry_credit: Decimal,
    pub exit_time: DateTime<Utc>,
    pub exit_cost: Decimal,

    pub pnl: Decimal,
    pub pnl_pct: Decimal,

    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,

    pub iv_entry: Option<f64>,
    pub iv_exit: Option<f64>,

    pub spot_at_entry: f64,
    pub spot_at_exit: f64,

    pub success: bool,
    pub failure_reason: Option<FailureReason>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_position: Option<crate::hedging::HedgePosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedge_pnl: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pnl_with_hedge: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_attribution: Option<crate::position::PositionAttribution>,

    /// Cost summary (gross P&L + trading costs breakdown)
    /// When present, pnl field represents NET P&L (after costs)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_summary: Option<CostSummary>,
}

impl IronCondorResult {
    pub fn is_winner(&self) -> bool {
        self.success && self.pnl > Decimal::ZERO
    }
}

impl crate::trade::TradeResult for IronCondorResult {
    fn symbol(&self) -> &str {
        &self.symbol
    }
    fn pnl(&self) -> Decimal {
        self.pnl
    }
    fn entry_cost(&self) -> Decimal {
        -self.entry_credit * Decimal::from(crate::CONTRACT_MULTIPLIER)
    }
    fn exit_value(&self) -> Decimal {
        -self.exit_cost * Decimal::from(crate::CONTRACT_MULTIPLIER)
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
    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }
    fn hedge_position(&self) -> Option<&crate::hedging::HedgePosition> {
        self.hedge_position.as_ref()
    }
    /// Keeps the position: dropped, the roll periods reported 0 rehedges,
    /// $0 hedge cost and no hedge capital (RS-4.8)
    fn apply_hedge_results(
        &mut self,
        position: crate::hedging::HedgePosition,
        hedge_pnl: Decimal,
        total_pnl: Decimal,
        attribution: Option<crate::position::PositionAttribution>,
    ) {
        self.hedge_position = Some(position);
        self.hedge_pnl = Some(hedge_pnl);
        self.total_pnl_with_hedge = Some(total_pnl);
        self.position_attribution = attribution;
    }
}
