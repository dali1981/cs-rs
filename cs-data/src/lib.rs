//! Shared market-data helpers, custom-file and Parquet earnings repositories, and demo fixtures.
//!
//! Vendor-specific adapters live in their own crates (`cs-data-finq`, `cs-data-ib`,
//! `cs-data-earnings`), wired together in `cs-app` (ADR-0001, ADR-0013).

// Translation layer — non-vendor external → domain mappings live here (ADR-0001)
pub mod mappers;
// Parquet/JSON run artifacts over flat `cs-domain` records
pub mod artifacts;
// Shared DataFrame → domain type converters (reused by demo and finq adapters)
pub mod option_bar_conversions;
pub use mappers::IntoNormalized;

// File-based earnings repositories
pub mod custom_file_earnings;
pub mod earnings_repo;

// Demo repositories (always available)
pub mod demo_repos;

// Re-exports
pub use custom_file_earnings::CustomFileEarningsReader;
pub use earnings_repo::ParquetEarningsRepository;

// Demo re-exports
pub use demo_repos::{
    demo_fixtures_dir, DemoEarningsRepository, DemoEquityRepository, DemoOptionsRepository,
};
