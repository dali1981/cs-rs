//! Historical average IV delta provider
//!
//! Computes delta using averaged implied volatility over a lookback period.
//! Smooths out IV noise by averaging recent market IV values.

use super::common::{compute_position_delta_from_leg_vols, leg_key, live_legs};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use cs_analytics::IVSurface;
use cs_domain::hedging::{DeltaProvider, HedgeError};
use cs_domain::repositories::{
    EquityDataRepository, OptionsDataRepository, ReadFailure, RepositoryError,
};
use cs_domain::trade::CompositeTrade;
use cs_domain::TradingCalendar;
use cs_pricing::iv_surface_builder::build_iv_surface;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::sync::Arc;

/// Use historical average IV over lookback period
///
/// For each leg, this provider samples IVs from the lookback window,
/// averages them, and uses that to compute delta. This smooths out
/// IV noise compared to using spot IV.
///
/// # Delta Convention
/// Returns per-share delta (e.g., 0.5 for ATM call, NOT 50)
pub struct HistoricalAverageIVProvider<T: CompositeTrade> {
    trade: T,
    options_repo: Arc<dyn OptionsDataRepository>,
    equity_repo: Arc<dyn EquityDataRepository>,
    symbol: String,
    lookback_days: u32,
    risk_free_rate: f64,
    /// Each past day's IV surface (None: no chain or no spot), built once per trade. Legs and
    /// later checks share the days of their lookback windows, and a day's close never changes
    /// (ADR-0009: the implied-vol history is computed once, not per leg per check).
    day_surfaces: HashMap<NaiveDate, Option<IVSurface>>,
}

impl<T: CompositeTrade> HistoricalAverageIVProvider<T> {
    /// Create new provider
    ///
    /// # Arguments
    /// * `trade` - The composite trade to compute delta for
    /// * `options_repo` - Repository for fetching option chain data
    /// * `equity_repo` - Repository for fetching equity price data
    /// * `symbol` - Underlying symbol
    /// * `lookback_days` - Number of days to look back for IV averaging
    /// * `risk_free_rate` - Risk-free rate for Black-Scholes
    pub fn new(
        trade: T,
        options_repo: Arc<dyn OptionsDataRepository>,
        equity_repo: Arc<dyn EquityDataRepository>,
        symbol: String,
        lookback_days: u32,
        risk_free_rate: f64,
    ) -> Self {
        Self {
            trade,
            options_repo,
            equity_repo,
            symbol,
            lookback_days,
            risk_free_rate,
            day_surfaces: HashMap::new(),
        }
    }

    /// The IV surface of `date`'s close, built on first use
    async fn surface_on(&mut self, date: NaiveDate) -> Result<Option<&IVSurface>, ReadFailure> {
        if !self.day_surfaces.contains_key(&date) {
            let surface = self.build_day_surface(date).await?;
            self.day_surfaces.insert(date, surface);
        }
        Ok(self.day_surfaces.get(&date).and_then(Option::as_ref))
    }

    async fn build_day_surface(&self, date: NaiveDate) -> Result<Option<IVSurface>, ReadFailure> {
        // The day's option bars are its closes: price them at the
        // session close, against the spot then. The last equity bar of
        // the file was the 19:59 after-hours print, and a missing one
        // became a spot of 100.
        let close = TradingCalendar::trade_time(date, TradingCalendar::session_close(date));
        // Days with missing data (NotFound) are skipped by the caller;
        // any other RepositoryError aborts with ReadFailure (R6).
        let chain = match self.options_repo.get_option_bars(&self.symbol, date).await {
            Ok(chain) => chain,
            Err(RepositoryError::NotFound(_)) => return Ok(None),
            Err(err) => return Err(ReadFailure::new(&self.symbol, close, err)),
        };

        let spot = match self.equity_repo.get_spot_price(&self.symbol, close).await {
            Ok(spot) => spot.to_f64(),
            Err(RepositoryError::NotFound(_)) => return Ok(None),
            Err(err) => return Err(ReadFailure::new(&self.symbol, close, err)),
        };
        Ok(build_iv_surface(&chain, spot, close, &self.symbol))
    }

