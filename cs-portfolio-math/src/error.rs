//! Typed failures of the portfolio mathematics.

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PortfolioMathError {
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("dimension mismatch: {0}")]
    DimensionMismatch(String),
    #[error("non-finite value: {0}")]
    NonFinite(String),
    #[error("covariance matrix is not positive semi-definite: {0}")]
    NotPositiveSemiDefinite(String),
    #[error("singular linear system: {0}")]
    SingularMatrix(String),
    #[error("infeasible constraint: {0}")]
    InfeasibleConstraint(String),
    #[error("numerical failure: {0}")]
    NumericalFailure(String),
}
