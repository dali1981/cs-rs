use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::value_objects::*;

mod results;
pub use results::*;

/// Cost summary for a trade (encapsulates all cost-related information)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CostSummary {
    /// Detailed trading cost breakdown (slippage + commission)
    pub costs: crate::TradingCost,
    /// Gross P&L before costs were deducted
    pub gross_pnl: Decimal,
}

impl CostSummary {
    /// Create a new cost summary
    pub fn new(costs: crate::TradingCost, gross_pnl: Decimal) -> Self {
        Self { costs, gross_pnl }
    }

    /// Net P&L after costs (gross_pnl - total costs)
    pub fn net_pnl(&self) -> Decimal {
        self.gross_pnl - self.costs.total
    }
}

// Submodule for rolling results
pub mod rolling_result;
pub use rolling_result::{RollPeriod, RollReason, RollingResult};

// RollableTrade trait implementations
pub mod rollable_impls;

// HasAccounting trait implementations for trade results
pub mod accounting_impls;

// HasTradingCost trait implementations for trade results
pub mod cost_impls;

// Unified structured trade entities and results
pub mod structured_result;
pub mod structured_trade;
pub use structured_result::{LegExecutionRecord, StructuredTradeResult};
pub use structured_trade::{StandardButterfly, StructuredTrade, VerticalSpread};

// Result fixtures shared by unit tests across the crate
#[cfg(test)]
pub(crate) mod test_fixtures;

/// Earnings event for a symbol
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EarningsEvent {
    pub symbol: String,
    pub earnings_date: NaiveDate,
    pub earnings_time: EarningsTime,
    pub company_name: Option<String>,
    pub eps_forecast: Option<Decimal>,
    pub market_cap: Option<u64>,
}

impl EarningsEvent {
    pub fn new(symbol: String, earnings_date: NaiveDate, earnings_time: EarningsTime) -> Self {
        Self {
            symbol,
            earnings_date,
            earnings_time,
            company_name: None,
            eps_forecast: None,
            market_cap: None,
        }
    }

    pub fn with_market_cap(mut self, market_cap: u64) -> Self {
        self.market_cap = Some(market_cap);
        self
    }

    pub fn with_company_name(mut self, name: String) -> Self {
        self.company_name = Some(name);
        self
    }
}

/// Single option leg
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionLeg {
    pub symbol: String,
    pub strike: Strike,
    pub expiration: NaiveDate,
    pub option_type: CallPut,
}

impl OptionLeg {
    pub fn new(
        symbol: String,
        strike: Strike,
        expiration: NaiveDate,
        option_type: CallPut,
    ) -> Self {
        Self {
            symbol,
            strike,
            expiration,
            option_type,
        }
    }

    /// Generate OCC ticker (e.g., "O:AAPL250117C00180000")
    pub fn occ_ticker(&self) -> String {
        let opt_char = match self.option_type {
            CallPut::Call => 'C',
            CallPut::Put => 'P',
        };
        // Convert strike to cents (multiply by 1000 for OCC format)
        let strike_millis = self.strike.value() * Decimal::from(1000);
        // Round to nearest integer and convert
        let strike_int = strike_millis
            .round()
            .to_string()
            .split('.')
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        format!(
            "O:{}{}{}{:08}",
            self.symbol,
            self.expiration.format("%y%m%d"),
            opt_char,
            strike_int
        )
    }

    /// Days to expiry from given date
    pub fn dte(&self, from: NaiveDate) -> i32 {
        (self.expiration - from).num_days() as i32
    }
}

/// Calendar spread = short near-term + long far-term
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarSpread {
    pub short_leg: OptionLeg,
    pub long_leg: OptionLeg,
}

impl CalendarSpread {
    pub fn new(short: OptionLeg, long: OptionLeg) -> Result<Self, ValidationError> {
        if short.symbol != long.symbol {
            return Err(ValidationError::SymbolMismatch(
                short.symbol.clone(),
                long.symbol.clone(),
            ));
        }
        if short.option_type != long.option_type {
            return Err(ValidationError::OptionTypeMismatch {
                short: format!("{:?}", short.option_type),
                long: format!("{:?}", long.option_type),
            });
        }
        if short.expiration >= long.expiration {
            return Err(ValidationError::ExpirationMismatch {
                short: short.expiration,
                long: long.expiration,
            });
        }
        Ok(Self {
            short_leg: short,
            long_leg: long,
        })
    }

    pub fn symbol(&self) -> &str {
        &self.short_leg.symbol
    }
    pub fn strike(&self) -> Strike {
        self.short_leg.strike
    }
    pub fn option_type(&self) -> CallPut {
        self.short_leg.option_type
    }
    pub fn short_expiry(&self) -> NaiveDate {
        self.short_leg.expiration
    }
    pub fn long_expiry(&self) -> NaiveDate {
        self.long_leg.expiration
    }
}

/// Iron butterfly = short ATM straddle + long OTM wings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IronButterfly {
    pub short_call: OptionLeg,
    pub short_put: OptionLeg,
    pub long_call: OptionLeg,
    pub long_put: OptionLeg,
}

/// Straddle trade direction (for result serialization)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum StraddleDirection {
    #[default]
    Long,
    Short,
}

/// Trait for straddle trades (long or short)
pub trait StraddleTrade: crate::trade::CompositeTrade + Send + Sync {
    /// Get the call leg
    fn call_leg(&self) -> &OptionLeg;
    /// Get the put leg
    fn put_leg(&self) -> &OptionLeg;
    /// Get the underlying symbol
    fn symbol(&self) -> &str {
        &self.call_leg().symbol
    }
    /// Get the strike price
    fn strike(&self) -> Strike {
        self.call_leg().strike
    }
    /// Get the expiration date
    fn expiration(&self) -> NaiveDate {
        self.call_leg().expiration
    }
    /// Get days to expiration from a given date
    fn dte(&self, from: NaiveDate) -> i32 {
        (self.expiration() - from).num_days() as i32
    }
    /// Get the direction of this straddle
    fn direction(&self) -> StraddleDirection;
}

