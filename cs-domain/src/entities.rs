use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::value_objects::*;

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

// HasAccounting trait implementation for StructuredTradeResult
pub mod accounting_impls;

// HasTradingCost trait implementation for StructuredTradeResult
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
}
