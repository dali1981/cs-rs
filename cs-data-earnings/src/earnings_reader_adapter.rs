use async_trait::async_trait;
use chrono::NaiveDate;
use std::path::PathBuf;
use tracing::debug;

use crate::mapper::normalize_earnings_event;
use cs_domain::entities::EarningsEvent as DomainEarningsEvent;
use cs_domain::repositories::{EarningsRepository, RepositoryError};

/// Earnings calendar provider supported by the `earnings-rs` adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EarningsRsProvider {
    Nasdaq,
    TradingView,
    Yahoo,
}

/// Map an `earnings_rs::Error` to a domain `RepositoryError`, preserving
/// missing-data vs IO, storage, and parse failures (R6, APP-08).
fn map_earnings_rs_error(err: earnings_rs::Error) -> RepositoryError {
    match err {
        earnings_rs::Error::NotFound(msg) => RepositoryError::NotFound(msg),
        earnings_rs::Error::FileNotFound(path) => {
            RepositoryError::NotFound(format!("file not found: {}", path.display()))
        }
        earnings_rs::Error::Io(io_err) => RepositoryError::Storage(format!("IO error: {io_err}")),
        earnings_rs::Error::Parquet(msg) => {
            RepositoryError::Storage(format!("parquet error: {msg}"))
        }
        other => RepositoryError::Parse(format!("earnings-rs error: {other}")),
    }
}

fn to_domain_events(
    events: Vec<earnings_rs::EarningsEvent>,
) -> Result<Vec<DomainEarningsEvent>, RepositoryError> {
    events.into_iter().map(normalize_earnings_event).collect()
}

/// Convert an [`EarningsRsProvider`] to an `earnings_rs::DataSource`
pub fn provider_to_earnings_rs(provider: EarningsRsProvider) -> earnings_rs::DataSource {
    match provider {
        EarningsRsProvider::Nasdaq => earnings_rs::DataSource::Nasdaq,
        EarningsRsProvider::TradingView => earnings_rs::DataSource::TradingView,
        EarningsRsProvider::Yahoo => earnings_rs::DataSource::Yahoo,
    }
}

/// Adapter that wraps earnings-rs EarningsReader to implement EarningsRepository
pub struct EarningsReaderAdapter {
    reader: earnings_rs::EarningsReader,
    source: earnings_rs::DataSource,
}

impl EarningsReaderAdapter {
    /// Create a new adapter with the given data directory
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            reader: earnings_rs::EarningsReader::new(data_dir),
            source: earnings_rs::DataSource::TradingView,
        }
    }

    /// Create with custom earnings-rs data source
    pub fn with_source(data_dir: PathBuf, source: earnings_rs::DataSource) -> Self {
        Self {
            reader: earnings_rs::EarningsReader::new(data_dir),
            source,
        }
    }

    /// Create with an adapter-local [`EarningsRsProvider`]
    pub fn with_provider(data_dir: PathBuf, provider: EarningsRsProvider) -> Self {
        Self::with_source(data_dir, provider_to_earnings_rs(provider))
    }
}

#[async_trait]
impl EarningsRepository for EarningsReaderAdapter {
    async fn load_earnings(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
        symbols: Option<&[String]>,
    ) -> Result<Vec<DomainEarningsEvent>, RepositoryError> {
        debug!(
            "Loading earnings: range={} to {}, symbols={:?}, source={:?}",
            start_date, end_date, symbols, self.source
        );

        // Build load options
        let mut options = earnings_rs::LoadOptions::new().source(self.source);

        if let Some(syms) = symbols {
            debug!("Filtering earnings for {} symbols: {:?}", syms.len(), syms);
            options = options.symbols(syms.iter().map(|s| s.as_str()));
        }

        // Load events from earnings-rs
        let events = self
            .reader
            .load_range(start_date, end_date, Some(options))
            .map_err(map_earnings_rs_error)?;

        debug!("earnings-rs returned {} events", events.len());

        // Translate to domain events via the crate mapper
        let domain_events = to_domain_events(events)?;
        debug!("Converted to {} domain events", domain_events.len());

        Ok(domain_events)
    }
}

// Conversion logic is tested in cs_data_earnings::mapper

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_malformed_event_fails_the_load() {
        let bad = earnings_rs::EarningsEvent {
            symbol: "".into(),
            company_name: "".into(),
            report_date: NaiveDate::from_ymd_opt(2024, 1, 2).unwrap(),
            report_time: earnings_rs::ReportTime::BeforeMarket,
            fiscal_quarter_ending: None,
            eps_forecast: None,
            eps_actual: None,
            last_year_eps: None,
            surprise_pct: None,
            market_cap_millions: None,
            num_of_estimates: None,
        };
        assert!(matches!(
            to_domain_events(vec![bad]),
            Err(RepositoryError::Parse(_))
        ));
    }

    #[tokio::test]
    async fn app08_corrupt_earnings_parquet_is_not_reported_as_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let snap_dir = dir.path().join("tradingview").join("snapshots");
        std::fs::create_dir_all(&snap_dir).unwrap();
        std::fs::write(snap_dir.join("2025-01-15_tv.parquet"), b"not parquet").unwrap();

        let adapter = EarningsReaderAdapter::new(dir.path().to_path_buf());
        let date = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        let err = adapter.load_earnings(date, date, None).await.unwrap_err();
        assert!(
            matches!(err, RepositoryError::Storage(_)),
            "corrupt parquet must report Storage: {err:?}"
        );
    }
}