/// Shared validation for straddle legs
fn validate_straddle_legs(
    call_leg: &OptionLeg,
    put_leg: &OptionLeg,
) -> Result<(), ValidationError> {
    // Validate same symbol
    if call_leg.symbol != put_leg.symbol {
        return Err(ValidationError::SymbolMismatch(
            call_leg.symbol.clone(),
            put_leg.symbol.clone(),
        ));
    }

    // Validate same expiration
    if call_leg.expiration != put_leg.expiration {
        return Err(ValidationError::ExpirationMismatch {
            short: call_leg.expiration,
            long: put_leg.expiration,
        });
    }

    // Validate same strike
    if call_leg.strike != put_leg.strike {
        return Err(ValidationError::StrikeMismatch {
            call: call_leg.strike,
            put: put_leg.strike,
        });
    }

    // Validate option types
    if call_leg.option_type != CallPut::Call {
        return Err(ValidationError::InvalidOptionType(
            "Call leg must be a Call".to_string(),
        ));
    }
    if put_leg.option_type != CallPut::Put {
        return Err(ValidationError::InvalidOptionType(
            "Put leg must be a Put".to_string(),
        ));
    }

    Ok(())
}

/// Long straddle = long ATM call + long ATM put
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LongStraddle {
    pub call_leg: OptionLeg,
    pub put_leg: OptionLeg,
}

/// Short straddle = short ATM call + short ATM put
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortStraddle {
    pub call_leg: OptionLeg,
    pub put_leg: OptionLeg,
}

/// Iron butterfly trade direction (for result serialization)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum IronButterflyDirection {
    /// Short iron butterfly: sell ATM straddle, buy OTM wings (credit)
    #[default]
    Short,
    /// Long iron butterfly: buy ATM straddle, sell OTM wings (debit)
    Long,
}

/// Trait for iron butterfly trades (short or long)
pub trait IronButterflyTrade: crate::trade::CompositeTrade + Send + Sync {
    /// Get the center call leg
    fn center_call(&self) -> &OptionLeg;
    /// Get the center put leg
    fn center_put(&self) -> &OptionLeg;
    /// Get the upper wing (call at higher strike)
    fn upper_wing(&self) -> &OptionLeg;
    /// Get the lower wing (put at lower strike)
    fn lower_wing(&self) -> &OptionLeg;
    /// Get the underlying symbol
    fn symbol(&self) -> &str {
        &self.center_call().symbol
    }
    /// Get the center strike price
    fn center_strike(&self) -> Strike {
        self.center_call().strike
    }
    /// Get the upper strike price
    fn upper_strike(&self) -> Strike {
        self.upper_wing().strike
    }
    /// Get the lower strike price
    fn lower_strike(&self) -> Strike {
        self.lower_wing().strike
    }
    /// Get the expiration date
    fn expiration(&self) -> NaiveDate {
        self.center_call().expiration
    }
    /// Get days to expiration from a given date
    fn dte(&self, from: NaiveDate) -> i32 {
        (self.expiration() - from).num_days() as i32
    }
    /// Get the wider wing width (`max(upper - center, center - lower)`).
    fn wing_width(&self) -> Decimal {
        crate::payoff::wider_wing_width(
            self.lower_strike(),
            self.center_strike(),
            self.upper_strike(),
        )
    }
    /// Get the direction of this iron butterfly
    fn direction(&self) -> IronButterflyDirection;
}

/// Long iron butterfly = long ATM straddle + short OTM wings (debit, profits from volatility)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LongIronButterfly {
    /// Long call at center strike
    pub center_call: OptionLeg,
    /// Long put at center strike
    pub center_put: OptionLeg,
    /// Short call at upper strike (wing)
    pub upper_call: OptionLeg,
    /// Short put at lower strike (wing)
    pub lower_put: OptionLeg,
}

impl IronButterfly {
    pub fn new(
        short_call: OptionLeg,
        short_put: OptionLeg,
        long_call: OptionLeg,
        long_put: OptionLeg,
    ) -> Result<Self, ValidationError> {
        // Validate same symbol
        if short_call.symbol != short_put.symbol
            || short_call.symbol != long_call.symbol
            || short_call.symbol != long_put.symbol
        {
            return Err(ValidationError::SymbolMismatch(
                short_call.symbol.clone(),
                short_put.symbol.clone(),
            ));
        }

        // Validate same expiration
        if short_call.expiration != short_put.expiration
            || short_call.expiration != long_call.expiration
            || short_call.expiration != long_put.expiration
        {
            return Err(ValidationError::ExpirationMismatch {
                short: short_call.expiration,
                long: long_call.expiration,
            });
        }

        // Validate center strikes match
        if short_call.strike != short_put.strike {
            return Err(ValidationError::StrikeMismatch {
                call: short_call.strike,
                put: short_put.strike,
            });
        }

        // Validate wing strikes
        if long_call.strike <= short_call.strike {
            return Err(ValidationError::InvalidStrikeOrder(
                "Long call strike must be > short call strike".to_string(),
            ));
        }
        if long_put.strike >= short_put.strike {
            return Err(ValidationError::InvalidStrikeOrder(
                "Long put strike must be < short put strike".to_string(),
            ));
        }

        // Validate option types
        if short_call.option_type != CallPut::Call {
            return Err(ValidationError::InvalidOptionType(
                "Short call must be a Call".to_string(),
            ));
        }
        if short_put.option_type != CallPut::Put {
            return Err(ValidationError::InvalidOptionType(
                "Short put must be a Put".to_string(),
            ));
        }
        if long_call.option_type != CallPut::Call {
            return Err(ValidationError::InvalidOptionType(
                "Long call must be a Call".to_string(),
            ));
        }
        if long_put.option_type != CallPut::Put {
            return Err(ValidationError::InvalidOptionType(
                "Long put must be a Put".to_string(),
            ));
        }

        Ok(Self {
            short_call,
            short_put,
            long_call,
            long_put,
        })
    }