    /// Compute historical average IV for a specific leg over lookback window
    async fn compute_average_iv_for_leg(
        &mut self,
        strike: Decimal,
        expiration: NaiveDate,
        is_call: bool,
        current_date: NaiveDate,
    ) -> Result<f64, HedgeError> {
        // History ends the trading day before the check: the current date's
        // close is still in the future (RS-3.6)
        let end_date = TradingCalendar::previous_trading_day(current_date);
        let start_date = current_date - chrono::Duration::days(self.lookback_days as i64);

        let trading_days: Vec<NaiveDate> =
            TradingCalendar::trading_days_between(start_date, end_date).collect();

        if trading_days.is_empty() {
            return Err(HedgeError::Unavailable(
                "No trading days in lookback window".to_string(),
            ));
        }

        let mut ivs = Vec::new();

        // Sample IVs from historical days (limit to avoid performance issues)
        let sample_size = trading_days.len().min(10); // Sample at most 10 days
        let step = if trading_days.len() > sample_size {
            trading_days.len() / sample_size
        } else {
            1
        };

        for (idx, date) in trading_days.iter().enumerate() {
            if idx % step != 0 {
                continue; // Skip non-sampled days
            }

            // Get IV for this specific leg
            let Some(surface) = self.surface_on(*date).await? else {
                continue;
            };
            if let Some(iv) = surface.get_iv(strike, expiration, is_call) {
                ivs.push(iv);
            }
        }

        if ivs.is_empty() {
            return Err(HedgeError::Unavailable(
                "Could not compute historical IV - no valid data points".to_string(),
            ));
        }

        // Return average IV
        Ok(ivs.iter().sum::<f64>() / ivs.len() as f64)
    }
}

#[async_trait]
impl<T: CompositeTrade + Send + Sync> DeltaProvider for HistoricalAverageIVProvider<T> {
    async fn compute_delta(
        &mut self,
        spot: f64,
        timestamp: DateTime<Utc>,
    ) -> Result<f64, HedgeError> {
        let current_date = timestamp.date_naive();

        // Average IV per live leg. A leg without one is an error: the 30%
        // stand-in hedged with the wrong delta (RS-5.2), and on IB, whose
        // daily option bars are not implemented, it was every leg.
        let mut leg_ivs = HashMap::new();
        let legs: Vec<_> = live_legs(&self.trade, timestamp)
            .into_iter()
            .map(|leg| (leg_key(leg), leg.strike.value(), leg.expiration))
            .collect();
        for (key, strike, expiration) in legs {
            if !leg_ivs.contains_key(&key) {
                let avg_iv = match self
                    .compute_average_iv_for_leg(key.0, key.1, key.2, current_date)
                    .await
                {
                    Ok(iv) => iv,
                    Err(HedgeError::Repository(rf)) => return Err(HedgeError::Repository(rf)),
                    Err(HedgeError::Unavailable(e)) => {
                        return Err(HedgeError::Unavailable(format!(
                            "{strike} {expiration} leg: {e}"
                        )));
                    }
                };
                leg_ivs.insert(key, avg_iv);
            }
        }

        compute_position_delta_from_leg_vols(
            &self.trade,
            spot,
            timestamp,
            &leg_ivs,
            self.risk_free_rate,
        )
        .map_err(HedgeError::Unavailable)
    }

