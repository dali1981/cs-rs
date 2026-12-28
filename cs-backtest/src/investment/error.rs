//! Typed failures of the three investment stages.

/// Why an investment stage could not run.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum InvestmentError {
    #[error("invalid investment configuration: {0}")]
    InvalidConfig(String),
    #[error("invalid investment input: {0}")]
    InvalidInput(String),
    #[error("duplicate trade_id '{trade_id}' in {context}")]
    DuplicateTradeId {
        trade_id: String,
        context: &'static str,
    },
    #[error("duplicate sleeve_id '{sleeve_id}' in PortfolioAllocator")]
    DuplicateSleeveId { sleeve_id: String },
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

impl From<cs_investment_math::InvestmentMathError> for InvestmentError {
    fn from(err: cs_investment_math::InvestmentMathError) -> Self {
        Self::Optimization(err.to_string())
    }
}