    pub fn symbol(&self) -> &str {
        &self.short_call.symbol
    }

    pub fn center_strike(&self) -> Strike {
        self.short_call.strike
    }

    pub fn upper_strike(&self) -> Strike {
        self.long_call.strike
    }

    pub fn lower_strike(&self) -> Strike {
        self.long_put.strike
    }

    pub fn expiration(&self) -> NaiveDate {
        self.short_call.expiration
    }

    pub fn dte(&self, from: NaiveDate) -> i32 {
        (self.expiration() - from).num_days() as i32
    }

    /// Wider wing width (`max(upper - center, center - lower)`).
    pub fn wing_width(&self) -> Decimal {
        crate::payoff::wider_wing_width(
            self.lower_strike(),
            self.center_strike(),
            self.upper_strike(),
        )
    }
}

impl IronButterflyTrade for IronButterfly {
    fn center_call(&self) -> &OptionLeg {
        &self.short_call
    }

    fn center_put(&self) -> &OptionLeg {
        &self.short_put
    }

    fn upper_wing(&self) -> &OptionLeg {
        &self.long_call
    }

    fn lower_wing(&self) -> &OptionLeg {
        &self.long_put
    }

    fn direction(&self) -> IronButterflyDirection {
        IronButterflyDirection::Short
    }
}

impl LongIronButterfly {
    pub fn new(
        center_call: OptionLeg,
        center_put: OptionLeg,
        upper_call: OptionLeg,
        lower_put: OptionLeg,
    ) -> Result<Self, ValidationError> {
        // Validate same symbol
        if center_call.symbol != center_put.symbol
            || center_call.symbol != upper_call.symbol
            || center_call.symbol != lower_put.symbol
        {
            return Err(ValidationError::SymbolMismatch(
                center_call.symbol.clone(),
                center_put.symbol.clone(),
            ));
        }

        // Validate same expiration
        if center_call.expiration != center_put.expiration
            || center_call.expiration != upper_call.expiration
            || center_call.expiration != lower_put.expiration
        {
            return Err(ValidationError::ExpirationMismatch {
                short: center_call.expiration,
                long: upper_call.expiration,
            });
        }

        // Validate center strikes match
        if center_call.strike != center_put.strike {
            return Err(ValidationError::StrikeMismatch {
                call: center_call.strike,
                put: center_put.strike,
            });
        }

        // Validate wing strikes
        if upper_call.strike <= center_call.strike {
            return Err(ValidationError::InvalidStrikeOrder(
                "Upper call strike must be > center strike".to_string(),
            ));
        }
        if lower_put.strike >= center_put.strike {
            return Err(ValidationError::InvalidStrikeOrder(
                "Lower put strike must be < center strike".to_string(),
            ));
        }

        // Validate option types
        if center_call.option_type != CallPut::Call {
            return Err(ValidationError::InvalidOptionType(
                "Center call must be a Call".to_string(),
            ));
        }
        if center_put.option_type != CallPut::Put {
            return Err(ValidationError::InvalidOptionType(
                "Center put must be a Put".to_string(),
            ));
        }
        if upper_call.option_type != CallPut::Call {
            return Err(ValidationError::InvalidOptionType(
                "Upper call must be a Call".to_string(),
            ));
        }
        if lower_put.option_type != CallPut::Put {
            return Err(ValidationError::InvalidOptionType(
                "Lower put must be a Put".to_string(),
            ));
        }

        Ok(Self {
            center_call,
            center_put,
            upper_call,
            lower_put,
        })
    }

    pub fn symbol(&self) -> &str {
        &self.center_call.symbol
    }
}

impl IronButterflyTrade for LongIronButterfly {
    fn center_call(&self) -> &OptionLeg {
        &self.center_call
    }

    fn center_put(&self) -> &OptionLeg {
        &self.center_put
    }

    fn upper_wing(&self) -> &OptionLeg {
        &self.upper_call
    }

    fn lower_wing(&self) -> &OptionLeg {
        &self.lower_put
    }

    fn direction(&self) -> IronButterflyDirection {
        IronButterflyDirection::Long
    }
}

impl LongStraddle {
    pub fn new(call_leg: OptionLeg, put_leg: OptionLeg) -> Result<Self, ValidationError> {
        validate_straddle_legs(&call_leg, &put_leg)?;
        Ok(Self { call_leg, put_leg })
    }

    pub fn symbol(&self) -> &str {
        &self.call_leg.symbol
    }

    pub fn strike(&self) -> Strike {
        self.call_leg.strike
    }

    pub fn expiration(&self) -> NaiveDate {
        self.call_leg.expiration
    }

    pub fn dte(&self, from: NaiveDate) -> i32 {
        (self.expiration() - from).num_days() as i32
    }
}

impl StraddleTrade for LongStraddle {
    fn call_leg(&self) -> &OptionLeg {
        &self.call_leg
    }

    fn put_leg(&self) -> &OptionLeg {
        &self.put_leg
    }

    fn direction(&self) -> StraddleDirection {
        StraddleDirection::Long
    }
}

impl ShortStraddle {
    pub fn new(call_leg: OptionLeg, put_leg: OptionLeg) -> Result<Self, ValidationError> {
        validate_straddle_legs(&call_leg, &put_leg)?;
        Ok(Self { call_leg, put_leg })
    }

    pub fn symbol(&self) -> &str {
        &self.call_leg.symbol
    }

    pub fn strike(&self) -> Strike {
        self.call_leg.strike
    }

    pub fn expiration(&self) -> NaiveDate {
        self.call_leg.expiration
    }

    pub fn dte(&self, from: NaiveDate) -> i32 {
        (self.expiration() - from).num_days() as i32
    }
}

impl StraddleTrade for ShortStraddle {
    fn call_leg(&self) -> &OptionLeg {
        &self.call_leg
    }

    fn put_leg(&self) -> &OptionLeg {
        &self.put_leg
    }

    fn direction(&self) -> StraddleDirection {
        StraddleDirection::Short
    }
}

