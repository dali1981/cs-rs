//! Typed failures of the portfolio and evaluation stages.

/// Why a portfolio or evaluation stage could not run.
use rust_decimal::Decimal;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PortfolioError {
    #[error("invalid portfolio configuration: {0}")]
    InvalidConfig(String),
    #[error("invalid portfolio input: {0}")]
    InvalidInput(String),
    #[error("duplicate trade_id '{trade_id}' in {context}")]
    DuplicateTradeId {
        trade_id: String,
        context: &'static str,
    },
    #[error("duplicate strategy_id '{strategy_id}' in PortfolioAllocator")]
    DuplicateStrategyId { strategy_id: String },
    #[error("mixed {field} in stream: expected '{expected}', found '{found}'")]
    MixedIdentity {
        field: &'static str,
        expected: String,
        found: String,
    },
    #[error("missing required field '{field}' for trade '{trade_id}'")]
    MissingRequiredField {
        field: &'static str,
        trade_id: String,
    },
    #[error("cost/sizing error: {0}")]
    CostModel(String),
    #[error("portfolio optimization error: {0}")]
    Optimization(String),
    #[error("numeric overflow in {context}")]
    NumericOverflow { context: &'static str },
}

impl From<cs_portfolio_math::PortfolioMathError> for PortfolioError {
    fn from(err: cs_portfolio_math::PortfolioMathError) -> Self {
        Self::Optimization(err.to_string())
    }
}

/// Checked money conversion: an unrepresentable amount is an error, not zero.
pub(crate) fn money_f64(value: Decimal, context: &'static str) -> Result<f64, PortfolioError> {
    cs_domain::decimal_to_f64(value).ok_or(PortfolioError::NumericOverflow { context })
}

/// Checked float-to-Decimal conversion: a non-finite or out-of-range value is an error, not zero.
pub(crate) fn decimal_from_f64(
    value: f64,
    context: &'static str,
) -> Result<Decimal, PortfolioError> {
    if !value.is_finite() {
        return Err(PortfolioError::NumericOverflow { context });
    }
    Decimal::try_from(value).map_err(|_| PortfolioError::NumericOverflow { context })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_from_f64_rejects_non_finite_and_overflow() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e30] {
            assert_eq!(
                decimal_from_f64(bad, "ctx"),
                Err(PortfolioError::NumericOverflow { context: "ctx" })
            );
        }
        assert_eq!(decimal_from_f64(0.0, "ctx"), Ok(Decimal::ZERO));
        assert_eq!(decimal_from_f64(1.0, "ctx"), Ok(Decimal::ONE));
        assert_eq!(decimal_from_f64(1234.5, "ctx"), Ok(Decimal::new(12345, 1)));
    }
}
