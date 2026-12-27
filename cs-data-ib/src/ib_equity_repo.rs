use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use ib_data_collector::database::{DatabaseRepository, ParquetDatabase};
use rust_decimal::Decimal;
use std::path::Path;

use cs_domain::repositories::{session_spot_bar, EquityDataRepository, RepositoryError};
use cs_domain::timing::TradingCalendar;
use cs_domain::value_objects::{EquityBar, SpotPrice};

pub struct IbEquityRepository {
    db: ParquetDatabase,
}

impl IbEquityRepository {
    pub fn new(data_dir: &Path) -> Result<Self, RepositoryError> {
        let db = ParquetDatabase::open(data_dir).map_err(|e| {
            RepositoryError::NotFound(format!(
                "Failed to open IB database at {:?}: {}",
                data_dir, e
            ))
        })?;
        Ok(Self { db })
    }
}

#[async_trait]
impl EquityDataRepository for IbEquityRepository {
    async fn get_spot_price(
        &self,
        symbol: &str,
        target_time: DateTime<Utc>,
    ) -> Result<SpotPrice, RepositoryError> {
        let bars = self.get_bars(symbol, target_time.date_naive()).await?;

        let bar = session_spot_bar(&bars, target_time)
            .map_err(|e| RepositoryError::NotFound(format!("{symbol}: {e}")))?;

        Ok(SpotPrice {
            value: Decimal::try_from(bar.close)
                .map_err(|e| RepositoryError::Parse(format!("Invalid decimal: {}", e)))?,
            timestamp: bar.timestamp,
        })
    }

    async fn get_bars(
        &self,
        symbol: &str,
        date: NaiveDate,
    ) -> Result<Vec<EquityBar>, RepositoryError> {
        let bars = self.db.read_equity_bars(symbol).map_err(|e| {
            RepositoryError::NotFound(format!("Failed to read equity bars for {}: {}", symbol, e))
        })?;

        let result: Vec<EquityBar> = bars
            .into_iter()
            .filter(|b| b.timestamp.date_naive() == date)
            // Regular session only: extended-hours prints are not spot (RS-6.3)
            .filter(|b| TradingCalendar::in_regular_session(b.timestamp))
            .map(|b| EquityBar {
                close: b.close,
                timestamp: b.timestamp,
            })
            .collect();

        if result.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No equity bars found for {} on {}",
                symbol, date
            )));
        }

        Ok(result)
    }
}