/// Calendar straddle = short near-term straddle + long far-term straddle
/// (two calendar spreads at the same strike - one call, one put)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarStraddle {
    pub short_call: OptionLeg,
    pub short_put: OptionLeg,
    pub long_call: OptionLeg,
    pub long_put: OptionLeg,
}

impl CalendarStraddle {
    pub fn new(
        short_call: OptionLeg,
        short_put: OptionLeg,
        long_call: OptionLeg,
        long_put: OptionLeg,
    ) -> Result<Self, ValidationError> {
        // Validate all symbols match
        if short_call.symbol != short_put.symbol
            || short_call.symbol != long_call.symbol
            || short_call.symbol != long_put.symbol
        {
            return Err(ValidationError::SymbolMismatch(
                short_call.symbol.clone(),
                short_put.symbol.clone(),
            ));
        }

        // Validate short expiration < long expiration
        if short_call.expiration >= long_call.expiration {
            return Err(ValidationError::ExpirationMismatch {
                short: short_call.expiration,
                long: long_call.expiration,
            });
        }

        // Validate short call expiration == short put expiration
        if short_call.expiration != short_put.expiration {
            return Err(ValidationError::ExpirationMismatch {
                short: short_call.expiration,
                long: short_put.expiration,
            });
        }

        // Validate long call expiration == long put expiration
        if long_call.expiration != long_put.expiration {
            return Err(ValidationError::ExpirationMismatch {
                short: long_call.expiration,
                long: long_put.expiration,
            });
        }

        // Validate short strikes match (same strike for straddle)
        if short_call.strike != short_put.strike {
            return Err(ValidationError::StrikeMismatch {
                call: short_call.strike,
                put: short_put.strike,
            });
        }

        // Validate long strikes match (same strike for straddle)
        if long_call.strike != long_put.strike {
            return Err(ValidationError::StrikeMismatch {
                call: long_call.strike,
                put: long_put.strike,
            });
        }

        // Validate option types
        if short_call.option_type != CallPut::Call {
            return Err(ValidationError::InvalidOptionType(
                "Short call must be a Call".to_string(),
            ));
        }
        if short_put.option_type != CallPut::Put {
            return Err(ValidationError::InvalidOptionType(
                "Short put must be a Put".to_string(),
            ));
        }
        if long_call.option_type != CallPut::Call {
            return Err(ValidationError::InvalidOptionType(
                "Long call must be a Call".to_string(),
            ));
        }
        if long_put.option_type != CallPut::Put {
            return Err(ValidationError::InvalidOptionType(
                "Long put must be a Put".to_string(),
            ));
        }

        Ok(Self {
            short_call,
            short_put,
            long_call,
            long_put,
        })
    }

    pub fn symbol(&self) -> &str {
        &self.short_call.symbol
    }

    /// Strike for the short straddle
    pub fn short_strike(&self) -> Strike {
        self.short_call.strike
    }

    /// Strike for the long straddle
    pub fn long_strike(&self) -> Strike {
        self.long_call.strike
    }

    pub fn short_expiry(&self) -> NaiveDate {
        self.short_call.expiration
    }

    pub fn long_expiry(&self) -> NaiveDate {
        self.long_call.expiration
    }

    /// Days to short expiry from given date
    pub fn short_dte(&self, from: NaiveDate) -> i32 {
        (self.short_expiry() - from).num_days() as i32
    }

    /// Days to long expiry from given date
    pub fn long_dte(&self, from: NaiveDate) -> i32 {
        (self.long_expiry() - from).num_days() as i32
    }
}

/// Strangle = 2-leg strategy (sell or buy OTM call + OTM put at same expiration)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Strangle {
    pub call_leg: OptionLeg,
    pub put_leg: OptionLeg,
}

impl Strangle {
    pub fn new(call_leg: OptionLeg, put_leg: OptionLeg) -> Result<Self, ValidationError> {
        // Validate same symbol
        if call_leg.symbol != put_leg.symbol {
            return Err(ValidationError::SymbolMismatch(
                call_leg.symbol.clone(),
                put_leg.symbol.clone(),
            ));
        }

        // Validate same expiration
        if call_leg.expiration != put_leg.expiration {
            return Err(ValidationError::ExpirationMismatch {
                short: call_leg.expiration,
                long: put_leg.expiration,
            });
        }

        // Validate different strikes (call should be higher than put)
        if call_leg.strike <= put_leg.strike {
            return Err(ValidationError::InvalidStrikeOrder(
                "Strangle call strike must be higher than put strike".to_string(),
            ));
        }

        Ok(Self { call_leg, put_leg })
    }

    pub fn expiration(&self) -> NaiveDate {
        self.call_leg.expiration
    }

    pub fn symbol(&self) -> &str {
        &self.call_leg.symbol
    }

    pub fn dte(&self, from: NaiveDate) -> i32 {
        (self.call_leg.expiration - from).num_days() as i32
    }
}

/// Butterfly = 4-leg strategy (2x ATM straddle ± OTM wings, same expiration)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Butterfly {
    pub short_call: OptionLeg,
    pub short_put: OptionLeg,
    pub long_upper_call: OptionLeg,
    pub long_lower_put: OptionLeg,
}