    fn name(&self) -> &'static str {
        "historical_average_iv"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cs_analytics::bs_price;
    use cs_domain::eastern_to_utc;
    use cs_domain::entities::{OptionLeg, StructuredTrade};
    use cs_domain::repositories::RepositoryError;
    use cs_domain::trade::LegPosition;
    use cs_domain::value_objects::{
        CallPut, EquityBar, OptionBar, SpotPrice, Strike, StructureKind, TradeDirection,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// Daily option bars for any date: calls at strike 100 priced at 30% vol. Counts the reads.
    struct DayBars {
        reads: AtomicUsize,
    }

    #[async_trait]
    impl OptionsDataRepository for DayBars {
        async fn get_option_bars(
            &self,
            _: &str,
            date: NaiveDate,
        ) -> Result<Vec<OptionBar>, cs_domain::repositories::RepositoryError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            let close = TradingCalendar::trade_time(date, TradingCalendar::session_close(date));
            Ok([ymd(2025, 1, 31), ymd(2025, 2, 14)]
                .into_iter()
                .map(|expiration| OptionBar {
                    strike: 100.0,
                    expiration,
                    option_type: CallPut::Call,
                    close: Some(
                        bs_price(
                            100.0,
                            100.0,
                            cs_domain::TradingTimestamp::years_to_market_close_expiry(
                                close, expiration,
                            ),
                            0.30,
                            true,
                            0.05,
                        )
                        .expect("valid bs_price inputs"),
                    ),
                    timestamp: Some(close),
                })
                .collect())
        }
        async fn get_option_minute_bars(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            panic!("not used")
        }
        async fn get_option_bars_at_time(
            &self,
            _: &str,
            _: DateTime<Utc>,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            panic!("not used")
        }
        async fn get_option_bars_at_time_within(
            &self,
            _: &str,
            _: DateTime<Utc>,
            _: chrono::Duration,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            panic!("not used")
        }
        async fn get_option_bars_at_or_after_time(
            &self,
            _: &str,
            _: DateTime<Utc>,
            _: u32,
        ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
            panic!("not used")
        }
        async fn get_available_expirations(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<NaiveDate>, RepositoryError> {
            panic!("not used")
        }
        async fn get_available_strikes(
            &self,
            _: &str,
            _: NaiveDate,
            _: NaiveDate,
        ) -> Result<Vec<Strike>, RepositoryError> {
            panic!("not used")
        }
    }

    struct FlatSpot;

    #[async_trait]
    impl EquityDataRepository for FlatSpot {
        async fn get_spot_price(
            &self,
            _: &str,
            at: DateTime<Utc>,
        ) -> Result<SpotPrice, RepositoryError> {
            Ok(SpotPrice::new(Decimal::from(100), at))
        }
        async fn get_bars(&self, _: &str, _: NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> {
            panic!("not used")
        }
    }

    fn calendar() -> StructuredTrade {
        let leg = |expiration| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::new(100, 0)).unwrap(),
                expiration,
                cs_domain::CallPut::Call,
            )
        };
        StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(ymd(2025, 1, 31)), LegPosition::Short),
                (leg(ymd(2025, 2, 14)), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap()
    }

    /// Both legs and every later check read a day's chain once, not once per leg per check
    #[tokio::test]
    async fn a_day_chain_is_read_once_however_many_legs_and_checks_use_it() {
        let repo = Arc::new(DayBars {
            reads: AtomicUsize::new(0),
        });
        let mut provider = HistoricalAverageIVProvider::new(
            calendar(),
            repo.clone(),
            Arc::new(FlatSpot),
            "TEST".into(),
            14,
            0.05,
        );
        let at = |d, h, m| {
            eastern_to_utc(
                ymd(2025, 1, d),
                chrono::NaiveTime::from_hms_opt(h, m, 0).unwrap(),
            )
        };

        provider.compute_delta(100.0, at(27, 10, 35)).await.unwrap();
        let reads_after_first = repo.reads.load(Ordering::SeqCst);
        // 14 calendar days back from Jan 27 is nine trading days (Jan 13-24, MLK day shut), all sampled
        assert!(
            reads_after_first <= 9,
            "two legs read {reads_after_first} chains"
        );

        // Same window an hour later: no new reads, and the same delta a cold provider computes
        let warm = provider.compute_delta(100.0, at(27, 11, 35)).await.unwrap();
        assert_eq!(repo.reads.load(Ordering::SeqCst), reads_after_first);
        let mut cold = HistoricalAverageIVProvider::new(
            calendar(),
            repo.clone(),
            Arc::new(FlatSpot),
            "TEST".into(),
            14,
            0.05,
        );
        assert_eq!(
            warm,
            cold.compute_delta(100.0, at(27, 11, 35)).await.unwrap()
        );
    }

    #[tokio::test]
    async fn historical_average_iv_storage_error_does_not_silently_skip_day() {
        use cs_domain::testing::{FaultInjectingEquityRepo, FaultInjectingOptionsRepo};

        let at = eastern_to_utc(
            ymd(2025, 1, 27),
            chrono::NaiveTime::from_hms_opt(10, 35, 0).unwrap(),
        );
        let bad_day = ymd(2025, 1, 24);
        let base_opts = DayBars {
            reads: AtomicUsize::new(0),
        };
        let opts_fault = FaultInjectingOptionsRepo::new(base_opts).fail_bars(move |_, d| {
            (d == bad_day).then(|| RepositoryError::Storage("corrupt daily chain".into()))
        });
        let mut provider_opts = HistoricalAverageIVProvider::new(
            calendar(),
            Arc::new(opts_fault),
            Arc::new(FlatSpot),
            "TEST".into(),
            14,
            0.05,
        );
        let expected_close =
            TradingCalendar::trade_time(bad_day, TradingCalendar::session_close(bad_day));
        let err_opts = provider_opts
            .compute_delta(100.0, at)
            .await
            .expect_err("Storage error on daily option chain must not silently skip day");
        assert!(
            matches!(
                err_opts,
                HedgeError::Repository(ReadFailure {
                    time,
                    source: RepositoryError::Storage(_),
                    ..
                }) if time == expected_close
            ),
            "expected close {expected_close}, got {err_opts:?}"
        );
        assert!(
            err_opts.to_string().contains("corrupt daily chain"),
            "{err_opts}"
        );

        let eq_fault = FaultInjectingEquityRepo::new(FlatSpot).fail_spot(move |_, t| {
            (t.with_timezone(&cs_domain::datetime::EASTERN).date_naive() == bad_day)
                .then(|| RepositoryError::Storage("corrupt close spot".into()))
        });
        let mut provider_eq = HistoricalAverageIVProvider::new(
            calendar(),
            Arc::new(DayBars {
                reads: AtomicUsize::new(0),
            }),
            Arc::new(eq_fault),
            "TEST".into(),
            14,
            0.05,
        );
        let err_eq = provider_eq
            .compute_delta(100.0, at)
            .await
            .expect_err("Storage error on close spot must not silently skip day");
        assert!(
            matches!(
                err_eq,
                HedgeError::Repository(ReadFailure {
                    time,
                    source: RepositoryError::Storage(_),
                    ..
                }) if time == expected_close
            ),
            "expected close {expected_close}, got {err_eq:?}"
        );
        assert!(
            err_eq.to_string().contains("corrupt close spot"),
            "{err_eq}"
        );
    }
}
