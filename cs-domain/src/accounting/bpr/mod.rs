//! Buying power requirement (BPR) accounting types and engines.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::accounting::MarginCalculator;
use crate::value_objects::PerShare;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionRight {
    Call,
    Put,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionLegInput {
    pub right: OptionRight,
    pub strike: Decimal,
    pub expiry: NaiveDate,
    /// Signed contract quantity (+long, -short).
    pub qty: i32,
    /// Per-share premium (not multiplied by 100).
    pub mark_premium: PerShare,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HedgeInput {
    pub symbol: String,
    /// Signed shares (+long, -short).
    pub shares: i32,
    /// Spot price for the hedge snapshot.
    pub spot: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BprInputs {
    pub ts: DateTime<Utc>,
    pub underlying_symbol: String,
    pub underlying_spot: Decimal,
    pub option_legs: Vec<OptionLegInput>,
    pub hedge: Option<HedgeInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BprSnapshot {
    pub ts: DateTime<Utc>,
    pub option_initial: Decimal,
    pub option_maint: Decimal,
    pub hedge_initial: Decimal,
    pub hedge_maint: Decimal,
}

impl BprSnapshot {
    pub fn total_initial(&self) -> Decimal {
        self.option_initial + self.hedge_initial
    }

    pub fn total_maint(&self) -> Decimal {
        self.option_maint + self.hedge_maint
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BprSummary {
    pub max_total_initial: Decimal,
    pub max_total_maint: Decimal,
    pub avg_total_initial: Decimal,
    pub avg_total_maint: Decimal,
    pub max_option_maint: Decimal,
    pub max_hedge_maint: Decimal,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BprTimeline {
    pub snapshots: Vec<BprSnapshot>,
    pub summary: BprSummary,
}

impl BprTimeline {
    pub fn new(snapshots: Vec<BprSnapshot>) -> Self {
        let mut summary = BprSummary::default();
        if snapshots.is_empty() {
            return Self { snapshots, summary };
        }

        let mut total_initial_sum = Decimal::ZERO;
        let mut total_maint_sum = Decimal::ZERO;

        for snap in &snapshots {
            let total_initial = snap.total_initial();
            let total_maint = snap.total_maint();
            total_initial_sum += total_initial;
            total_maint_sum += total_maint;

            if total_initial > summary.max_total_initial {
                summary.max_total_initial = total_initial;
            }
            if total_maint > summary.max_total_maint {
                summary.max_total_maint = total_maint;
            }
            if snap.option_maint > summary.max_option_maint {
                summary.max_option_maint = snap.option_maint;
            }
            if snap.hedge_maint > summary.max_hedge_maint {
                summary.max_hedge_maint = snap.hedge_maint;
            }
        }

        let count = Decimal::from(snapshots.len() as u32);
        summary.avg_total_initial = total_initial_sum / count;
        summary.avg_total_maint = total_maint_sum / count;

        Self { snapshots, summary }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum MarginMode {
    #[default]
    Off,
    #[serde(alias = "regt")]
    #[serde(alias = "reg-t")]
    RegT,
    Cash,
    #[serde(alias = "pm")]
    #[serde(alias = "portfolio-margin")]
    PortfolioMargin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StockMarginMode {
    #[serde(alias = "regt")]
    #[serde(alias = "reg-t")]
    RegT,
    Cash,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StockMarginConfig {
    pub stock_margin_mode: StockMarginMode,
    pub long_initial_rate: Decimal,
    pub short_initial_rate: Decimal,
    pub long_maint_rate: Decimal,
    pub short_maint_rate: Decimal,
}

impl Default for StockMarginConfig {
    fn default() -> Self {
        Self {
            stock_margin_mode: StockMarginMode::RegT,
            long_initial_rate: Decimal::new(50, 2),
            short_initial_rate: Decimal::new(150, 2),
            long_maint_rate: Decimal::new(50, 2),
            short_maint_rate: Decimal::new(150, 2),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionsMarginConfig {
    pub regt_variant: String,
}

impl Default for OptionsMarginConfig {
    fn default() -> Self {
        Self {
            regt_variant: "cboe_like".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarginConfig {
    pub mode: MarginMode,
    pub use_maintenance: bool,
    pub stock: StockMarginConfig,
    pub options: OptionsMarginConfig,
}

impl Default for MarginConfig {
    fn default() -> Self {
        Self {
            mode: MarginMode::Off,
            use_maintenance: true,
            stock: StockMarginConfig::default(),
            options: OptionsMarginConfig::default(),
        }
    }
}

pub trait OptionMarginEngine: Send + Sync {
    fn compute(&self, inputs: &BprInputs) -> (Decimal, Decimal);
}

pub trait StockMarginEngine: Send + Sync {
    fn compute(&self, hedge: &HedgeInput, cfg: &StockMarginConfig) -> (Decimal, Decimal);
}

pub trait MarginEngine: Send + Sync {
    fn compute_snapshot(&self, inputs: &BprInputs, cfg: &MarginConfig) -> BprSnapshot;
}

pub struct CompositeMarginEngine {
    opt: Box<dyn OptionMarginEngine>,
    stock: Box<dyn StockMarginEngine>,
}

impl CompositeMarginEngine {
    pub fn new(opt: Box<dyn OptionMarginEngine>, stock: Box<dyn StockMarginEngine>) -> Self {
        Self { opt, stock }
    }
}

impl MarginEngine for CompositeMarginEngine {
    fn compute_snapshot(&self, inputs: &BprInputs, cfg: &MarginConfig) -> BprSnapshot {
        let (opt_initial, opt_maint) = self.opt.compute(inputs);
        let (hedge_initial, hedge_maint) = match inputs.hedge.as_ref() {
            Some(hedge) => self.stock.compute(hedge, &cfg.stock),
            None => (Decimal::ZERO, Decimal::ZERO),
        };

        BprSnapshot {
            ts: inputs.ts,
            option_initial: opt_initial,
            option_maint: opt_maint,
            hedge_initial,
            hedge_maint,
        }
    }
}

pub struct OffOptionEngine;

impl OptionMarginEngine for OffOptionEngine {
    fn compute(&self, _inputs: &BprInputs) -> (Decimal, Decimal) {
        (Decimal::ZERO, Decimal::ZERO)
    }
}

#[derive(Default)]
pub struct RegTOptionEngine {
    calc: MarginCalculator,
}

impl OptionMarginEngine for RegTOptionEngine {
    fn compute(&self, inputs: &BprInputs) -> (Decimal, Decimal) {
        let mut total = Decimal::ZERO;
        let spot = inputs.underlying_spot;

        if let Some(margin) = self.straddle_margin(&inputs.option_legs, spot) {
            return (margin, margin);
        }

        if let Some(margin) = self.short_strangle_margin(&inputs.option_legs, spot) {
            return (margin, margin);
        }

        if let Some(margin) = self.vertical_spread_margin(&inputs.option_legs) {
            return (margin, margin);
        }

        if let Some(margin) = self.standard_butterfly_margin(&inputs.option_legs) {
            return (margin, margin);
        }

        if let Some(margin) = self.iron_butterfly_margin(&inputs.option_legs) {
            return (margin, margin);
        }

        if let Some(margin) = self.condor_margin(&inputs.option_legs) {
            return (margin, margin);
        }

        if let Some(margin) = self.iron_condor_margin(&inputs.option_legs) {
            return (margin, margin);
        }

        if let Some(margin) = self.calendar_spread_margin(&inputs.option_legs, spot) {
            return (margin, margin);
        }

        if let Some(margin) = self.calendar_straddle_margin(&inputs.option_legs, spot) {
            return (margin, margin);
        }

        for leg in &inputs.option_legs {
            let dte = (leg.expiry - inputs.ts.date_naive()).num_days().max(0) as u32;

            let premium = leg.mark_premium.abs();
            let per_share_margin = if leg.qty >= 0 {
                self.calc.long_option_margin(premium, dte)
            } else {
                let is_call = matches!(leg.right, OptionRight::Call);
                self.calc
                    .naked_short_equity_margin(premium, spot, leg.strike, is_call)
            };

            let qty = Decimal::from(leg.qty.unsigned_abs());
            total += per_share_margin.to_per_contract().value() * qty;
        }

        (total, total)
    }
}

impl RegTOptionEngine {
    fn straddle_margin(&self, legs: &[OptionLegInput], spot: Decimal) -> Option<Decimal> {
        if legs.len() != 2 {
            return None;
        }

        let call = legs.iter().find(|l| matches!(l.right, OptionRight::Call))?;
        let put = legs.iter().find(|l| matches!(l.right, OptionRight::Put))?;

        if call.expiry != put.expiry || call.strike != put.strike {
            return None;
        }

        let call_sign = call.qty.signum();
        let put_sign = put.qty.signum();
        if call_sign == 0 || put_sign == 0 || call_sign != put_sign {
            return None;
        }

        if call.qty.abs() != put.qty.abs() {
            return None;
        }

        let qty = Decimal::from(call.qty.unsigned_abs());
        let call_premium = call.mark_premium.abs();
        let put_premium = put.mark_premium.abs();

        let per_share = if call_sign > 0 {
            self.calc.long_straddle_margin(call_premium, put_premium)
        } else {
            self.calc
                .short_straddle_margin(call_premium, put_premium, spot, call.strike)
        };

        Some(per_share.to_per_contract().value() * qty)
    }

    fn iron_butterfly_margin(&self, legs: &[OptionLegInput]) -> Option<Decimal> {
        if legs.len() != 4 {
            return None;
        }

        let expiry = legs.first()?.expiry;
        if !legs.iter().all(|l| l.expiry == expiry) {
            return None;
        }

        let calls: Vec<&OptionLegInput> = legs
            .iter()
            .filter(|l| matches!(l.right, OptionRight::Call))
            .collect();
        let puts: Vec<&OptionLegInput> = legs
            .iter()
            .filter(|l| matches!(l.right, OptionRight::Put))
            .collect();
        if calls.len() != 2 || puts.len() != 2 {
            return None;
        }

        let mut center_call = None;
        let mut center_put = None;
        for call in &calls {
            if let Some(put) = puts
                .iter()
                .find(|p| p.strike == call.strike && p.qty.signum() == call.qty.signum())
            {
                center_call = Some(*call);
                center_put = Some(*put);
                break;
            }
        }

        let (center_call, center_put) = (center_call?, center_put?);
        if center_call.qty.abs() != center_put.qty.abs() {
            return None;
        }

        let center_strike = center_call.strike;
        let wing_call = calls.iter().find(|c| c.strike != center_strike)?;
        let wing_put = puts.iter().find(|p| p.strike != center_strike)?;

        let wing_width_call = (wing_call.strike - center_strike).abs();
        let wing_width_put = (center_strike - wing_put.strike).abs();
        let wing_width = wing_width_call.max(wing_width_put);
        if wing_width <= Decimal::ZERO {
            return None;
        }

        let q = center_call.qty;
        if q == 0 || wing_call.qty != -q || wing_put.qty != -q {
            return None;
        }

        let net_cost_per_share = legs.iter().fold(Decimal::ZERO, |acc, leg| {
            acc + Decimal::from(leg.qty.signum()) * leg.mark_premium.value()
        });
        let per_contract = if q < 0 {
            let net_credit = PerShare::new((-net_cost_per_share).max(Decimal::ZERO));
            self.calc.iron_butterfly_margin(
                net_credit.to_per_contract(),
                PerShare::new(wing_width).to_per_contract(),
            )
        } else {
            let net_debit = PerShare::new(net_cost_per_share.max(Decimal::ZERO));
            self.calc.debit_spread_margin(net_debit.to_per_contract())
        };

        Some(per_contract.value() * Decimal::from(q.unsigned_abs()))
    }

    fn short_strangle_margin(&self, legs: &[OptionLegInput], spot: Decimal) -> Option<Decimal> {
        if legs.len() != 2 {
            return None;
        }

        let call = legs.iter().find(|l| matches!(l.right, OptionRight::Call))?;
        let put = legs.iter().find(|l| matches!(l.right, OptionRight::Put))?;

        if call.expiry != put.expiry || call.strike == put.strike {
            return None;
        }
        if call.qty >= 0 || put.qty >= 0 || call.qty.abs() != put.qty.abs() {
            return None;
        }

        let qty = Decimal::from(call.qty.unsigned_abs());
        let call_premium = call.mark_premium.abs();
        let put_premium = put.mark_premium.abs();
        let per_share = self.calc.short_strangle_margin(
            call_premium,
            put_premium,
            spot,
            call.strike,
            put.strike,
        );

        Some(per_share.to_per_contract().value() * qty)
    }

    fn vertical_spread_margin(&self, legs: &[OptionLegInput]) -> Option<Decimal> {
        if legs.len() != 2 {
            return None;
        }

        let left = &legs[0];
        let right = &legs[1];
        if left.right != right.right || left.expiry != right.expiry || left.strike == right.strike {
            return None;
        }
        if left.qty.signum() == 0
            || right.qty.signum() == 0
            || left.qty.signum() == right.qty.signum()
        {
            return None;
        }
        if left.qty.abs() != right.qty.abs() {
            return None;
        }

        let (long_leg, short_leg) = if left.qty > 0 {
            (left, right)
        } else {
            (right, left)
        };
        let is_credit = match short_leg.right {
            OptionRight::Call => short_leg.strike < long_leg.strike,
            OptionRight::Put => short_leg.strike > long_leg.strike,
        };
        let width = (long_leg.strike - short_leg.strike).abs();
        let net_premium = long_leg.mark_premium - short_leg.mark_premium;
        let per_contract = if is_credit {
            PerShare::new(width).to_per_contract()
        } else {
            self.calc.debit_spread_margin(net_premium.to_per_contract())
        };
        let qty = Decimal::from(left.qty.unsigned_abs());

        Some(per_contract.value() * qty)
    }

    fn standard_butterfly_margin(&self, legs: &[OptionLegInput]) -> Option<Decimal> {
        if legs.len() != 4 {
            return None;
        }

        let first = &legs[0];
        if !legs
            .iter()
            .all(|l| l.expiry == first.expiry && l.right == first.right)
        {
            return None;
        }

        let mut sorted: Vec<&OptionLegInput> = legs.iter().collect();
        sorted.sort_by_key(|l| l.strike);
        if !(sorted[0].strike < sorted[1].strike
            && sorted[1].strike == sorted[2].strike
            && sorted[2].strike < sorted[3].strike)
        {
            return None;
        }
        let q = sorted[0].qty;
        if q == 0 || sorted[1].qty != -q || sorted[2].qty != -q || sorted[3].qty != q {
            return None;
        }

        let net_cost_per_share = sorted.iter().fold(Decimal::ZERO, |acc, leg| {
            acc + Decimal::from(leg.qty.signum()) * leg.mark_premium.value()
        });
        let breakpoints = [
            Decimal::ZERO,
            sorted[0].strike,
            sorted[1].strike,
            sorted[3].strike,
        ];
        let min_pnl = breakpoints
            .into_iter()
            .map(|s| {
                let terminal_value = sorted.iter().fold(Decimal::ZERO, |acc, leg| {
                    let intrinsic = match leg.right {
                        OptionRight::Call => (s - leg.strike).max(Decimal::ZERO),
                        OptionRight::Put => (leg.strike - s).max(Decimal::ZERO),
                    };
                    acc + Decimal::from(leg.qty.signum()) * intrinsic
                });
                terminal_value - net_cost_per_share
            })
            .min()?;

        let max_loss_per_share = (-min_pnl).max(Decimal::ZERO);
        let qty = Decimal::from(q.unsigned_abs());
        Some(PerShare::new(max_loss_per_share).to_per_contract().value() * qty)
    }

    fn condor_margin(&self, legs: &[OptionLegInput]) -> Option<Decimal> {
        if legs.len() != 4 {
            return None;
        }

        let first = &legs[0];
        if !legs
            .iter()
            .all(|l| l.expiry == first.expiry && l.right == first.right)
        {
            return None;
        }

        let mut sorted: Vec<&OptionLegInput> = legs.iter().collect();
        sorted.sort_by_key(|l| l.strike);
        if !(sorted[0].strike < sorted[1].strike
            && sorted[1].strike < sorted[2].strike
            && sorted[2].strike < sorted[3].strike)
        {
            return None;
        }

        let q = sorted[0].qty;
        if q == 0 || sorted[1].qty != -q || sorted[2].qty != -q || sorted[3].qty != q {
            return None;
        }

        let net_cost_per_share = sorted.iter().fold(Decimal::ZERO, |acc, leg| {
            acc + Decimal::from(leg.qty.signum()) * leg.mark_premium.value()
        });
        let breakpoints = [
            Decimal::ZERO,
            sorted[0].strike,
            sorted[1].strike,
            sorted[2].strike,
            sorted[3].strike,
        ];
        let min_pnl = breakpoints
            .into_iter()
            .map(|s| {
                let terminal_value = sorted.iter().fold(Decimal::ZERO, |acc, leg| {
                    let intrinsic = match leg.right {
                        OptionRight::Call => (s - leg.strike).max(Decimal::ZERO),
                        OptionRight::Put => (leg.strike - s).max(Decimal::ZERO),
                    };
                    acc + Decimal::from(leg.qty.signum()) * intrinsic
                });
                terminal_value - net_cost_per_share
            })
            .min()?;

        let max_loss_per_share = (-min_pnl).max(Decimal::ZERO);
        let qty = Decimal::from(q.unsigned_abs());
        Some(PerShare::new(max_loss_per_share).to_per_contract().value() * qty)
    }

    fn iron_condor_margin(&self, legs: &[OptionLegInput]) -> Option<Decimal> {
        if legs.len() != 4 {
            return None;
        }

        let expiry = legs.first()?.expiry;
        if !legs.iter().all(|l| l.expiry == expiry) {
            return None;
        }

        let mut puts: Vec<&OptionLegInput> = legs
            .iter()
            .filter(|l| matches!(l.right, OptionRight::Put))
            .collect();
        let mut calls: Vec<&OptionLegInput> = legs
            .iter()
            .filter(|l| matches!(l.right, OptionRight::Call))
            .collect();
        if puts.len() != 2 || calls.len() != 2 {
            return None;
        }

        puts.sort_by_key(|l| l.strike);
        calls.sort_by_key(|l| l.strike);
        let [p_low, p_high] = [puts[0], puts[1]];
        let [c_low, c_high] = [calls[0], calls[1]];
        if !(p_low.strike < p_high.strike
            && p_high.strike < c_low.strike
            && c_low.strike < c_high.strike)
        {
            return None;
        }

        let q = p_low.qty;
        if q == 0 || p_high.qty != -q || c_low.qty != -q || c_high.qty != q {
            return None;
        }

        let net_cost_per_share = legs.iter().fold(Decimal::ZERO, |acc, leg| {
            acc + Decimal::from(leg.qty.signum()) * leg.mark_premium.value()
        });
        let put_wing = p_high.strike - p_low.strike;
        let call_wing = c_high.strike - c_low.strike;
        let per_contract = |per_share: Decimal| PerShare::new(per_share).to_per_contract();
        let margin = if q > 0 {
            self.calc.iron_condor_margin(
                per_contract((-net_cost_per_share).max(Decimal::ZERO)),
                per_contract(put_wing),
                per_contract(call_wing),
            )
        } else {
            self.calc
                .debit_spread_margin(per_contract(net_cost_per_share.max(Decimal::ZERO)))
        };

        Some(margin.value() * Decimal::from(q.unsigned_abs()))
    }

    fn calendar_spread_margin(&self, legs: &[OptionLegInput], spot: Decimal) -> Option<Decimal> {
        if legs.len() != 2 {
            return None;
        }

        let left = &legs[0];
        let right = &legs[1];
        if left.right != right.right || left.expiry == right.expiry {
            return None;
        }
        if left.qty.signum() == 0
            || right.qty.signum() == 0
            || left.qty.signum() == right.qty.signum()
        {
            return None;
        }
        if left.qty.abs() != right.qty.abs() {
            return None;
        }

        let qty = Decimal::from(left.qty.unsigned_abs());
        let (_front, back) = if left.expiry < right.expiry {
            (left, right)
        } else {
            (right, left)
        };
        let per_share = if back.qty < 0 {
            self.calc.naked_short_equity_margin(
                back.mark_premium.abs(),
                spot,
                back.strike,
                matches!(back.right, OptionRight::Call),
            )
        } else {
            let net_premium = Decimal::from(left.qty.signum()) * left.mark_premium.value()
                + Decimal::from(right.qty.signum()) * right.mark_premium.value();
            PerShare::new(net_premium.abs())
        };

        Some(per_share.to_per_contract().value() * qty)
    }

    fn calendar_straddle_margin(&self, legs: &[OptionLegInput], spot: Decimal) -> Option<Decimal> {
        if legs.len() != 4 {
            return None;
        }

        let mut expiries: Vec<NaiveDate> = legs.iter().map(|l| l.expiry).collect();
        expiries.sort();
        expiries.dedup();
        if expiries.len() != 2 {
            return None;
        }
        let (front_exp, back_exp) = (expiries[0], expiries[1]);
        let front_legs: Vec<&OptionLegInput> =
            legs.iter().filter(|l| l.expiry == front_exp).collect();
        let back_legs: Vec<&OptionLegInput> =
            legs.iter().filter(|l| l.expiry == back_exp).collect();
        if front_legs.len() != 2 || back_legs.len() != 2 {
            return None;
        }

        let qty_abs = legs[0].qty.unsigned_abs();
        if qty_abs == 0 || !legs.iter().all(|l| l.qty.unsigned_abs() == qty_abs) {
            return None;
        }
        let qty = Decimal::from(qty_abs);

        if back_legs.iter().all(|l| l.qty < 0) {
            let call = back_legs
                .iter()
                .find(|l| matches!(l.right, OptionRight::Call))?;
            let put = back_legs
                .iter()
                .find(|l| matches!(l.right, OptionRight::Put))?;
            let call_prem = call.mark_premium.abs();
            let put_prem = put.mark_premium.abs();
            let per_share =
                self.calc
                    .short_strangle_margin(call_prem, put_prem, spot, call.strike, put.strike);
            return Some(per_share.to_per_contract().value() * qty);
        }

        if back_legs.iter().all(|l| l.qty > 0) && front_legs.iter().all(|l| l.qty < 0) {
            let net_premium = legs.iter().fold(Decimal::ZERO, |acc, leg| {
                acc + (Decimal::from(leg.qty.signum()) * leg.mark_premium.value())
            });
            let per_share = PerShare::new(net_premium.abs());
            return Some(per_share.to_per_contract().value() * qty);
        }

        None
    }
}

pub struct RegTStockEngine;

impl StockMarginEngine for RegTStockEngine {
    fn compute(&self, hedge: &HedgeInput, cfg: &StockMarginConfig) -> (Decimal, Decimal) {
        let notional = Decimal::from(hedge.shares.unsigned_abs()) * hedge.spot;

        let (long_rate_i, short_rate_i, long_rate_m, short_rate_m) = match cfg.stock_margin_mode {
            StockMarginMode::Cash => (Decimal::ONE, Decimal::ONE, Decimal::ONE, Decimal::ONE),
            StockMarginMode::RegT => (
                cfg.long_initial_rate,
                cfg.short_initial_rate,
                cfg.long_maint_rate,
                cfg.short_maint_rate,
            ),
        };

        if hedge.shares >= 0 {
            (notional * long_rate_i, notional * long_rate_m)
        } else {
            (notional * short_rate_i, notional * short_rate_m)
        }
    }
}

pub fn margin_engine_for_config(cfg: &MarginConfig) -> Option<Box<dyn MarginEngine>> {
    match cfg.mode {
        MarginMode::Off => None,
        MarginMode::RegT | MarginMode::Cash | MarginMode::PortfolioMargin => {
            let opt: Box<dyn OptionMarginEngine> = match cfg.mode {
                MarginMode::Off => Box::new(OffOptionEngine),
                MarginMode::RegT | MarginMode::Cash | MarginMode::PortfolioMargin => {
                    Box::new(RegTOptionEngine::default())
                }
            };
            let stock: Box<dyn StockMarginEngine> = Box::new(RegTStockEngine);
            Some(Box::new(CompositeMarginEngine::new(opt, stock)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use rust_decimal_macros::dec;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn bpr_inputs(spot: Decimal, option_legs: Vec<OptionLegInput>) -> BprInputs {
        BprInputs {
            ts: Utc.with_ymd_and_hms(2025, 2, 10, 20, 55, 0).unwrap(),
            underlying_symbol: "TEST".to_string(),
            underlying_spot: spot,
            option_legs,
            hedge: None,
        }
    }

    fn opt_leg(
        right: OptionRight,
        strike: Decimal,
        expiry: NaiveDate,
        qty: i32,
        mark_premium: Decimal,
    ) -> OptionLegInput {
        OptionLegInput {
            right,
            strike,
            expiry,
            qty,
            mark_premium: PerShare::new(mark_premium),
        }
    }

    #[test]
    fn reg_t_iron_butterfly_symmetric_asymmetric_and_multi_contract() {
        let engine = RegTOptionEngine::default();
        let exp = ymd(2025, 3, 21);
        // q < 0 is a short (credit) butterfly; net premium is 6/share either way.
        let fly = |put_wing: Decimal, q: i32| {
            vec![
                opt_leg(OptionRight::Put, put_wing, exp, -q, dec!(1)),
                opt_leg(OptionRight::Put, dec!(100), exp, q, dec!(4)),
                opt_leg(OptionRight::Call, dec!(100), exp, q, dec!(4)),
                opt_leg(OptionRight::Call, dec!(110), exp, -q, dec!(1)),
            ]
        };
        let margin = |legs| engine.compute(&bpr_inputs(dec!(100), legs));

        for (put_wing, q, expected) in [
            (dec!(90), -1, dec!(400)),
            (dec!(90), -2, dec!(800)),
            (dec!(85), -1, dec!(900)),
            (dec!(85), -2, dec!(1800)),
            (dec!(90), 1, dec!(600)),
            (dec!(90), 2, dec!(1200)),
        ] {
            assert_eq!(
                margin(fly(put_wing, q)),
                (expected, expected),
                "put_wing={put_wing} q={q}"
            );
        }
    }

    #[test]
    fn reg_t_iron_butterfly_unbalanced_or_zero_quantity_is_not_a_spread() {
        let engine = RegTOptionEngine::default();
        let exp = ymd(2025, 3, 21);
        let fly = |center: i32, wing_call: i32, wing_put: i32| {
            vec![
                opt_leg(OptionRight::Put, dec!(90), exp, wing_put, dec!(1)),
                opt_leg(OptionRight::Put, dec!(100), exp, center, dec!(4)),
                opt_leg(OptionRight::Call, dec!(100), exp, center, dec!(4)),
                opt_leg(OptionRight::Call, dec!(110), exp, wing_call, dec!(1)),
            ]
        };

        assert_eq!(engine.iron_butterfly_margin(&fly(-2, 1, 2)), None);
        assert_eq!(engine.iron_butterfly_margin(&fly(-2, 2, 1)), None);
        assert_eq!(engine.iron_butterfly_margin(&fly(0, 1, 1)), None);
    }

    #[test]
    fn reg_t_vertical_spread_credit_and_debit() {
        let engine = RegTOptionEngine::default();
        let exp = ymd(2025, 3, 21);

        // Bear call credit spread (short 100C, long 110C): width = 10 => $1,000/contract
        let bear_call = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(100), exp, -1, dec!(6)),
                opt_leg(OptionRight::Call, dec!(110), exp, 1, dec!(2)),
            ],
        );
        assert_eq!(engine.compute(&bear_call), (dec!(1000), dec!(1000)));

        // Bull put credit spread (short 100P, long 90P): width = 10 => $1,000/contract
        let bull_put = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Put, dec!(100), exp, -2, dec!(5)),
                opt_leg(OptionRight::Put, dec!(90), exp, 2, dec!(1.5)),
            ],
        );
        assert_eq!(engine.compute(&bull_put), (dec!(2000), dec!(2000)));

        // Bull call debit spread (long 100C, short 110C): debit = 4 => $400/contract
        let bull_call = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(100), exp, 1, dec!(6)),
                opt_leg(OptionRight::Call, dec!(110), exp, -1, dec!(2)),
            ],
        );
        assert_eq!(engine.compute(&bull_call), (dec!(400), dec!(400)));

        // Bear put debit spread (long 100P, short 90P): debit = 3.5 => $350/contract
        let bear_put = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Put, dec!(100), exp, 2, dec!(5)),
                opt_leg(OptionRight::Put, dec!(90), exp, -2, dec!(1.5)),
            ],
        );
        assert_eq!(engine.compute(&bear_put), (dec!(700), dec!(700)));
    }

    #[test]
    fn reg_t_standard_butterfly_symmetric_and_asymmetric() {
        let engine = RegTOptionEngine::default();
        let exp = ymd(2025, 3, 21);

        // Symmetric long call butterfly (90/100/110), debit = 2 => max_loss = $200
        let sym_long = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(90), exp, 1, dec!(12)),
                opt_leg(OptionRight::Call, dec!(100), exp, -1, dec!(6)),
                opt_leg(OptionRight::Call, dec!(100), exp, -1, dec!(6)),
                opt_leg(OptionRight::Call, dec!(110), exp, 1, dec!(2)),
            ],
        );
        assert_eq!(engine.compute(&sym_long), (dec!(200), dec!(200)));

        // Asymmetric broken-wing long call butterfly (90/100/115), debit = 2
        // At S=115: (115-90) - 2*(115-100) = -5 => min PnL = -7 => $700
        let asym_long = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(90), exp, 1, dec!(12)),
                opt_leg(OptionRight::Call, dec!(100), exp, -1, dec!(6)),
                opt_leg(OptionRight::Call, dec!(100), exp, -1, dec!(6)),
                opt_leg(OptionRight::Call, dec!(115), exp, 1, dec!(2)),
            ],
        );
        assert_eq!(engine.compute(&asym_long), (dec!(700), dec!(700)));

        // Asymmetric short put butterfly (90/100/115), credit = 4
        // At S=100: -15 - (-4) = -11 => $1,100
        let asym_short = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Put, dec!(90), exp, -1, dec!(2)),
                opt_leg(OptionRight::Put, dec!(100), exp, 1, dec!(6)),
                opt_leg(OptionRight::Put, dec!(100), exp, 1, dec!(6)),
                opt_leg(OptionRight::Put, dec!(115), exp, -1, dec!(14)),
            ],
        );
        assert_eq!(engine.compute(&asym_short), (dec!(1100), dec!(1100)));
    }

    #[test]
    fn reg_t_short_strangle_and_short_calendars() {
        let engine = RegTOptionEngine::default();
        let front = ymd(2025, 2, 21);
        let back = ymd(2025, 3, 21);

        // Short strangle: spot 100, short 110C @ 2, short 90P @ 3
        // Call naked = max(2 + 20 - 10, 10 + 2) = 12 => 12 + 3 = 15
        // Put naked  = max(3 + 20 - 10, 10 + 3) = 13 => 13 + 2 = 15
        let short_strangle = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(110), back, -1, dec!(2)),
                opt_leg(OptionRight::Put, dec!(90), back, -1, dec!(3)),
            ],
        );
        assert_eq!(engine.compute(&short_strangle), (dec!(1500), dec!(1500)));

        // Short call calendar (long front 100C @ 2, short back 100C @ 5) => credit is $3,
        // NOT $300 margin! Naked margin on short back 100C @ 5 with spot 100 = 25 => $2,500
        let short_cal = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(100), front, 1, dec!(2)),
                opt_leg(OptionRight::Call, dec!(100), back, -1, dec!(5)),
            ],
        );
        assert_eq!(engine.compute(&short_cal), (dec!(2500), dec!(2500)));

        // Long call calendar unchanged (debit = $3, qty = 2 => $600, not $1,200)
        let long_cal = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(100), front, -2, dec!(2)),
                opt_leg(OptionRight::Call, dec!(100), back, 2, dec!(5)),
            ],
        );
        assert_eq!(engine.compute(&long_cal), (dec!(600), dec!(600)));

        // Short calendar straddle: naked straddle margin on short back 100C @ 5 / 100P @ 4
        // call_naked = 25 => 25 + 4 = 29; put_naked = 24 => 24 + 5 = 29 => $2,900
        let short_cal_straddle = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(100), front, 1, dec!(2)),
                opt_leg(OptionRight::Put, dec!(100), front, 1, dec!(2)),
                opt_leg(OptionRight::Call, dec!(100), back, -1, dec!(5)),
                opt_leg(OptionRight::Put, dec!(100), back, -1, dec!(4)),
            ],
        );
        assert_eq!(
            engine.compute(&short_cal_straddle),
            (dec!(2900), dec!(2900))
        );

        // Long calendar straddle unchanged (debit = 5 => $500 * 2 = $1,000)
        let long_cal_straddle = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(100), front, -2, dec!(2)),
                opt_leg(OptionRight::Put, dec!(100), front, -2, dec!(2)),
                opt_leg(OptionRight::Call, dec!(100), back, 2, dec!(5)),
                opt_leg(OptionRight::Put, dec!(100), back, 2, dec!(4)),
            ],
        );
        assert_eq!(engine.compute(&long_cal_straddle), (dec!(1000), dec!(1000)));
    }

    #[test]
    fn reg_t_condor_symmetric_asymmetric_and_multi_contract() {
        let engine = RegTOptionEngine::default();
        let exp = ymd(2025, 3, 21);

        // Symmetric long call condor (90/95/105/110), debit = 2 => $200 (qty=1), $400 (qty=2)
        let sym_long_1 = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(90), exp, 1, dec!(12)),
                opt_leg(OptionRight::Call, dec!(95), exp, -1, dec!(8)),
                opt_leg(OptionRight::Call, dec!(105), exp, -1, dec!(3)),
                opt_leg(OptionRight::Call, dec!(110), exp, 1, dec!(1)),
            ],
        );
        assert_eq!(engine.compute(&sym_long_1), (dec!(200), dec!(200)));

        let sym_long_2 = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(90), exp, 2, dec!(12)),
                opt_leg(OptionRight::Call, dec!(95), exp, -2, dec!(8)),
                opt_leg(OptionRight::Call, dec!(105), exp, -2, dec!(3)),
                opt_leg(OptionRight::Call, dec!(110), exp, 2, dec!(1)),
            ],
        );
        assert_eq!(engine.compute(&sym_long_2), (dec!(400), dec!(400)));

        // Asymmetric broken-wing long call condor (85/95/105/120), debit = 3
        // At S=120: (120-85) - (120-95) - (120-105) + 0 = 35 - 25 - 15 = -5 => min PnL = -8 => $800
        let asym_long = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(85), exp, 1, dec!(16)),
                opt_leg(OptionRight::Call, dec!(95), exp, -1, dec!(8)),
                opt_leg(OptionRight::Call, dec!(105), exp, -1, dec!(6)),
                opt_leg(OptionRight::Call, dec!(120), exp, 1, dec!(1)),
            ],
        );
        assert_eq!(engine.compute(&asym_long), (dec!(800), dec!(800)));

        // Asymmetric short call condor (85/95/105/120), credit = 3
        // At S=95..105: -10 - (-3) = -7 => $700; at S=120: +5 - (-3) = +8
        let asym_short_call_1 = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(85), exp, -1, dec!(16)),
                opt_leg(OptionRight::Call, dec!(95), exp, 1, dec!(8)),
                opt_leg(OptionRight::Call, dec!(105), exp, 1, dec!(6)),
                opt_leg(OptionRight::Call, dec!(120), exp, -1, dec!(1)),
            ],
        );
        assert_eq!(engine.compute(&asym_short_call_1), (dec!(700), dec!(700)));

        // Asymmetric short call condor (80/95/105/115), credit = 3, qty = 2
        // Lower wing = 15, upper wing = 10 => at S=95..105: -15 - (-3) = -12 => $2,400
        let asym_short_call_2 = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Call, dec!(80), exp, -2, dec!(20)),
                opt_leg(OptionRight::Call, dec!(95), exp, 2, dec!(10)),
                opt_leg(OptionRight::Call, dec!(105), exp, 2, dec!(8)),
                opt_leg(OptionRight::Call, dec!(115), exp, -2, dec!(1)),
            ],
        );
        assert_eq!(engine.compute(&asym_short_call_2), (dec!(2400), dec!(2400)));

        // Asymmetric short put condor (85/95/105/120), credit = 3
        // At S=95..105: -15 - (-3) = -12 => $1,200
        let asym_short_put = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Put, dec!(85), exp, -1, dec!(1)),
                opt_leg(OptionRight::Put, dec!(95), exp, 1, dec!(6)),
                opt_leg(OptionRight::Put, dec!(105), exp, 1, dec!(8)),
                opt_leg(OptionRight::Put, dec!(120), exp, -1, dec!(16)),
            ],
        );
        assert_eq!(engine.compute(&asym_short_put), (dec!(1200), dec!(1200)));
    }

    #[test]
    fn reg_t_iron_condor_symmetric_asymmetric_and_multi_contract() {
        let engine = RegTOptionEngine::default();
        let exp = ymd(2025, 3, 21);

        // Symmetric short iron condor (90P/95P/105C/110C), credit = 2 => $300 (qty=1), $600 (qty=2)
        let sym_short_1 = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Put, dec!(90), exp, 1, dec!(1)),
                opt_leg(OptionRight::Put, dec!(95), exp, -1, dec!(2)),
                opt_leg(OptionRight::Call, dec!(105), exp, -1, dec!(2)),
                opt_leg(OptionRight::Call, dec!(110), exp, 1, dec!(1)),
            ],
        );
        assert_eq!(engine.compute(&sym_short_1), (dec!(300), dec!(300)));

        let sym_short_2 = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Put, dec!(90), exp, 2, dec!(1)),
                opt_leg(OptionRight::Put, dec!(95), exp, -2, dec!(2)),
                opt_leg(OptionRight::Call, dec!(105), exp, -2, dec!(2)),
                opt_leg(OptionRight::Call, dec!(110), exp, 2, dec!(1)),
            ],
        );
        assert_eq!(engine.compute(&sym_short_2), (dec!(600), dec!(600)));

        // Asymmetric short iron condor (85P/95P/105C/120C), put_wing=10, call_wing=15, credit=3
        // Margin = (15 - 3) * 100 * qty => $1,200 (qty=1), $2,400 (qty=2)
        let asym_short_1 = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Put, dec!(85), exp, 1, dec!(1)),
                opt_leg(OptionRight::Put, dec!(95), exp, -1, dec!(3)),
                opt_leg(OptionRight::Call, dec!(105), exp, -1, dec!(3)),
                opt_leg(OptionRight::Call, dec!(120), exp, 1, dec!(2)),
            ],
        );
        assert_eq!(engine.compute(&asym_short_1), (dec!(1200), dec!(1200)));

        let asym_short_2 = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Put, dec!(85), exp, 2, dec!(1)),
                opt_leg(OptionRight::Put, dec!(95), exp, -2, dec!(3)),
                opt_leg(OptionRight::Call, dec!(105), exp, -2, dec!(3)),
                opt_leg(OptionRight::Call, dec!(120), exp, 2, dec!(2)),
            ],
        );
        assert_eq!(engine.compute(&asym_short_2), (dec!(2400), dec!(2400)));

        // Asymmetric long iron condor (85P/95P/105C/120C), debit = 3 => $300 (qty=1), $600 (qty=2)
        let asym_long_1 = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Put, dec!(85), exp, -1, dec!(1)),
                opt_leg(OptionRight::Put, dec!(95), exp, 1, dec!(3)),
                opt_leg(OptionRight::Call, dec!(105), exp, 1, dec!(3)),
                opt_leg(OptionRight::Call, dec!(120), exp, -1, dec!(2)),
            ],
        );
        assert_eq!(engine.compute(&asym_long_1), (dec!(300), dec!(300)));

        let asym_long_2 = bpr_inputs(
            dec!(100),
            vec![
                opt_leg(OptionRight::Put, dec!(85), exp, -2, dec!(1)),
                opt_leg(OptionRight::Put, dec!(95), exp, 2, dec!(3)),
                opt_leg(OptionRight::Call, dec!(105), exp, 2, dec!(3)),
                opt_leg(OptionRight::Call, dec!(120), exp, -2, dec!(2)),
            ],
        );
        assert_eq!(engine.compute(&asym_long_2), (dec!(600), dec!(600)));
    }

    #[test]
    fn reg_t_condor_and_iron_condor_reject_malformed_legs() {
        let engine = RegTOptionEngine::default();
        let exp = ymd(2025, 3, 21);
        let exp2 = ymd(2025, 4, 18);

        // Collapsed inner strikes (K2 == K3) must not match condor_margin
        let collapsed_condor = vec![
            opt_leg(OptionRight::Call, dec!(90), exp, 1, dec!(12)),
            opt_leg(OptionRight::Call, dec!(100), exp, -1, dec!(6)),
            opt_leg(OptionRight::Call, dec!(100), exp, -1, dec!(6)),
            opt_leg(OptionRight::Call, dec!(110), exp, 1, dec!(2)),
        ];
        assert_eq!(engine.condor_margin(&collapsed_condor), None);

        // Legacy IB (p_high == c_low) must not match iron_condor_margin
        let legacy_ib = vec![
            opt_leg(OptionRight::Put, dec!(90), exp, 1, dec!(1)),
            opt_leg(OptionRight::Put, dec!(100), exp, -1, dec!(4)),
            opt_leg(OptionRight::Call, dec!(100), exp, -1, dec!(4)),
            opt_leg(OptionRight::Call, dec!(110), exp, 1, dec!(1)),
        ];
        assert_eq!(engine.iron_condor_margin(&legacy_ib), None);

        // Mixed expiries, mismatched quantities, and inverted call/put sides rejected
        let mixed_exp = vec![
            opt_leg(OptionRight::Call, dec!(90), exp, 1, dec!(12)),
            opt_leg(OptionRight::Call, dec!(95), exp, -1, dec!(8)),
            opt_leg(OptionRight::Call, dec!(105), exp, -1, dec!(3)),
            opt_leg(OptionRight::Call, dec!(110), exp2, 1, dec!(1)),
        ];
        assert_eq!(engine.condor_margin(&mixed_exp), None);

        let mismatched_qty = vec![
            opt_leg(OptionRight::Put, dec!(90), exp, 1, dec!(1)),
            opt_leg(OptionRight::Put, dec!(95), exp, -2, dec!(2)),
            opt_leg(OptionRight::Call, dec!(105), exp, -1, dec!(2)),
            opt_leg(OptionRight::Call, dec!(110), exp, 1, dec!(1)),
        ];
        assert_eq!(engine.iron_condor_margin(&mismatched_qty), None);

        let inverted_ic = vec![
            opt_leg(OptionRight::Call, dec!(90), exp, 1, dec!(1)),
            opt_leg(OptionRight::Call, dec!(95), exp, -1, dec!(2)),
            opt_leg(OptionRight::Put, dec!(105), exp, -1, dec!(2)),
            opt_leg(OptionRight::Put, dec!(110), exp, 1, dec!(1)),
        ];
        assert_eq!(engine.iron_condor_margin(&inverted_ic), None);
    }
}