impl Butterfly {
    pub fn new(
        short_call: OptionLeg,
        short_put: OptionLeg,
        long_upper_call: OptionLeg,
        long_lower_put: OptionLeg,
    ) -> Result<Self, ValidationError> {
        // Validate all symbols match
        if short_call.symbol != short_put.symbol
            || short_call.symbol != long_upper_call.symbol
            || short_call.symbol != long_lower_put.symbol
        {
            return Err(ValidationError::SymbolMismatch(
                short_call.symbol.clone(),
                short_put.symbol.clone(),
            ));
        }

        // Validate all expirations match
        if short_call.expiration != short_put.expiration
            || short_call.expiration != long_upper_call.expiration
            || short_call.expiration != long_lower_put.expiration
        {
            return Err(ValidationError::ExpirationMismatch {
                short: short_call.expiration,
                long: long_upper_call.expiration,
            });
        }

        // Validate short strikes match (ATM straddle)
        if short_call.strike != short_put.strike {
            return Err(ValidationError::StrikeMismatch {
                call: short_call.strike,
                put: short_put.strike,
            });
        }

        // Validate wing strikes: call wing should be higher, put wing should be lower
        if long_upper_call.strike <= short_call.strike {
            return Err(ValidationError::InvalidStrikeOrder(
                "Butterfly upper wing strike must be higher than center".to_string(),
            ));
        }

        if long_lower_put.strike >= short_put.strike {
            return Err(ValidationError::InvalidStrikeOrder(
                "Butterfly lower wing strike must be lower than center".to_string(),
            ));
        }

        // Validate symmetric wings
        let center_val: f64 = short_call.strike.value().try_into().unwrap_or(0.0);
        let upper_val: f64 = long_upper_call.strike.value().try_into().unwrap_or(0.0);
        let lower_val: f64 = long_lower_put.strike.value().try_into().unwrap_or(0.0);

        let upper_dist = upper_val - center_val;
        let lower_dist = center_val - lower_val;

        // Allow 5% tolerance
        if (upper_dist - lower_dist).abs() > center_val * 0.05 {
            return Err(ValidationError::InvalidStrikeOrder(
                "Butterfly wings must be symmetric".to_string(),
            ));
        }

        Ok(Self {
            short_call,
            short_put,
            long_upper_call,
            long_lower_put,
        })
    }

    pub fn expiration(&self) -> NaiveDate {
        self.short_call.expiration
    }

    pub fn symbol(&self) -> &str {
        &self.short_call.symbol
    }

    pub fn center_strike(&self) -> Strike {
        self.short_call.strike
    }

    pub fn dte(&self, from: NaiveDate) -> i32 {
        (self.short_call.expiration - from).num_days() as i32
    }
}

/// Condor = 4-leg strategy (1x near ATM straddle ± far wings, same expiration)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Condor {
    pub near_call: OptionLeg,
    pub near_put: OptionLeg,
    pub far_upper_call: OptionLeg,
    pub far_lower_put: OptionLeg,
}

impl Condor {
    pub fn new(
        near_call: OptionLeg,
        near_put: OptionLeg,
        far_upper_call: OptionLeg,
        far_lower_put: OptionLeg,
    ) -> Result<Self, ValidationError> {
        // Validate all symbols match
        if near_call.symbol != near_put.symbol
            || near_call.symbol != far_upper_call.symbol
            || near_call.symbol != far_lower_put.symbol
        {
            return Err(ValidationError::SymbolMismatch(
                near_call.symbol.clone(),
                near_put.symbol.clone(),
            ));
        }

        // Validate all expirations match
        if near_call.expiration != near_put.expiration
            || near_call.expiration != far_upper_call.expiration
            || near_call.expiration != far_lower_put.expiration
        {
            return Err(ValidationError::ExpirationMismatch {
                short: near_call.expiration,
                long: far_upper_call.expiration,
            });
        }

        // Validate near strikes match (ATM straddle)
        if near_call.strike != near_put.strike {
            return Err(ValidationError::StrikeMismatch {
                call: near_call.strike,
                put: near_put.strike,
            });
        }

        // Validate strike ordering: far wings further from center than near
        let _center_val: f64 = near_call.strike.value().try_into().unwrap_or(0.0);
        let near_call_val: f64 = near_call.strike.value().try_into().unwrap_or(0.0);
        let far_call_val: f64 = far_upper_call.strike.value().try_into().unwrap_or(0.0);
        let far_put_val: f64 = far_lower_put.strike.value().try_into().unwrap_or(0.0);
        let near_put_val: f64 = near_put.strike.value().try_into().unwrap_or(0.0);

        if far_call_val <= near_call_val {
            return Err(ValidationError::InvalidStrikeOrder(
                "Condor far call wing must be further from center than near".to_string(),
            ));
        }

        if far_put_val >= near_put_val {
            return Err(ValidationError::InvalidStrikeOrder(
                "Condor far put wing must be further from center than near".to_string(),
            ));
        }

        Ok(Self {
            near_call,
            near_put,
            far_upper_call,
            far_lower_put,
        })
    }

    pub fn expiration(&self) -> NaiveDate {
        self.near_call.expiration
    }

    pub fn symbol(&self) -> &str {
        &self.near_call.symbol
    }

    pub fn center_strike(&self) -> Strike {
        self.near_call.strike
    }

    pub fn dte(&self, from: NaiveDate) -> i32 {
        (self.near_call.expiration - from).num_days() as i32
    }
}

/// IronCondor = 4-leg strategy (2-leg near spread ± 2-leg far wings, same expiration)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IronCondor {
    pub near_call: OptionLeg,
    pub near_put: OptionLeg,
    pub far_upper_call: OptionLeg,
    pub far_lower_put: OptionLeg,
}

impl IronCondor {
    pub fn new(
        near_call: OptionLeg,
        near_put: OptionLeg,
        far_upper_call: OptionLeg,
        far_lower_put: OptionLeg,
    ) -> Result<Self, ValidationError> {
        // Validate all symbols match
        if near_call.symbol != near_put.symbol
            || near_call.symbol != far_upper_call.symbol
            || near_call.symbol != far_lower_put.symbol
        {
            return Err(ValidationError::SymbolMismatch(
                near_call.symbol.clone(),
                near_put.symbol.clone(),
            ));
        }

        // Validate all expirations match
        if near_call.expiration != near_put.expiration
            || near_call.expiration != far_upper_call.expiration
            || near_call.expiration != far_lower_put.expiration
        {
            return Err(ValidationError::ExpirationMismatch {
                short: near_call.expiration,
                long: far_upper_call.expiration,
            });
        }

        // Validate strike ordering: near call < far call, far put < near put
        if near_call.strike >= far_upper_call.strike {
            return Err(ValidationError::InvalidStrikeOrder(
                "IronCondor near call must be lower than far call".to_string(),
            ));
        }

        if far_lower_put.strike >= near_put.strike {
            return Err(ValidationError::InvalidStrikeOrder(
                "IronCondor far put must be lower than near put".to_string(),
            ));
        }

        // Validate spreads are reasonable (far puts lower than near calls)
        if far_lower_put.strike >= near_call.strike {
            return Err(ValidationError::InvalidStrikeOrder(
                "IronCondor far put must be lower than near call".to_string(),
            ));
        }

        Ok(Self {
            near_call,
            near_put,
            far_upper_call,
            far_lower_put,
        })
    }

