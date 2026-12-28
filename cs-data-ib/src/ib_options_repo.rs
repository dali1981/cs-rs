use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use ib_data_collector::database::{DatabaseRepository, ParquetDatabase};
use ib_data_collector::domain::{BarType, Contract, OptionType as IbOptionType};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::ib_error::map_ib_error;
use cs_domain::datetime::EASTERN;
use cs_domain::repositories::{
    snapshot_time, sort_option_bars, OptionsDataRepository, RepositoryError,
    DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
};
use cs_domain::value_objects::{CallPut, OptionBar, Strike};

/// Contracts grouped by (expiration, strike, option type)
type ContractGroups = HashMap<(NaiveDate, Decimal, IbOptionType), Vec<Contract>>;

pub struct IbOptionsRepository {
    db: ParquetDatabase,
    max_bar_age: Duration,
}

impl IbOptionsRepository {
    pub fn new(data_dir: &Path) -> Result<Self, RepositoryError> {
        let db = ParquetDatabase::open(data_dir)
            .map_err(|e| map_ib_error(e, &format!("Failed to open IB database at {data_dir:?}")))?;
        Ok(Self {
            db,
            max_bar_age: Duration::minutes(DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into()),
        })
    }

    /// The oldest bar an as-of lookup accepts, from the bar's close to the
    /// target time
    pub fn with_max_bar_age(mut self, max_bar_age: Duration) -> Self {
        self.max_bar_age = max_bar_age;
        self
    }

    /// Each contract's latest usable bid/ask mid at `target_time`, no older than `max_age`
    fn chain_at(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_age: Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        let grouped = self.group_contracts(underlying)?;
        let mut snapshots = Vec::new();

        for ((expiration, strike, option_type), contracts) in grouped {
            // Find bid and ask contracts
            let bid_contract = contracts.iter().find(|c| c.bar_type == BarType::Bids);
            let ask_contract = contracts.iter().find(|c| c.bar_type == BarType::Asks);

            if let (Some(bid_c), Some(ask_c)) = (bid_contract, ask_contract) {
                // Read bars
                let bid_bars = self
                    .db
                    .read_bars(bid_c)
                    .map_err(|e| map_ib_error(e, "Failed to read bid bars"))?;
                let ask_bars = self
                    .db
                    .read_bars(ask_c)
                    .map_err(|e| map_ib_error(e, "Failed to read ask bars"))?;

                if let Some((timestamp, mid)) =
                    Self::latest_mid(&bid_bars, &ask_bars, target_time, max_age)
                {
                    snapshots.push(OptionSnapshot {
                        expiration,
                        strike,
                        option_type,
                        timestamp,
                        close: mid,
                    });
                }
            }
        }

        if snapshots.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No option data found for {} at {}",
                underlying, target_time
            )));
        }

        Ok(snapshots_to_option_bars(snapshots))
    }

    /// Group contracts by (expiration, strike, option_type)
    fn group_contracts(&self, symbol: &str) -> Result<ContractGroups, RepositoryError> {
        let contracts = self
            .db
            .get_symbol_contracts(symbol)
            .map_err(|e| map_ib_error(e, &format!("Failed to get contracts for {symbol}")))?;

        let mut grouped: HashMap<(NaiveDate, Decimal, IbOptionType), Vec<Contract>> =
            HashMap::new();

        for state in contracts {
            let key = (
                state.contract.expiration,
                state.contract.strike,
                state.contract.option_type,
            );
            grouped.entry(key).or_default().push(state.contract);
        }

        Ok(grouped)
    }

    /// Whether a one-minute bar can price `target_time`: closed by it, at
    /// most `max_age` before it, on the same ET day. A bar's timestamp is
    /// the start of its minute; `timestamp <= target` also accepted bars
    /// from weeks before (RS-6.2, RS-6.5, RS-6.8).
    fn usable_at(bar_start: DateTime<Utc>, target_time: DateTime<Utc>, max_age: Duration) -> bool {
        let close = bar_start + Duration::minutes(1);
        close <= target_time
            && close >= target_time - max_age
            && bar_start.with_timezone(&EASTERN).date_naive()
                == target_time.with_timezone(&EASTERN).date_naive()
    }

    /// The mid of the latest minute that has both a bid bar and an ask bar
    /// usable at `target_time`, with that minute's start. The bid and the
    /// ask used to be taken separately, and the older side hid behind
    /// `max(bid_time, ask_time)` (RS-6.5).
    fn latest_mid(
        bids: &[ib_data_collector::database::repository::Bar],
        asks: &[ib_data_collector::database::repository::Bar],
        target_time: DateTime<Utc>,
        max_age: Duration,
    ) -> Option<(DateTime<Utc>, f64)> {
        let usable = |b: &&ib_data_collector::database::repository::Bar| {
            Self::usable_at(b.timestamp, target_time, max_age)
        };
        let ask_by_minute: HashMap<DateTime<Utc>, f64> = asks
            .iter()
            .filter(usable)
            .map(|a| (a.timestamp, a.close))
            .collect();
        bids.iter()
            .filter(usable)
            .filter_map(|b| {
                ask_by_minute
                    .get(&b.timestamp)
                    .map(|ask| (b.timestamp, (b.close + ask) / 2.0))
            })
            .max_by_key(|(minute, _)| *minute)
    }
}

