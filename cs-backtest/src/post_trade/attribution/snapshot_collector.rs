//! Position snapshot collection for P&L attribution
//!
//! Collects daily (open, close) snapshots during the holding period,
//! recomputing Greeks from IV surfaces or volatility values as configured.

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use std::sync::Arc;

use cs_analytics::PricingModel;
use cs_domain::{
    AttributionConfig, CompositeTrade, EquityDataRepository, HedgeAction, OptionsDataRepository,
    PositionAttribution, PositionGreeks, PositionSnapshot, SnapshotTimes, TradingCalendar,
    VolatilitySource,
};
use rust_decimal::Decimal;

use super::greeks_computer::GreeksComputer;
use cs_pricing::historical_volatility::historical_volatility;
use cs_pricing::iv_surface_builder::build_iv_surface_minute_aligned;

/// Collects position snapshots for P&L attribution
///
/// Workflow:
/// 1. Created with trade, repos, and config
/// 2. set_hedge_timeline() called after hedging completes
/// 3. collect() builds daily snapshots
/// 4. build_attribution() creates final PositionAttribution
pub struct SnapshotCollector<T: CompositeTrade + Clone> {
    trade: T,
    options_repo: Arc<dyn OptionsDataRepository>,
    equity_repo: Arc<dyn EquityDataRepository>,
    symbol: String,
    config: AttributionConfig,
    contract_multiplier: i32,
    risk_free_rate: f64,

    /// Collected snapshot pairs: (open, close) for each trading day
    snapshots: Vec<(PositionSnapshot, PositionSnapshot)>,

    /// Hedge shares timeline from HedgePosition
    /// Populated after hedging completes
    hedge_timeline: Vec<(DateTime<Utc>, i32)>,

    /// Entry volatility (for EntryIV/EntryHV modes)
    entry_vol: Option<f64>,
}

impl<T: CompositeTrade + Clone> SnapshotCollector<T> {
    pub fn new(
        trade: T,
        options_repo: Arc<dyn OptionsDataRepository>,
        equity_repo: Arc<dyn EquityDataRepository>,
        symbol: String,
        config: AttributionConfig,
        contract_multiplier: i32,
        risk_free_rate: f64,
    ) -> Self {
        Self {
            trade,
            options_repo,
            equity_repo,
            symbol,
            config,
            contract_multiplier,
            risk_free_rate,
            snapshots: Vec::new(),
            hedge_timeline: Vec::new(),
            entry_vol: None,
        }
    }

    /// Set entry volatility (for EntryIV/EntryHV modes)
    pub fn set_entry_vol(&mut self, vol: f64) {
        self.entry_vol = Some(vol);
    }

    /// Set hedge timeline after hedging phase completes
    ///
    /// Converts HedgeActions into cumulative share timeline
    pub fn set_hedge_timeline(&mut self, hedges: &[HedgeAction]) {
        let mut cumulative = 0i32;
        self.hedge_timeline.clear();

        for hedge in hedges {
            cumulative += hedge.shares;
            self.hedge_timeline.push((hedge.timestamp, cumulative));
        }
    }

    /// Get hedge shares at a specific time
    ///
    /// Returns most recent hedge position before or at timestamp
    fn hedge_shares_at(&self, timestamp: DateTime<Utc>) -> i32 {
        self.hedge_timeline
            .iter()
            .rev()
            .find(|(t, _)| *t <= timestamp)
            .map(|(_, shares)| *shares)
            .unwrap_or(0)
    }

    /// Collect snapshots for all trading days in range
    ///
    /// Creates (open, close) snapshot pairs for each day, skipping days
    /// with missing market data.
    pub async fn collect(
        &mut self,
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
    ) -> Result<(), String> {
        let start_date = entry_time.date_naive();
        let end_date = exit_time.date_naive();

        let trading_days: Vec<NaiveDate> =
            TradingCalendar::trading_days_between(start_date, end_date).collect();

        for date in trading_days {
            match self.collect_day(date).await {
                Ok(Some((open, close))) => {
                    self.snapshots.push((open, close));
                }
                Ok(None) => {
                    // Skip days with missing data
                    tracing::debug!("Skipping attribution for {}: missing data", date);
                }
                Err(e) => {
                    tracing::warn!("Attribution snapshot failed for {}: {}", date, e);
                }
            }
        }

        Ok(())
    }

    /// Collect (open, close) snapshots for a single day
    async fn collect_day(
        &self,
        date: NaiveDate,
    ) -> Result<Option<(PositionSnapshot, PositionSnapshot)>, String> {
        let (open_time, close_time) = self.snapshot_times(date);

        // For CloseOnly mode, don't duplicate work
        if matches!(self.config.snapshot_times, SnapshotTimes::CloseOnly) {
            let close_snapshot = self.create_snapshot(close_time).await?;
            // Use same snapshot for both open and close
            return Ok(Some((close_snapshot.clone(), close_snapshot)));
        }

        // Collect open snapshot
        let open_snapshot = match self.create_snapshot(open_time).await {
            Ok(s) => s,
            Err(_) => return Ok(None),
        };

        // Collect close snapshot
        let close_snapshot = match self.create_snapshot(close_time).await {
            Ok(s) => s,
            Err(_) => return Ok(None),
        };

        Ok(Some((open_snapshot, close_snapshot)))
    }