    pub fn expiration(&self) -> NaiveDate {
        self.near_call.expiration
    }

    pub fn symbol(&self) -> &str {
        &self.near_call.symbol
    }

    pub fn dte(&self, from: NaiveDate) -> i32 {
        (self.near_call.expiration - from).num_days() as i32
    }
}

/// Trade opportunity generated by strategy
#[derive(Debug, Clone)]
pub struct TradeOpportunity {
    pub spread: CalendarSpread,
    pub earnings_event: EarningsEvent,
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub spot_price_at_selection: SpotPrice,
}

// ============================================================================
// CompositeTrade Implementations
// ============================================================================

use crate::trade::{CompositeTrade, LegPosition};

impl CompositeTrade for LongStraddle {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        vec![
            (&self.call_leg, LegPosition::Long),
            (&self.put_leg, LegPosition::Long),
        ]
    }
}

impl CompositeTrade for ShortStraddle {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        vec![
            (&self.call_leg, LegPosition::Short),
            (&self.put_leg, LegPosition::Short),
        ]
    }
}

impl CompositeTrade for CalendarSpread {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        vec![
            (&self.short_leg, LegPosition::Short),
            (&self.long_leg, LegPosition::Long),
        ]
    }
}

impl CompositeTrade for IronButterfly {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        vec![
            (&self.short_call, LegPosition::Short),
            (&self.short_put, LegPosition::Short),
            (&self.long_call, LegPosition::Long),
            (&self.long_put, LegPosition::Long),
        ]
    }
}

impl CompositeTrade for LongIronButterfly {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        // Long iron butterfly: buy center straddle, sell wings
        vec![
            (&self.center_call, LegPosition::Long),
            (&self.center_put, LegPosition::Long),
            (&self.upper_call, LegPosition::Short),
            (&self.lower_put, LegPosition::Short),
        ]
    }
}

impl CompositeTrade for CalendarStraddle {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        vec![
            (&self.short_call, LegPosition::Short),
            (&self.short_put, LegPosition::Short),
            (&self.long_call, LegPosition::Long),
            (&self.long_put, LegPosition::Long),
        ]
    }
}

impl CompositeTrade for Strangle {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        vec![
            (&self.call_leg, LegPosition::Long),
            (&self.put_leg, LegPosition::Long),
        ]
    }
}

impl CompositeTrade for Butterfly {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        vec![
            (&self.short_call, LegPosition::Short),
            (&self.short_put, LegPosition::Short),
            (&self.long_upper_call, LegPosition::Long),
            (&self.long_lower_put, LegPosition::Long),
        ]
    }
}

impl CompositeTrade for Condor {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        vec![
            (&self.near_call, LegPosition::Short),
            (&self.near_put, LegPosition::Short),
            (&self.far_upper_call, LegPosition::Long),
            (&self.far_lower_put, LegPosition::Long),
        ]
    }
}

impl CompositeTrade for IronCondor {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        vec![
            (&self.near_call, LegPosition::Short),
            (&self.near_put, LegPosition::Short),
            (&self.far_upper_call, LegPosition::Long),
            (&self.far_lower_put, LegPosition::Long),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_earnings_event_new() {
        let event = EarningsEvent::new(
            "AAPL".to_string(),
            NaiveDate::from_ymd_opt(2025, 6, 20).unwrap(),
            EarningsTime::AfterMarketClose,
        );

        assert_eq!(event.symbol, "AAPL");
        assert_eq!(event.earnings_time, EarningsTime::AfterMarketClose);
        assert!(event.market_cap.is_none());
    }

    #[test]
    fn test_earnings_event_builder() {
        let event = EarningsEvent::new(
            "AAPL".to_string(),
            NaiveDate::from_ymd_opt(2025, 6, 20).unwrap(),
            EarningsTime::AfterMarketClose,
        )
        .with_market_cap(3_000_000_000_000)
        .with_company_name("Apple Inc.".to_string());

        assert_eq!(event.market_cap, Some(3_000_000_000_000));
        assert_eq!(event.company_name, Some("Apple Inc.".to_string()));
    }

    #[test]
    fn test_option_leg_occ_ticker() {
        let leg = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            CallPut::Call,
        );

        let ticker = leg.occ_ticker();
        assert_eq!(ticker, "O:AAPL250117C00180000");
    }