/// Intermediate snapshot structure for assembling option chain data
struct OptionSnapshot {
    expiration: NaiveDate,
    strike: Decimal,
    option_type: IbOptionType,
    timestamp: DateTime<Utc>,
    close: f64,
}

fn snapshots_to_option_bars(snapshots: Vec<OptionSnapshot>) -> Vec<OptionBar> {
    let mut bars: Vec<OptionBar> = snapshots
        .into_iter()
        .filter(|s| s.close > 0.0)
        .filter_map(|s| {
            // A strike with no f64 form is skipped, never quoted at 0.0
            let strike = s.strike.to_f64().filter(|v| v.is_finite() && *v > 0.0)?;
            Some(OptionBar {
                strike,
                expiration: s.expiration,
                option_type: match s.option_type {
                    IbOptionType::Call => CallPut::Call,
                    IbOptionType::Put => CallPut::Put,
                },
                close: Some(s.close),
                timestamp: Some(s.timestamp),
            })
        })
        .collect();
    sort_option_bars(&mut bars);
    bars
}

#[async_trait]
impl OptionsDataRepository for IbOptionsRepository {
    async fn get_option_bars(
        &self,
        _underlying: &str,
        _date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        // Not implemented for IB - daily bars not typically used in backtests
        Err(RepositoryError::Unsupported(
            "Daily option bars not implemented for IB data source".to_string(),
        ))
    }

    async fn get_option_minute_bars(
        &self,
        _underlying: &str,
        _date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        // Not implemented for IB - use get_option_bars_at_time instead
        Err(RepositoryError::Unsupported(
            "Minute option bars not implemented for IB data source".to_string(),
        ))
    }

