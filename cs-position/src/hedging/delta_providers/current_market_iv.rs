//! Current market IV delta provider
//!
//! Builds a fresh IV surface at each rehedge from the option chain,
//! providing the most accurate delta computation at the cost of performance.

use super::common::{compute_position_delta_from_leg_vols, leg_key, live_legs};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use cs_domain::hedging::{DeltaProvider, HedgeError};
use cs_domain::repositories::{
    EquityDataRepository, OptionsDataRepository, ReadFailure, RepositoryError,
};
use cs_domain::trade::CompositeTrade;
use cs_pricing::iv_surface_builder::build_iv_surface;
use std::collections::HashMap;
use std::sync::Arc;

/// Build fresh IV surface at each rehedge from current market data
///
/// This is the most accurate method as it uses real-time market IVs,
/// but it's expensive as it requires market data lookups and IV surface construction.
///
/// # Delta Convention
/// Returns per-share delta (e.g., 0.5 for ATM call, NOT 50)
pub struct CurrentMarketIVProvider<T: CompositeTrade> {
    trade: T,
    options_repo: Arc<dyn OptionsDataRepository>,
    #[allow(dead_code)]
    equity_repo: Arc<dyn EquityDataRepository>,
    symbol: String,
    risk_free_rate: f64,
}

impl<T: CompositeTrade> CurrentMarketIVProvider<T> {
    /// Create new provider
    ///
    /// # Arguments
    /// * `trade` - The composite trade to compute delta for
    /// * `options_repo` - Repository for fetching option chain data
    /// * `equity_repo` - Repository for fetching equity price data
    /// * `symbol` - Underlying symbol
    /// * `risk_free_rate` - Risk-free rate for Black-Scholes
    pub fn new(
        trade: T,
        options_repo: Arc<dyn OptionsDataRepository>,
        equity_repo: Arc<dyn EquityDataRepository>,
        symbol: String,
        risk_free_rate: f64,
    ) -> Self {
        Self {
            trade,
            options_repo,
            equity_repo,
            symbol,
            risk_free_rate,
        }
    }
}

#[async_trait]
impl<T: CompositeTrade + Send + Sync> DeltaProvider for CurrentMarketIVProvider<T> {
    async fn compute_delta(
        &mut self,
        spot: f64,
        timestamp: DateTime<Utc>,
    ) -> Result<f64, HedgeError> {
        // The minute snapshot as of the check. get_option_bars reads the
        // day's close bars, so a 10:35 check priced off 16:00 (RS-3.6).
        let chain = match self
            .options_repo
            .get_option_bars_at_time(&self.symbol, timestamp)
            .await
        {
            Ok(chain) => chain,
            Err(RepositoryError::NotFound(e)) => {
                return Err(HedgeError::Unavailable(format!(
                    "Failed to get option chain at {}: {}",
                    timestamp, e
                )));
            }
            Err(err) => {
                return Err(HedgeError::Repository(ReadFailure::new(
                    &self.symbol,
                    timestamp,
                    err,
                )));
            }
        };

        let iv_surface =
            build_iv_surface(&chain, spot, timestamp, &self.symbol).ok_or_else(|| {
                HedgeError::Unavailable(format!("Failed to build IV surface at {}", timestamp))
            })?;

        // Every live leg needs its IV: a 30% stand-in hedged with the wrong
        // delta (RS-5.2)
        let mut leg_ivs = HashMap::new();
        for leg in live_legs(&self.trade, timestamp) {
            let key = leg_key(leg);
            let iv = iv_surface.get_iv(key.0, key.1, key.2).ok_or_else(|| {
                HedgeError::Unavailable(format!(
                    "No IV for the {} {} leg at {}",
                    leg.strike.value(),
                    leg.expiration,
                    timestamp
                ))
            })?;
            leg_ivs.insert(key, iv);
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
        "current_market_iv"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use chrono::NaiveDate;
    use cs_analytics::bs_price;
    use cs_domain::eastern_to_utc;
    use cs_domain::entities::{OptionLeg, StructuredTrade};
    use cs_domain::repositories::RepositoryError;
    use cs_domain::trade::LegPosition;
    use cs_domain::value_objects::{
        CallPut, EquityBar, OptionBar, SpotPrice, Strike, StructureKind, TradeDirection,
    };
    use rust_decimal::Decimal;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// A minute snapshot of calls and puts at strike 100 priced at 30% vol,
    /// or with no prices. The day-bar lookup panics: the provider must not
    /// read the close.
    struct Snapshot {
        at: DateTime<Utc>,
        priced: bool,
    }

    #[async_trait]
    impl OptionsDataRepository for Snapshot {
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
            panic!("day bars hold the close, after the check time")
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
            at: DateTime<Utc>,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            assert_eq!(at, self.at);
            let bars = [ymd(2025, 1, 31), ymd(2025, 2, 14)]
                .into_iter()
                .flat_map(|expiration| {
                    [CallPut::Call, CallPut::Put].map(|option_type| {
                        let tte = cs_domain::TradingTimestamp::years_to_market_close_expiry(
                            at, expiration,
                        );
                        let is_call = matches!(option_type, CallPut::Call);
                        OptionBar {
                            strike: 100.0,
                            expiration,
                            option_type,
                            close: self
                                .priced
                                .then(|| bs_price(100.0, 100.0, tte, 0.30, is_call, 0.0))
                                .flatten(),
                            timestamp: Some(at),
                        }
                    })
                })
                .collect();
            Ok(bars)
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

    struct NoEquity;

    #[async_trait]
    impl EquityDataRepository for NoEquity {
        async fn get_spot_price(
            &self,
            _: &str,
            _: DateTime<Utc>,
        ) -> Result<SpotPrice, RepositoryError> {
            panic!("the provider is given the spot")
        }
        async fn get_bars(&self, _: &str, _: NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> {
            panic!("the provider is given the spot")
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

    /// The delta comes from the snapshot at the check time, not from the
    /// day's close bars (RS-3.6)
    #[tokio::test]
    async fn current_market_iv_uses_snapshot_at_time() {
        let at = eastern_to_utc(
            ymd(2025, 1, 27),
            chrono::NaiveTime::from_hms_opt(10, 35, 0).unwrap(),
        );
        let mut provider = CurrentMarketIVProvider::new(
            calendar(),
            Arc::new(Snapshot { at, priced: true }),
            Arc::new(NoEquity),
            "TEST".into(),
            0.0,
        );

        let delta = provider.compute_delta(100.0, at).await.unwrap();
        // ATM call calendar: the long leg's delta exceeds the short leg's
        assert!(delta > 0.0 && delta < 0.1, "got {delta}");
    }

    /// A snapshot with no prices gives no IV: an error, not 30% (RS-5.2)
    #[tokio::test]
    async fn current_market_iv_without_leg_iv_is_an_error() {
        let at = eastern_to_utc(
            ymd(2025, 1, 27),
            chrono::NaiveTime::from_hms_opt(10, 35, 0).unwrap(),
        );
        let mut provider = CurrentMarketIVProvider::new(
            calendar(),
            Arc::new(Snapshot { at, priced: false }),
            Arc::new(NoEquity),
            "TEST".into(),
            0.0,
        );

        assert!(provider.compute_delta(100.0, at).await.is_err());
    }
}