    /// Create a single snapshot at a specific time
    async fn create_snapshot(&self, timestamp: DateTime<Utc>) -> Result<PositionSnapshot, String> {
        // 1. Get spot price
        let spot = self
            .equity_repo
            .get_spot_price(&self.symbol, timestamp)
            .await
            .map_err(|e| e.to_string())?
            .to_f64();

        // 2. Get volatility and compute Greeks based on configured source
        let (iv, greeks) = match &self.config.vol_source {
            VolatilitySource::EntryIV => {
                let vol = self
                    .entry_vol
                    .ok_or("EntryIV mode requires set_entry_vol() to be called")?;
                self.compute_with_entry_vol(spot, vol, timestamp)?
            }
            VolatilitySource::EntryHV { window: _ } => {
                let vol = self
                    .entry_vol
                    .ok_or("EntryHV mode requires set_entry_vol() to be called")?;
                self.compute_with_entry_vol(spot, vol, timestamp)?
            }
            VolatilitySource::CurrentMarketIV => {
                self.compute_with_current_market_iv(spot, timestamp).await?
            }
            VolatilitySource::CurrentHV { window } => {
                self.compute_with_current_hv(spot, timestamp, *window)
                    .await?
            }
            VolatilitySource::HistoricalAverageIV { lookback_days } => {
                return Err(format!(
                    "HistoricalAverageIV not yet supported for attribution (lookback: {})",
                    lookback_days
                ));
            }
        };

        // 3. Get hedge shares at this time
        let hedge_shares = self.hedge_shares_at(timestamp);

        Ok(PositionSnapshot::new(
            timestamp,
            spot,
            iv,
            greeks,
            hedge_shares,
        ))
    }

    /// Compute Greeks using entry volatility (EntryIV or EntryHV modes)
    fn compute_with_entry_vol(
        &self,
        spot: f64,
        volatility: f64,
        timestamp: DateTime<Utc>,
    ) -> Result<(f64, PositionGreeks), String> {
        let computer =
            GreeksComputer::new(&self.trade, self.contract_multiplier, self.risk_free_rate);
        let greeks = computer.compute_with_flat_vol(spot, volatility, timestamp);
        Ok((volatility, greeks))
    }

    /// Compute Greeks using current market IV surface
    async fn compute_with_current_market_iv(
        &self,
        spot: f64,
        timestamp: DateTime<Utc>,
    ) -> Result<(f64, PositionGreeks), String> {
        // Build IV surface
        let chain = self
            .options_repo
            .get_option_bars_at_time(&self.symbol, timestamp)
            .await
            .map_err(|e| e.to_string())?;

        let surface =
            build_iv_surface_minute_aligned(&chain, self.equity_repo.as_ref(), &self.symbol)
                .await
                .ok_or("Failed to build IV surface")?;

        // Get pricing model provider
        let pricing_model = PricingModel::StickyMoneyness; // Could be configurable
        let provider = pricing_model.to_provider();

        // Compute average IV for the position (for vega attribution)
        let computer =
            GreeksComputer::new(&self.trade, self.contract_multiplier, self.risk_free_rate);
        let iv = computer.compute_position_avg_iv(&surface, provider.as_ref(), timestamp);

        // Compute Greeks from surface
        let greeks = computer.compute_with_surface(spot, &surface, provider.as_ref(), timestamp);

        Ok((iv, greeks))
    }

    /// Compute Greeks using current HV
    async fn compute_with_current_hv(
        &self,
        spot: f64,
        timestamp: DateTime<Utc>,
        window: u32,
    ) -> Result<(f64, PositionGreeks), String> {
        // HV from the daily closes before the snapshot's date
        let hv = historical_volatility(self.equity_repo.as_ref(), &self.symbol, timestamp, window)
            .await?;

        // Compute Greeks with flat HV
        let computer =
            GreeksComputer::new(&self.trade, self.contract_multiplier, self.risk_free_rate);
        let greeks = computer.compute_with_flat_vol(spot, hv, timestamp);

        Ok((hv, greeks))
    }

    /// Convert snapshot times config to DateTime
    fn snapshot_times(&self, date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
        use cs_domain::datetime::eastern_to_utc;

        let (open_h, open_m, close_h, close_m) = match &self.config.snapshot_times {
            SnapshotTimes::OpenClose => (9, 30, 16, 0),
            SnapshotTimes::CloseOnly => (16, 0, 16, 0), // Same time
            SnapshotTimes::Custom {
                open_hour,
                open_minute,
                close_hour,
                close_minute,
            } => (*open_hour, *open_minute, *close_hour, *close_minute),
        };

        let open_time = eastern_to_utc(date, NaiveTime::from_hms_opt(open_h, open_m, 0).unwrap());
        let close_time =
            eastern_to_utc(date, NaiveTime::from_hms_opt(close_h, close_m, 0).unwrap());

        (open_time, close_time)
    }