    async fn get_option_bars_at_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        self.chain_at(underlying, target_time, self.max_bar_age)
    }

    /// IB stores bid and ask minute bars per contract, not trade bars, so it answers the
    /// age-bounded chain from its own mids rather than from `get_option_minute_bars`.
    async fn get_option_bars_at_time_within(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_age: Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        self.chain_at(underlying, target_time, max_age)
    }

    async fn get_option_bars_at_or_after_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_forward_minutes: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
        // Try backward lookup first
        // The snapshot time is the latest bar's, not the target (RS-6.6)
        match self.get_option_bars_at_time(underlying, target_time).await {
            Ok(bars) => {
                let snapshot = snapshot_time(&bars, target_time);
                return Ok((bars, snapshot));
            }
            Err(RepositoryError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }

        // Forward lookup - try each minute up to max_forward_minutes
        let max_forward = chrono::Duration::minutes(max_forward_minutes as i64);
        let max_time = target_time + max_forward;

        let mut current_time = target_time;
        while current_time <= max_time {
            current_time += chrono::Duration::minutes(1);

            match self.get_option_bars_at_time(underlying, current_time).await {
                Ok(bars) => {
                    let snapshot = snapshot_time(&bars, current_time);
                    return Ok((bars, snapshot));
                }
                Err(RepositoryError::NotFound(_)) => continue,
                Err(e) => return Err(e),
            }
        }

        Err(RepositoryError::NotFound(format!(
            "No option data found for {} within {} minutes of {}",
            underlying, max_forward_minutes, target_time
        )))
    }

    async fn get_available_expirations(
        &self,
        underlying: &str,
        as_of_date: NaiveDate,
    ) -> Result<Vec<NaiveDate>, RepositoryError> {
        let contracts = self
            .db
            .get_symbol_contracts(underlying)
            .map_err(|e| map_ib_error(e, &format!("Failed to get contracts for {underlying}")))?;
        if contracts.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No contracts found for {underlying}"
            )));
        }

        let expirations: HashSet<NaiveDate> = contracts
            .iter()
            .map(|c| c.contract.expiration)
            .filter(|&exp| exp > as_of_date)
            .collect();

        let mut result: Vec<NaiveDate> = expirations.into_iter().collect();
        result.sort();
        Ok(result)
    }

    async fn get_available_strikes(
        &self,
        underlying: &str,
        expiration: NaiveDate,
        _as_of_date: NaiveDate,
    ) -> Result<Vec<Strike>, RepositoryError> {
        let contracts = self
            .db
            .get_symbol_contracts(underlying)
            .map_err(|e| map_ib_error(e, &format!("Failed to get contracts for {underlying}")))?;
        if contracts.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No contracts found for {underlying}"
            )));
        }

        let strikes: HashSet<Decimal> = contracts
            .iter()
            .filter(|c| c.contract.expiration == expiration)
            .map(|c| c.contract.strike)
            .collect();

        let mut result: Vec<Strike> = strikes
            .into_iter()
            .filter_map(|d| Strike::new(d).ok())
            .collect();

        result.sort();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use ib_data_collector::database::repository::Bar;

    fn bar(timestamp: DateTime<Utc>, close: f64) -> Bar {
        Bar {
            timestamp,
            open: close,
            high: close,
            low: close,
            close,
            volume: 1,
            wap: None,
            bar_count: None,
        }
    }

    fn at(d: u32, h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 2, d, h, m, 0).unwrap()
    }

    #[test]
    fn latest_mid_is_closed_recent_and_same_minute() {
        let window = Duration::minutes(15);
        let bids = [
            bar(at(25, 14, 33), 1.0),
            bar(at(25, 14, 34), 2.0),
            bar(at(25, 14, 35), 3.0),
        ];
        let asks = [bar(at(25, 14, 33), 1.2), bar(at(25, 14, 35), 3.2)];

        // 09:35 ET: the 09:35 minute is still open; 09:34 has no ask, so
        // the pair is 09:33's, not a 09:34 bid with a 09:33 ask
        let (minute, mid) =
            IbOptionsRepository::latest_mid(&bids, &asks, at(25, 14, 35), window).unwrap();
        assert_eq!(minute, at(25, 14, 33));
        assert!((mid - 1.1).abs() < 1e-12);
        // 09:36 ET: the 09:35 pair has closed
        let (minute, _) =
            IbOptionsRepository::latest_mid(&bids, &asks, at(25, 14, 36), window).unwrap();
        assert_eq!(minute, at(25, 14, 35));
    }

    /// Only same-day bars count, even with a window reaching back overnight
    #[test]
    fn ib_asof_ignores_prior_day_bars() {
        let bids = [bar(at(24, 20, 50), 1.0)];
        let asks = [bar(at(24, 20, 50), 1.2)];
        let day = Duration::hours(24);
        assert!(IbOptionsRepository::latest_mid(&bids, &asks, at(25, 14, 35), day).is_none());
    }
}
