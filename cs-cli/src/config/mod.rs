//! Configuration building from CLI args

mod app;
mod builder;
mod validation;

// Re-export everything from app module
pub use app::*;

// Re-export builders
pub use builder::BacktestConfigBuilder;
pub use validation::validate_run_input;

#[cfg(test)]
mod arg_coverage_tests;
#[cfg(test)]
mod boundary_tests;