    /// Build PositionAttribution from collected snapshots
    ///
    /// Returns Ok(None) if no snapshots were collected, or Err if any Greek/total is non-finite.
    pub fn build_attribution(
        &self,
        actual_pnl: Decimal,
    ) -> Result<Option<PositionAttribution>, String> {
        if self.snapshots.is_empty() {
            return Ok(None);
        }

        PositionAttribution::from_snapshots(self.snapshots.clone(), actual_pnl).map(Some)
    }

    /// Get number of snapshot pairs collected
    pub fn num_snapshots(&self) -> usize {
        self.snapshots.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use chrono::{TimeZone, Timelike};
    use cs_domain::{
        EquityBar, LegPosition, OptionBar, OptionLeg, RepositoryError, SpotPrice, Strike,
    };

    /// Trade with no legs: these tests exercise timing and hedge bookkeeping only.
    #[derive(Clone)]
    struct MockTrade {
        legs: Vec<(OptionLeg, LegPosition)>,
    }

    impl CompositeTrade for MockTrade {
        fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
            self.legs.iter().map(|(leg, pos)| (leg, *pos)).collect()
        }
    }

    /// Repository stub: every read reports missing data.
    struct NoData;

    fn no_data<T>() -> Result<T, RepositoryError> {
        Err(RepositoryError::NotFound("stub repository".into()))
    }

    #[async_trait]
    impl OptionsDataRepository for NoData {
        async fn get_option_bars_at_time_within(
            &self,
            _: &str,
            _: chrono::DateTime<chrono::Utc>,
            _: chrono::Duration,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            Err(RepositoryError::NotFound("mock".into()))
        }

        async fn get_option_bars(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            no_data()
        }
        async fn get_option_minute_bars(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            no_data()
        }
        async fn get_option_bars_at_time(
            &self,
            _: &str,
            _: DateTime<Utc>,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            no_data()
        }
        async fn get_option_bars_at_or_after_time(
            &self,
            _: &str,
            _: DateTime<Utc>,
            _: u32,
        ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
            no_data()
        }
        async fn get_available_expirations(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<NaiveDate>, RepositoryError> {
            no_data()
        }
        async fn get_available_strikes(
            &self,
            _: &str,
            _: NaiveDate,
            _: NaiveDate,
        ) -> Result<Vec<Strike>, RepositoryError> {
            no_data()
        }
    }

    #[async_trait]
    impl EquityDataRepository for NoData {
        async fn get_spot_price(
            &self,
            _: &str,
            _: DateTime<Utc>,
        ) -> Result<SpotPrice, RepositoryError> {
            no_data()
        }
        async fn get_bars(&self, _: &str, _: NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> {
            no_data()
        }
    }

    fn collector(config: AttributionConfig) -> SnapshotCollector<MockTrade> {
        SnapshotCollector::new(
            MockTrade { legs: vec![] },
            Arc::new(NoData),
            Arc::new(NoData),
            "SPY".to_string(),
            config,
            100,
            0.05,
        )
    }

    fn hedge(timestamp: DateTime<Utc>, shares: i32) -> HedgeAction {
        HedgeAction {
            timestamp,
            shares,
            spot_price: 100.0,
            delta_before: 0.0,
            delta_after: 0.0,
            cost: Decimal::ZERO,
        }
    }

    #[test]
    fn test_hedge_timeline() {
        let t0 = Utc.with_ymd_and_hms(2025, 1, 15, 15, 0, 0).unwrap();
        let t1 = t0 + chrono::Duration::hours(1);
        let t2 = t1 + chrono::Duration::hours(1);

        let mut collector = collector(AttributionConfig::default());
        collector.set_hedge_timeline(&[hedge(t0, -50), hedge(t1, 20)]);

        assert_eq!(
            collector.hedge_shares_at(t0 - chrono::Duration::minutes(1)),
            0
        );
        assert_eq!(collector.hedge_shares_at(t0), -50);
        assert_eq!(collector.hedge_shares_at(t1), -30); // -50 + 20
        assert_eq!(collector.hedge_shares_at(t2), -30); // unchanged after the last hedge
    }

    #[test]
    fn test_snapshot_times_open_close() {
        let collector = collector(AttributionConfig {
            enabled: true,
            vol_source: VolatilitySource::CurrentMarketIV,
            snapshot_times: SnapshotTimes::OpenClose,
        });

        let date = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        let (open, close) = collector.snapshot_times(date);

        // 9:30 ET = 14:30 UTC (EST)
        assert_eq!((open.hour(), open.minute()), (14, 30));
        // 16:00 ET = 21:00 UTC (EST)
        assert_eq!((close.hour(), close.minute()), (21, 0));
    }
}
