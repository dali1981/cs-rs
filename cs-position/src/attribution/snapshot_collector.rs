//! Position snapshot collection for P&L attribution
//!
//! Collects daily (open, close) snapshots during the holding period,
//! recomputing Greeks from IV surfaces or volatility values as configured.

use chrono::{DateTime, NaiveDate, Utc};
use std::sync::Arc;

use cs_domain::{
    CompositeTrade, EquityDataRepository, HedgeAction, PositionAttribution, PositionSnapshot,
    SnapshotTimes, TradingCalendar,
};
use rust_decimal::Decimal;

use super::valuation::SnapshotValuator;

/// Collects position snapshots for P&L attribution
///
/// Workflow:
/// 1. Created with trade, equity repo, snapshot clock, and pre-resolved [`SnapshotValuator`]
/// 2. set_hedge_timeline() called after hedging completes
/// 3. collect() builds daily snapshots
/// 4. build_attribution() creates final PositionAttribution
pub struct SnapshotCollector<T: CompositeTrade + Clone> {
    trade: T,
    equity_repo: Arc<dyn EquityDataRepository>,
    symbol: String,
    snapshot_times: SnapshotTimes,
    valuator: SnapshotValuator,
    contract_multiplier: i32,
    risk_free_rate: f64,

    /// Collected snapshot pairs: (open, close) for each trading day
    snapshots: Vec<(PositionSnapshot, PositionSnapshot)>,

    /// Trading days whose configured snapshot timestamp lacked market data
    missing_snapshots: Vec<(NaiveDate, String)>,

    /// Hedge shares timeline from HedgePosition
    /// Populated after hedging completes
    hedge_timeline: Vec<(DateTime<Utc>, i32)>,
}