    #[test]
    fn test_option_leg_occ_ticker_put() {
        let leg = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(1755, 1)).unwrap(), // 175.5
            NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            CallPut::Put,
        );

        let ticker = leg.occ_ticker();
        assert_eq!(ticker, "O:AAPL250117P00175500");
    }

    #[test]
    fn test_option_leg_dte() {
        let leg = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            CallPut::Call,
        );

        let from_date = NaiveDate::from_ymd_opt(2025, 1, 10).unwrap();
        assert_eq!(leg.dte(from_date), 7);
    }

    #[test]
    fn test_calendar_spread_valid() {
        let short = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            CallPut::Call,
        );

        let long = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
            CallPut::Call,
        );

        let spread = CalendarSpread::new(short, long);
        assert!(spread.is_ok());

        let spread = spread.unwrap();
        assert_eq!(spread.symbol(), "AAPL");
        assert_eq!(spread.option_type(), CallPut::Call);
    }

    /// A calendar is one option type across two expirations; a call short leg with a put long
    /// leg is a different structure and used to be accepted
    #[test]
    fn test_calendar_spread_rejects_mixed_option_types() {
        let leg = |expiration, option_type| {
            OptionLeg::new(
                "AAPL".to_string(),
                Strike::new(Decimal::new(180, 0)).unwrap(),
                expiration,
                option_type,
            )
        };
        let (near, far) = (
            NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
        );
        let err =
            CalendarSpread::new(leg(near, CallPut::Call), leg(far, CallPut::Put)).unwrap_err();
        assert!(
            matches!(err, ValidationError::OptionTypeMismatch { .. }),
            "{err}"
        );
        assert!(CalendarSpread::new(leg(near, CallPut::Put), leg(far, CallPut::Put)).is_ok());
    }

    #[test]
    fn test_calendar_spread_symbol_mismatch() {
        let short = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            CallPut::Call,
        );

        let long = OptionLeg::new(
            "GOOGL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
            CallPut::Call,
        );

        let spread = CalendarSpread::new(short, long);
        assert!(spread.is_err());
        assert!(matches!(
            spread.unwrap_err(),
            ValidationError::SymbolMismatch(_, _)
        ));
    }

    #[test]
    fn test_calendar_spread_expiration_mismatch() {
        let short = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
            CallPut::Call,
        );

        let long = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            CallPut::Call,
        );

        let spread = CalendarSpread::new(short, long);
        assert!(spread.is_err());
        assert!(matches!(
            spread.unwrap_err(),
            ValidationError::ExpirationMismatch { .. }
        ));
    }

    #[test]
    fn test_calendar_spread_result_iv_ratio() {
        let result = CalendarSpreadResult {
            symbol: "AAPL".to_string(),
            earnings_date: Some(NaiveDate::from_ymd_opt(2025, 6, 20).unwrap()),
            earnings_time: Some(EarningsTime::AfterMarketClose),
            strike: Strike::new(Decimal::new(180, 0)).unwrap(),
            long_strike: None,
            option_type: CallPut::Call,
            short_expiry: NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            long_expiry: NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
            entry_time: Utc::now(),
            short_entry_price: Decimal::new(5, 0),
            long_entry_price: Decimal::new(6, 0),
            entry_cost: Decimal::new(1, 0),
            exit_time: Utc::now(),
            short_exit_price: Decimal::new(2, 0),
            long_exit_price: Decimal::new(4, 0),
            exit_value: Decimal::new(2, 0),
            entry_surface_time: None,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            pnl: Decimal::new(1, 0),
            pnl_per_contract: Decimal::new(1, 0),
            pnl_pct: Decimal::new(100, 0),
            short_delta: None,
            short_gamma: None,
            short_theta: None,
            short_vega: None,
            long_delta: None,
            long_gamma: None,
            long_theta: None,
            long_vega: None,
            iv_short_entry: Some(0.30),
            iv_long_entry: Some(0.25),
            iv_short_exit: None,
            iv_long_exit: None,
            iv_ratio_entry: Some(1.2),
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 180.0,
            spot_at_exit: 182.0,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
        };

        assert_eq!(result.iv_ratio(), Some(1.2));

        // AAPL-like: 42.09% short, 34.48% long (RS-4.7)
        use crate::trade::TradeResult;
        let result = CalendarSpreadResult {
            iv_short_entry: Some(0.4209),
            iv_long_entry: Some(0.3448),
            ..result
        };
        let entry = result.entry_iv().expect("both entry IVs are known");
        assert_eq!(entry.primary, 0.4209);
        assert!((entry.ratio.unwrap() - 1.2207).abs() < 1e-4);
        assert!(
            result.exit_iv().is_none(),
            "no exit IVs, no exit CompositeIV"
        );
    }

    #[test]
    fn test_calendar_spread_result_is_winner() {
        let mut result = CalendarSpreadResult {
            symbol: "AAPL".to_string(),
            earnings_date: Some(NaiveDate::from_ymd_opt(2025, 6, 20).unwrap()),
            earnings_time: Some(EarningsTime::AfterMarketClose),
            strike: Strike::new(Decimal::new(180, 0)).unwrap(),
            long_strike: None,
            option_type: CallPut::Call,
            short_expiry: NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            long_expiry: NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
            entry_time: Utc::now(),
            short_entry_price: Decimal::new(5, 0),
            long_entry_price: Decimal::new(6, 0),
            entry_cost: Decimal::new(1, 0),
            exit_time: Utc::now(),
            short_exit_price: Decimal::new(2, 0),
            long_exit_price: Decimal::new(4, 0),
            exit_value: Decimal::new(2, 0),
            entry_surface_time: None,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            pnl: Decimal::new(1, 0),
            pnl_per_contract: Decimal::new(1, 0),
            pnl_pct: Decimal::new(100, 0),
            short_delta: None,
            short_gamma: None,
            short_theta: None,
            short_vega: None,
            long_delta: None,
            long_gamma: None,
            long_theta: None,
            long_vega: None,
            iv_short_entry: None,
            iv_long_entry: None,
            iv_short_exit: None,
            iv_long_exit: None,
            iv_ratio_entry: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 180.0,
            spot_at_exit: 182.0,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
        };

        assert!(result.is_winner());

        result.pnl = Decimal::new(-1, 0);
        assert!(!result.is_winner());

        result.pnl = Decimal::new(1, 0);
        result.success = false;
        assert!(!result.is_winner());
    }

    #[test]
    fn test_calendar_straddle_valid() {
        // Nov 2025 dates
        let short_call = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 7).unwrap(), // Near-term
            CallPut::Call,
        );
        let short_put = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 7).unwrap(),
            CallPut::Put,
        );
        let long_call = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 21).unwrap(), // Far-term
            CallPut::Call,
        );
        let long_put = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 21).unwrap(),
            CallPut::Put,
        );

        let straddle = CalendarStraddle::new(short_call, short_put, long_call, long_put);
        assert!(straddle.is_ok());

        let straddle = straddle.unwrap();
        assert_eq!(straddle.symbol(), "AAPL");
        assert_eq!(straddle.short_strike().value(), Decimal::new(180, 0));
        assert_eq!(straddle.long_strike().value(), Decimal::new(180, 0));
        assert_eq!(
            straddle.short_expiry(),
            NaiveDate::from_ymd_opt(2025, 11, 7).unwrap()
        );
        assert_eq!(
            straddle.long_expiry(),
            NaiveDate::from_ymd_opt(2025, 11, 21).unwrap()
        );
    }

    #[test]
    fn test_calendar_straddle_symbol_mismatch() {
        let short_call = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 7).unwrap(),
            CallPut::Call,
        );
        let short_put = OptionLeg::new(
            "GOOGL".to_string(), // Different symbol
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 7).unwrap(),
            CallPut::Put,
        );
        let long_call = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 21).unwrap(),
            CallPut::Call,
        );
        let long_put = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 21).unwrap(),
            CallPut::Put,
        );

        let straddle = CalendarStraddle::new(short_call, short_put, long_call, long_put);
        assert!(straddle.is_err());
        assert!(matches!(
            straddle.unwrap_err(),
            ValidationError::SymbolMismatch(_, _)
        ));
    }

    #[test]
    fn test_calendar_straddle_expiration_mismatch() {
        // Short expiration > long expiration (invalid)
        let short_call = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 21).unwrap(), // Far-term in short position
            CallPut::Call,
        );
        let short_put = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 21).unwrap(),
            CallPut::Put,
        );
        let long_call = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 7).unwrap(), // Near-term in long position
            CallPut::Call,
        );
        let long_put = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 7).unwrap(),
            CallPut::Put,
        );

        let straddle = CalendarStraddle::new(short_call, short_put, long_call, long_put);
        assert!(straddle.is_err());
        assert!(matches!(
            straddle.unwrap_err(),
            ValidationError::ExpirationMismatch { .. }
        ));
    }

    #[test]
    fn test_calendar_straddle_strike_mismatch() {
        // Short call/put have different strikes (invalid)
        let short_call = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 7).unwrap(),
            CallPut::Call,
        );
        let short_put = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(175, 0)).unwrap(), // Different strike
            NaiveDate::from_ymd_opt(2025, 11, 7).unwrap(),
            CallPut::Put,
        );
        let long_call = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 21).unwrap(),
            CallPut::Call,
        );
        let long_put = OptionLeg::new(
            "AAPL".to_string(),
            Strike::new(Decimal::new(180, 0)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 11, 21).unwrap(),
            CallPut::Put,
        );

        let straddle = CalendarStraddle::new(short_call, short_put, long_call, long_put);
        assert!(straddle.is_err());
        assert!(matches!(
            straddle.unwrap_err(),
            ValidationError::StrikeMismatch { .. }
        ));
    }

    #[test]
    fn test_calendar_straddle_result_is_winner() {
        let result = CalendarStraddleResult {
            symbol: "AAPL".to_string(),
            earnings_date: Some(NaiveDate::from_ymd_opt(2025, 11, 6).unwrap()),
            earnings_time: Some(EarningsTime::AfterMarketClose),
            short_strike: Strike::new(Decimal::new(180, 0)).unwrap(),
            long_strike: Strike::new(Decimal::new(180, 0)).unwrap(),
            short_expiry: NaiveDate::from_ymd_opt(2025, 11, 7).unwrap(),
            long_expiry: NaiveDate::from_ymd_opt(2025, 11, 21).unwrap(),
            entry_time: Utc::now(),
            short_call_entry: Decimal::new(3, 0),
            short_put_entry: Decimal::new(3, 0),
            long_call_entry: Decimal::new(5, 0),
            long_put_entry: Decimal::new(5, 0),
            entry_cost: Decimal::new(4, 0), // (5+5) - (3+3) = 4
            exit_time: Utc::now(),
            short_call_exit: Decimal::new(1, 0),
            short_put_exit: Decimal::new(1, 0),
            long_call_exit: Decimal::new(4, 0),
            long_put_exit: Decimal::new(4, 0),
            exit_value: Decimal::new(6, 0), // (4+4) - (1+1) = 6
            entry_surface_time: None,
            entry_leg_sources: LegSources::default(),
            exit_leg_sources: LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            pnl: Decimal::new(2, 0), // 6 - 4 = 2
            pnl_pct: Decimal::new(50, 0),
            net_delta: Some(0.0),
            net_gamma: Some(0.05),
            net_theta: Some(-0.02),
            net_vega: Some(0.10),
            short_iv_entry: Some(0.45),
            long_iv_entry: Some(0.35),
            short_iv_exit: Some(0.25),
            long_iv_exit: Some(0.30),
            iv_ratio_entry: Some(1.29),
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 180.0,
            spot_at_exit: 182.0,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
        };

        assert!(result.is_winner());
        assert_eq!(result.iv_ratio(), Some(0.45 / 0.35));
    }

    #[test]
    fn asymmetric_iron_butterfly_wing_width_uses_wider_wing() {
        use rust_decimal_macros::dec;

        let exp = NaiveDate::from_ymd_opt(2025, 3, 21).unwrap();
        let leg =
            |k: Decimal, opt| OptionLeg::new("TEST".into(), Strike::new(k).unwrap(), exp, opt);
        // Put wing = 100 - 90 = 10, call wing = 105 - 100 = 5 => wider wing is 10.
        let short_ib = IronButterfly::new(
            leg(dec!(100), CallPut::Call),
            leg(dec!(100), CallPut::Put),
            leg(dec!(105), CallPut::Call),
            leg(dec!(90), CallPut::Put),
        )
        .unwrap();
        assert_eq!(short_ib.wing_width(), dec!(10));
        assert_eq!(IronButterflyTrade::wing_width(&short_ib), dec!(10));

        let long_ib = LongIronButterfly::new(
            leg(dec!(100), CallPut::Call),
            leg(dec!(100), CallPut::Put),
            leg(dec!(105), CallPut::Call),
            leg(dec!(90), CallPut::Put),
        )
        .unwrap();
        assert_eq!(IronButterflyTrade::wing_width(&long_ib), dec!(10));
    }
}
