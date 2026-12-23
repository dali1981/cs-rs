//! Configuration building from CLI args

mod app;
mod builder;
#[cfg(feature = "experimental-cli")]
mod campaign_builder;
mod validation;

// Re-export everything from app module
pub use app::*;

// Re-export builders
pub use builder::BacktestConfigBuilder;
#[cfg(feature = "experimental-cli")]
pub use campaign_builder::CampaignConfigBuilder;
pub use validation::validate_run_input;