impl<T: CompositeTrade + Clone> SnapshotCollector<T> {
    pub fn new(
        trade: T,
        equity_repo: Arc<dyn EquityDataRepository>,
        symbol: String,
        snapshot_times: SnapshotTimes,
        valuator: SnapshotValuator,
        contract_multiplier: i32,
        risk_free_rate: f64,
    ) -> Self {
        Self {
            trade,
            equity_repo,
            symbol,
            snapshot_times,
            valuator,
            contract_multiplier,
            risk_free_rate,
            snapshots: Vec::new(),
            missing_snapshots: Vec::new(),
            hedge_timeline: Vec::new(),
        }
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

    /// Collect snapshots for all trading days in range.
    ///
    /// Queries the exact configured snapshot timestamps for each trading day
    /// without silent minute substitution. Days whose configured timestamp
    /// lacks market data are logged at `warn` level and recorded in
    /// [`Self::missing_snapshots`].
    pub async fn collect(
        &mut self,
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
    ) -> Result<(), String> {
        let _ = self.snapshot_times.eastern_times()?;

        let start_date = entry_time.date_naive();
        let end_date = exit_time.date_naive();

        let trading_days: Vec<NaiveDate> =
            TradingCalendar::trading_days_between(start_date, end_date).collect();

        for date in trading_days {
            match self.collect_day(date).await {
                Ok((open, close)) => {
                    self.snapshots.push((open, close));
                }
                Err(reason) => {
                    tracing::warn!(
                        symbol = %self.symbol,
                        %date,
                        reason = %reason,
                        "Attribution snapshot missing at configured timestamp"
                    );
                    self.missing_snapshots.push((date, reason));
                }
            }
        }

        Ok(())
    }

    /// Collect (open, close) snapshots for a single day at the exact configured timestamps.
    async fn collect_day(
        &self,
        date: NaiveDate,
    ) -> Result<(PositionSnapshot, PositionSnapshot), String> {
        let (open_time, close_time) = self.snapshot_times(date)?;

        // For CloseOnly mode, don't duplicate work
        if matches!(self.snapshot_times, SnapshotTimes::CloseOnly) {
            let close_snapshot = self
                .create_snapshot(close_time)
                .await
                .map_err(|err| format!("close snapshot at {close_time}: {err}"))?;
            // Use same snapshot for both open and close
            return Ok((close_snapshot.clone(), close_snapshot));
        }

        let open_snapshot = self
            .create_snapshot(open_time)
            .await
            .map_err(|err| format!("open snapshot at {open_time}: {err}"))?;

        let close_snapshot = self
            .create_snapshot(close_time)
            .await
            .map_err(|err| format!("close snapshot at {close_time}: {err}"))?;

        Ok((open_snapshot, close_snapshot))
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

        // 2. Evaluate volatility and Greeks via the pre-resolved valuator (single pass, no fallback)
        let eval = self
            .valuator
            .evaluate(
                &self.trade,
                spot,
                timestamp,
                self.contract_multiplier,
                self.risk_free_rate,
            )
            .await?;

        // 3. Get hedge shares at this time
        let hedge_shares = self.hedge_shares_at(timestamp);

        Ok(PositionSnapshot::new(
            timestamp,
            spot,
            eval.iv,
            eval.greeks,
            hedge_shares,
        ))
    }

    /// Convert configured snapshot times to exact UTC timestamps for `date`.
    fn snapshot_times(&self, date: NaiveDate) -> Result<(DateTime<Utc>, DateTime<Utc>), String> {
        use cs_domain::datetime::eastern_to_utc;

        let (open_et, close_et) = self.snapshot_times.eastern_times()?;
        Ok((
            eastern_to_utc(date, open_et),
            eastern_to_utc(date, close_et),
        ))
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

        PositionAttribution::from_snapshots(self.snapshots.clone(), actual_pnl)
            .map(|attr| Some(attr.with_missing_days(self.missing_snapshots.len())))
    }

    /// Get number of snapshot pairs collected
    pub fn num_snapshots(&self) -> usize {
        self.snapshots.len()
    }

    /// Trading days whose configured snapshot timestamp lacked market data.
    pub fn missing_snapshots(&self) -> &[(NaiveDate, String)] {
        &self.missing_snapshots
    }

    /// Count of trading days whose configured snapshot timestamp failed.
    pub fn missing_snapshot_count(&self) -> usize {
        self.missing_snapshots.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use chrono::{TimeZone, Timelike};
    use cs_domain::{
        AttributionConfig, EquityBar, LegPosition, OptionBar, OptionLeg, OptionsDataRepository,
        RepositoryError, SpotPrice, Strike, VolatilitySource,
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
            "SPY".to_string(),
            config.snapshot_times,
            SnapshotValuator::CurrentMarketIV {
                options_repo: Arc::new(NoData),
                equity_repo: Arc::new(NoData),
                symbol: "SPY".to_string(),
                pricing_model: cs_analytics::PricingModel::StickyMoneyness,
            },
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
        let (open, close) = collector.snapshot_times(date).unwrap();

        // 9:35 ET = 14:35 UTC (EST)
        assert_eq!((open.hour(), open.minute()), (14, 35));
        // 15:55 ET = 20:55 UTC (EST)
        assert_eq!((close.hour(), close.minute()), (20, 55));

        let close_only = collector_with_times(SnapshotTimes::CloseOnly);
        let (co_open, co_close) = close_only.snapshot_times(date).unwrap();
        assert_eq!((co_open.hour(), co_open.minute()), (20, 55));
        assert_eq!((co_close.hour(), co_close.minute()), (20, 55));
    }

    fn collector_with_times(snapshot_times: SnapshotTimes) -> SnapshotCollector<MockTrade> {
        collector(AttributionConfig {
            enabled: true,
            vol_source: VolatilitySource::CurrentMarketIV,
            snapshot_times,
        })
    }

    /// Mock repo that enforces the exact Polygon/IB bar-close rule
    /// (`session_spot_bar` for equity and `last_prints_within` for options).
    struct BarCloseMockRepo {
        equity_bars: Vec<EquityBar>,
        option_bars: Vec<OptionBar>,
    }

    #[async_trait]
    impl EquityDataRepository for BarCloseMockRepo {
        async fn get_spot_price(
            &self,
            _symbol: &str,
            target_time: DateTime<Utc>,
        ) -> Result<SpotPrice, RepositoryError> {
            let bar = cs_domain::repositories::session_spot_bar(&self.equity_bars, target_time)?;
            Ok(SpotPrice::new(
                Decimal::try_from(bar.close).unwrap(),
                bar.timestamp,
            ))
        }

        async fn get_bars(
            &self,
            _symbol: &str,
            date: NaiveDate,
        ) -> Result<Vec<EquityBar>, RepositoryError> {
            Ok(self
                .equity_bars
                .iter()
                .filter(|b| b.timestamp.date_naive() == date)
                .cloned()
                .collect())
        }
    }

    #[async_trait]
    impl OptionsDataRepository for BarCloseMockRepo {
        async fn get_option_bars(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            Ok(self.option_bars.clone())
        }

        async fn get_option_minute_bars(
            &self,
            _: &str,
            date: NaiveDate,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            Ok(self
                .option_bars
                .iter()
                .filter(|b| b.timestamp.is_some_and(|ts| ts.date_naive() == date))
                .cloned()
                .collect())
        }

        async fn get_option_bars_at_time(
            &self,
            underlying: &str,
            target_time: DateTime<Utc>,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            cs_domain::repositories::within_from_minute_bars(
                self,
                underlying,
                target_time,
                chrono::Duration::minutes(15),
            )
            .await
        }

        async fn get_option_bars_at_time_within(
            &self,
            underlying: &str,
            target_time: DateTime<Utc>,
            max_age: chrono::Duration,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            cs_domain::repositories::within_from_minute_bars(self, underlying, target_time, max_age)
                .await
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

    fn bar_close_fixture(day: NaiveDate, exp: NaiveDate) -> (MockTrade, Arc<BarCloseMockRepo>) {
        use chrono::NaiveTime;
        use cs_domain::datetime::eastern_to_utc;
        use cs_domain::CallPut;

        let t_0930 = eastern_to_utc(day, NaiveTime::from_hms_opt(9, 30, 0).unwrap());
        let t_0934 = eastern_to_utc(day, NaiveTime::from_hms_opt(9, 34, 0).unwrap());
        let t_1553 = eastern_to_utc(day, NaiveTime::from_hms_opt(15, 53, 0).unwrap());
        let t_1554 = eastern_to_utc(day, NaiveTime::from_hms_opt(15, 54, 0).unwrap());

        let trade = MockTrade {
            legs: vec![(
                OptionLeg::new(
                    "SPY".to_string(),
                    Strike::new(Decimal::new(100, 0)).unwrap(),
                    exp,
                    CallPut::Call,
                ),
                LegPosition::Long,
            )],
        };

        let repo = Arc::new(BarCloseMockRepo {
            equity_bars: vec![
                // First regular-session bar [09:30, 09:31) closes at 09:31 ET
                EquityBar {
                    timestamp: t_0930,
                    close: 99.5,
                },
                // Bar [09:34, 09:35) closes at 09:35 ET
                EquityBar {
                    timestamp: t_0934,
                    close: 100.0,
                },
                // Bar [15:53, 15:54) closes at 15:54 ET (spot for 15:54 option bar IV)
                EquityBar {
                    timestamp: t_1553,
                    close: 102.0,
                },
                // Bar [15:54, 15:55) closes at 15:55 ET
                EquityBar {
                    timestamp: t_1554,
                    close: 102.0,
                },
            ],
            option_bars: vec![
                OptionBar {
                    strike: 100.0,
                    expiration: exp,
                    option_type: CallPut::Call,
                    close: Some(4.0),
                    timestamp: Some(t_0934),
                },
                OptionBar {
                    strike: 100.0,
                    expiration: exp,
                    option_type: CallPut::Call,
                    close: Some(5.2),
                    timestamp: Some(t_1554),
                },
            ],
        });

        (trade, repo)
    }

    #[tokio::test]
    async fn unhedged_position_attribution_runs_mechanically_with_zero_hedges() {
        use chrono::NaiveTime;
        use cs_domain::datetime::eastern_to_utc;
        use cs_domain::HedgePosition;

        let day = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let (trade, repo) = bar_close_fixture(day, exp);

        let entry_time = eastern_to_utc(day, NaiveTime::from_hms_opt(9, 35, 0).unwrap());
        let exit_time = eastern_to_utc(day, NaiveTime::from_hms_opt(15, 55, 0).unwrap());
        let empty_hedge = HedgePosition::new();
        assert_eq!(empty_hedge.rehedge_count(), 0);

        let attr = crate::compute_position_attribution(
            trade,
            &empty_hedge,
            entry_time,
            exit_time,
            Decimal::new(120, 0),
            &AttributionConfig {
                enabled: true,
                vol_source: VolatilitySource::CurrentMarketIV,
                snapshot_times: SnapshotTimes::OpenClose,
            },
            None,
            repo.clone(),
            repo,
            100,
            cs_analytics::PricingModel::StickyMoneyness,
        )
        .await
        .expect("unhedged attribution should succeed at default 09:35/15:55 ET bars");

        assert_eq!(attr.daily.len(), 1);
        assert_eq!(attr.missing_days, 0);
        assert_eq!(attr.total_hedge_delta_pnl, Decimal::ZERO);
        assert_eq!(attr.hedge_efficiency, 0.0);

        let daily = &attr.daily[0];
        assert_eq!(daily.hedge_shares, 0);
        assert_eq!(daily.hedge_delta_pnl, 0.0);
        assert_eq!(daily.spot_open, 100.0);
        assert_eq!(daily.spot_close, 102.0);
        assert!(daily.gross_delta_pnl > 0.0);
        assert!((daily.net_delta_pnl - daily.gross_delta_pnl).abs() < 1e-9);
        assert!(daily.gamma_pnl > 0.0);
        assert!(daily.theta_pnl < 0.0);
    }

    #[tokio::test]
    async fn explicit_snapshot_clock_records_missing_bars_without_silent_substitution() {
        use chrono::NaiveTime;
        use cs_domain::datetime::eastern_to_utc;
        use cs_domain::HedgePosition;

        let day1 = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        let day2 = NaiveDate::from_ymd_opt(2025, 1, 16).unwrap();
        let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let (trade, repo) = bar_close_fixture(day1, exp);

        // 1. Default OpenClose (09:35/15:55 ET) over two days where day2 has no bars:
        //    day1 succeeds at 09:35/15:55 ET; day2 is recorded as missing (missing_days == 1).
        let entry_t = eastern_to_utc(day1, NaiveTime::from_hms_opt(9, 35, 0).unwrap());
        let valuator = SnapshotValuator::resolve(
            &VolatilitySource::CurrentMarketIV,
            None,
            entry_t,
            repo.clone(),
            repo.clone(),
            "SPY".to_string(),
            cs_analytics::PricingModel::StickyMoneyness,
        )
        .await
        .unwrap();
        let mut collector = SnapshotCollector::new(
            trade.clone(),
            repo.clone(),
            "SPY".to_string(),
            SnapshotTimes::OpenClose,
            valuator,
            100,
            0.05,
        );
        collector
            .collect(
                entry_t,
                eastern_to_utc(day2, NaiveTime::from_hms_opt(15, 55, 0).unwrap()),
            )
            .await
            .unwrap();
        assert_eq!(collector.num_snapshots(), 1);
        assert_eq!(collector.missing_snapshot_count(), 1);
        assert_eq!(collector.missing_snapshots()[0].0, day2);

        let attr = collector
            .build_attribution(Decimal::new(120, 0))
            .unwrap()
            .expect("day1 snapshot should produce attribution");
        assert_eq!(attr.num_days(), 1);
        assert_eq!(attr.missing_days, 1);

        // 2. Explicit Custom 09:30/15:55 ET on day1: even though 09:30 bar (closes 09:31)
        //    and 09:34 bar (closes 09:35) exist, querying 09:30:00 ET MUST fail loudly and
        //    MUST NOT silently substitute 09:35 or any later minute.
        let cfg_0930 = AttributionConfig {
            enabled: true,
            vol_source: VolatilitySource::CurrentMarketIV,
            snapshot_times: SnapshotTimes::Custom {
                open_hour: 9,
                open_minute: 30,
                close_hour: 15,
                close_minute: 55,
            },
        };
        let err = crate::compute_position_attribution(
            trade,
            &HedgePosition::new(),
            eastern_to_utc(day1, NaiveTime::from_hms_opt(9, 35, 0).unwrap()),
            eastern_to_utc(day1, NaiveTime::from_hms_opt(15, 55, 0).unwrap()),
            Decimal::new(120, 0),
            &cfg_0930,
            None,
            repo.clone(),
            repo,
            100,
            cs_analytics::PricingModel::StickyMoneyness,
        )
        .await
        .expect_err(
            "09:30:00 ET precedes the first closed regular-session bar and must not fall back",
        );
        assert!(err.contains("1 day(s) failed"), "{err}");
        assert!(err.contains("14:30:00 UTC"), "{err}");
    }

    #[tokio::test]
    async fn entry_iv_and_entry_hv_attribution_resolve_entry_vol() {
        use chrono::NaiveTime;
        use cs_domain::datetime::eastern_to_utc;
        use cs_domain::HedgePosition;

        let day = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let (trade, base_repo) = bar_close_fixture(day, exp);

        let mut equity_bars = base_repo.equity_bars.clone();
        let mut d = day;
        let closes = [98.0, 99.2, 98.5, 100.1, 99.4, 100.0];
        for close in closes {
            d = TradingCalendar::previous_trading_day(d);
            equity_bars.push(EquityBar {
                timestamp: eastern_to_utc(d, NaiveTime::from_hms_opt(15, 59, 0).unwrap()),
                close,
            });
        }
        let repo = Arc::new(BarCloseMockRepo {
            equity_bars,
            option_bars: base_repo.option_bars.clone(),
        });

        let entry_time = eastern_to_utc(day, NaiveTime::from_hms_opt(9, 35, 0).unwrap());
        let exit_time = eastern_to_utc(day, NaiveTime::from_hms_opt(15, 55, 0).unwrap());

        let attr_iv = crate::compute_position_attribution(
            trade.clone(),
            &HedgePosition::new(),
            entry_time,
            exit_time,
            Decimal::new(120, 0),
            &AttributionConfig {
                enabled: true,
                vol_source: VolatilitySource::EntryIV,
                snapshot_times: SnapshotTimes::OpenClose,
            },
            Some(0.30),
            repo.clone(),
            repo.clone(),
            100,
            cs_analytics::PricingModel::StickyMoneyness,
        )
        .await
        .expect("EntryIV attribution should resolve entry vol");
        assert_eq!(attr_iv.daily.len(), 1);
        assert_eq!(attr_iv.daily[0].vega_pnl, 0.0);

        let attr_hv = crate::compute_position_attribution(
            trade,
            &HedgePosition::new(),
            entry_time,
            exit_time,
            Decimal::new(120, 0),
            &AttributionConfig {
                enabled: true,
                vol_source: VolatilitySource::EntryHV { window: 5 },
                snapshot_times: SnapshotTimes::OpenClose,
            },
            None,
            repo.clone(),
            repo,
            100,
            cs_analytics::PricingModel::StickyMoneyness,
        )
        .await
        .expect("EntryHV attribution should resolve entry HV");
        assert_eq!(attr_hv.daily.len(), 1);
        assert_eq!(attr_hv.daily[0].vega_pnl, 0.0);
    }

    #[tokio::test]
    async fn current_market_iv_attribution_uses_configured_pricing_model() {
        use chrono::NaiveTime;
        use cs_analytics::{PricingIVProvider, PricingModel, StickyStrikePricing};
        use cs_domain::datetime::eastern_to_utc;
        use cs_domain::{CallPut, HedgePosition};

        let day = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let (trade, base) = bar_close_fixture(day, exp);
        // Skewed smile whose prints span two minutes: the traded 100 strike prints at 09:31
        // (spot 99.5), the 95 strike at 09:34 (spot 101). The surface takes the latest print's
        // spot, so the 100 strike's moneyness differs between print and lookup.
        let at = |h, m| eastern_to_utc(day, NaiveTime::from_hms_opt(h, m, 0).unwrap());
        let print = |strike, close, timestamp| OptionBar {
            strike,
            expiration: exp,
            option_type: CallPut::Call,
            close: Some(close),
            timestamp: Some(timestamp),
        };
        let mut equity_bars = base.equity_bars.clone();
        equity_bars.insert(
            1,
            EquityBar {
                timestamp: at(9, 32),
                close: 101.0,
            },
        );
        let repo = Arc::new(BarCloseMockRepo {
            equity_bars,
            option_bars: vec![
                print(100.0, 4.0, at(9, 31)),
                print(95.0, 7.0, at(9, 34)),
                print(100.0, 5.2, at(15, 54)),
                print(95.0, 9.0, at(15, 54)),
            ],
        });
        let entry = eastern_to_utc(day, NaiveTime::from_hms_opt(9, 35, 0).unwrap());
        let exit = eastern_to_utc(day, NaiveTime::from_hms_opt(15, 55, 0).unwrap());
        let config = AttributionConfig {
            enabled: true,
            vol_source: VolatilitySource::CurrentMarketIV,
            snapshot_times: SnapshotTimes::OpenClose,
        };

        let mut runs = Vec::new();
        for model in [PricingModel::StickyStrike, PricingModel::StickyMoneyness] {
            let attr = crate::compute_position_attribution(
                trade.clone(),
                &HedgePosition::new(),
                entry,
                exit,
                Decimal::new(120, 0),
                &config,
                None,
                repo.clone(),
                repo.clone(),
                100,
                model,
            )
            .await
            .unwrap();
            runs.push(attr.daily[0].clone());
        }
        assert!((runs[0].iv_open - runs[1].iv_open).abs() > 1e-3);
        assert!((runs[0].option_delta - runs[1].option_delta).abs() > 1e-3);

        let chain = repo.get_option_bars_at_time("SPY", entry).await.unwrap();
        let surface = cs_pricing::iv_surface_builder::build_iv_surface_minute_aligned(
            &chain,
            repo.as_ref(),
            "SPY",
        )
        .await
        .unwrap()
        .unwrap();
        let direct = StickyStrikePricing
            .get_iv(&surface, Decimal::new(100, 0), exp, true)
            .unwrap();
        assert!((runs[0].iv_open - direct).abs() < 1e-9);
    }
}
