// Generate ATM IV time series for earnings detection
//
// Use case for computing daily ATM IV observations over a date range

use chrono::NaiveDate;
use std::sync::Arc;

use cs_analytics::{AtmIvComputer, AtmMethod, BSConfig, ConstantMaturityInterpolator, OptionPoint};
use cs_domain::{
    repositories::{EquityDataRepository, OptionBarRepository, RepositoryError},
    value_objects::{AtmIvConfig, AtmIvObservation, CallPut, IvInterpolationMethod, OptionBar},
    MarketTime, TradingCalendar, TradingDate,
};

/// Counts of days skipped during EOD ATM IV generation, grouped by reason.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct IvSkipCounts {
    pub days_missing_spot: usize,
    pub days_missing_options: usize,
    pub days_no_valid_options: usize,
}

/// Result of IV time series generation
#[derive(Debug)]
pub struct IvTimeSeriesResult {
    pub symbol: String,
    pub observations: Vec<AtmIvObservation>,
    pub date_range: (NaiveDate, NaiveDate),
    pub total_days: usize,
    pub successful_days: usize,
    pub skip_counts: IvSkipCounts,
}

/// Errors during IV time series generation
#[derive(Debug, thiserror::Error)]
pub enum IvTimeSeriesError {
    #[error("No spot price for {symbol} on {date}")]
    NoSpotPrice { symbol: String, date: NaiveDate },
    #[error("No options data for {symbol} on {date}")]
    NoOptionsData { symbol: String, date: NaiveDate },
    #[error("Repository error: {0}")]
    Repository(#[from] RepositoryError),
    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),
}

/// Use case for generating ATM IV time series
pub struct GenerateIvTimeSeriesUseCase {
    equity_repo: Arc<dyn EquityDataRepository>,
    options_repo: Arc<dyn OptionBarRepository>,
    atm_computer: AtmIvComputer,
    market_close: MarketTime,
}

impl GenerateIvTimeSeriesUseCase {
    pub fn new<E, O>(equity_repo: E, options_repo: O) -> Self
    where
        E: EquityDataRepository + 'static,
        O: OptionBarRepository + 'static,
    {
        Self::from_shared(Arc::new(equity_repo), Arc::new(options_repo))
    }

    pub fn with_bs_config<E, O>(equity_repo: E, options_repo: O, bs_config: BSConfig) -> Self
    where
        E: EquityDataRepository + 'static,
        O: OptionBarRepository + 'static,
    {
        Self {
            equity_repo: Arc::new(equity_repo),
            options_repo: Arc::new(options_repo),
            atm_computer: AtmIvComputer::with_config(bs_config),
            market_close: MarketTime::MARKET_CLOSE,
        }
    }

    pub fn from_shared(
        equity_repo: Arc<dyn EquityDataRepository>,
        options_repo: Arc<dyn OptionBarRepository>,
    ) -> Self {
        Self {
            equity_repo,
            options_repo,
            atm_computer: AtmIvComputer::new(),
            market_close: MarketTime::MARKET_CLOSE,
        }
    }

    /// Generate ATM IV time series for a single symbol over date range
    pub async fn execute(
        &self,
        symbol: &str,
        start_date: NaiveDate,
        end_date: NaiveDate,
        config: &AtmIvConfig,
    ) -> Result<IvTimeSeriesResult, IvTimeSeriesError> {
        let mut observations = Vec::new();
        let mut successful_days = 0;
        let mut total_days = 0;
        let mut skip_counts = IvSkipCounts::default();

        // Iterate through date range (trading days only)
        let mut current_date = start_date;
        while current_date <= end_date {
            if TradingCalendar::is_trading_day(current_date) {
                total_days += 1;

                // Attempt to compute observation for this date; non-NotFound errors stop the run
                if let Some(obs) = self
                    .compute_observation(symbol, current_date, config, &mut skip_counts)
                    .await?
                {
                    observations.push(obs);
                    successful_days += 1;
                }
            }

            // Move to next day
            current_date = current_date.succ_opt().ok_or_else(|| {
                IvTimeSeriesError::IoError(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Date overflow",
                ))
            })?;
        }

        Ok(IvTimeSeriesResult {
            symbol: symbol.to_string(),
            observations,
            date_range: (start_date, end_date),
            total_days,
            successful_days,
            skip_counts,
        })
    }

    /// Compute single ATM IV observation for a specific date
    async fn compute_observation(
        &self,
        symbol: &str,
        date: NaiveDate,
        config: &AtmIvConfig,
        skip_counts: &mut IvSkipCounts,
    ) -> Result<Option<AtmIvObservation>, IvTimeSeriesError> {
        // Build pricing time (EOD = 16:00 Eastern)
        let pricing_timestamp = TradingDate::from_naive_date(date).with_time(&self.market_close);
        let pricing_time = pricing_timestamp.to_datetime_utc();

        // Get spot price at EOD
        let spot_price = match self.equity_repo.get_spot_price(symbol, pricing_time).await {
            Ok(sp) => sp,
            Err(RepositoryError::NotFound(_)) => {
                skip_counts.days_missing_spot += 1;
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };

        let Some(spot_f64) = spot_price.try_to_f64() else {
            skip_counts.days_missing_spot += 1;
            return Ok(None);
        };

        // Get option chain for this date
        let chain = match self.options_repo.get_option_bars(symbol, date).await {
            Ok(bars) => bars,
            Err(RepositoryError::NotFound(_)) => {
                skip_counts.days_missing_options += 1;
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };

        if chain.is_empty() {
            skip_counts.days_missing_options += 1;
            return Ok(None);
        }

        // Convert OptionBar slice to OptionPoints
        let options = self.option_bars_to_points(&chain)?;

        if options.is_empty() {
            skip_counts.days_no_valid_options += 1;
            return Ok(None);
        }

        // Map domain ATM strike selection method
        let atm_method = match config.atm_strike_method {
            cs_domain::value_objects::AtmMethod::Closest => AtmMethod::Closest,
            cs_domain::value_objects::AtmMethod::BelowSpot => AtmMethod::BelowSpot,
            cs_domain::value_objects::AtmMethod::AboveSpot => AtmMethod::AboveSpot,
        };

        // Build observation
        let mut obs = AtmIvObservation::new(symbol.to_string(), date, spot_price.value);

        // Branch based on interpolation method
        match config.interpolation_method {
            IvInterpolationMethod::Rolling => {
                // Existing rolling TTE logic
                self.compute_rolling_ivs(
                    &mut obs,
                    &options,
                    spot_f64,
                    pricing_time,
                    config,
                    atm_method,
                )?;
            }
            IvInterpolationMethod::ConstantMaturity => {
                // New constant-maturity logic
                self.compute_constant_maturity_ivs(
                    &mut obs,
                    &options,
                    spot_f64,
                    pricing_time,
                    config,
                    atm_method,
                )?;

                // Also compute rolling for comparison
                self.compute_rolling_ivs(
                    &mut obs,
                    &options,
                    spot_f64,
                    pricing_time,
                    config,
                    atm_method,
                )?;
            }
        }

        // Compute nearest expiration IV (always rolling)
        self.compute_nearest_iv(
            &mut obs,
            &options,
            spot_f64,
            pricing_time,
            atm_method,
            config,
        )?;

        // Calculate all spreads
        obs.calculate_spreads();

        Ok(Some(obs))
    }

    /// Compute rolling TTE IVs (existing logic extracted)
    fn compute_rolling_ivs(
        &self,
        obs: &mut AtmIvObservation,
        options: &[OptionPoint],
        spot_price: f64,
        pricing_time: chrono::DateTime<chrono::Utc>,
        config: &AtmIvConfig,
        atm_method: AtmMethod,
    ) -> Result<(), IvTimeSeriesError> {
        let results = self.atm_computer.compute_atm_ivs(
            options,
            spot_price,
            pricing_time,
            &config.maturity_targets,
            config.maturity_tolerance,
            atm_method,
        );

        for result in &results {
            let target_dte = result.maturity_dte;
            if (target_dte - 30).abs() <= config.maturity_tolerance as i64 {
                obs.atm_iv_30d = result.avg_iv;
            } else if (target_dte - 60).abs() <= config.maturity_tolerance as i64 {
                obs.atm_iv_60d = result.avg_iv;
            } else if (target_dte - 90).abs() <= config.maturity_tolerance as i64 {
                obs.atm_iv_90d = result.avg_iv;
            }
        }

        Ok(())
    }

    /// Compute constant-maturity IVs via variance interpolation
    fn compute_constant_maturity_ivs(
        &self,
        obs: &mut AtmIvObservation,
        options: &[OptionPoint],
        spot_price: f64,
        pricing_time: chrono::DateTime<chrono::Utc>,
        config: &AtmIvConfig,
        atm_method: AtmMethod,
    ) -> Result<(), IvTimeSeriesError> {
        // Get ATM IV for ALL expirations
        let term_structure = self.atm_computer.compute_all_atm_ivs(
            options,
            spot_price,
            pricing_time,
            config.min_dte,
            atm_method,
        );

        if term_structure.is_empty() {
            return Ok(());
        }

        obs.cm_num_expirations = Some(term_structure.len());

        // Interpolate to target maturities
        let cm_results = ConstantMaturityInterpolator::interpolate_many(
            &term_structure,
            &config.maturity_targets,
        );

        let mut any_interpolated = false;
        for result in cm_results {
            if result.is_interpolated {
                any_interpolated = true;
            }

            match result.target_dte {
                7 => obs.cm_iv_7d = Some(result.iv),
                14 => obs.cm_iv_14d = Some(result.iv),
                21 => obs.cm_iv_21d = Some(result.iv),
                30 => obs.cm_iv_30d = Some(result.iv),
                60 => obs.cm_iv_60d = Some(result.iv),
                90 => obs.cm_iv_90d = Some(result.iv),
                _ => {}
            }
        }

        obs.cm_interpolated = Some(any_interpolated);

        Ok(())
    }

    /// Compute nearest expiration IV
    fn compute_nearest_iv(
        &self,
        obs: &mut AtmIvObservation,
        options: &[OptionPoint],
        spot_price: f64,
        pricing_time: chrono::DateTime<chrono::Utc>,
        atm_method: AtmMethod,
        config: &AtmIvConfig,
    ) -> Result<(), IvTimeSeriesError> {
        let nearest_results = self.atm_computer.compute_atm_ivs(
            options,
            spot_price,
            pricing_time,
            &[4, 7, 14, 21],
            3,
            atm_method,
        );

        if let Some(nearest_result) = nearest_results
            .iter()
            .filter(|r| r.maturity_dte > config.min_dte)
            .min_by_key(|r| r.maturity_dte)
        {
            obs.atm_iv_nearest = nearest_result.avg_iv;
            obs.nearest_dte = Some(nearest_result.maturity_dte);
        }

        Ok(())
    }

    /// Convert option chain slice to vector of OptionPoints
    fn option_bars_to_points(
        &self,
        chain: &[OptionBar],
    ) -> Result<Vec<OptionPoint>, IvTimeSeriesError> {
        let options: Vec<OptionPoint> = chain
            .iter()
            .filter_map(|bar| {
                let close = bar.close.filter(|&c| c > 0.0)?;
                if bar.strike <= 0.0 {
                    return None;
                }
                let is_call = matches!(bar.option_type, CallPut::Call);
                Some(OptionPoint {
                    strike: bar.strike,
                    expiration: bar.expiration,
                    price: close,
                    is_call,
                })
            })
            .collect();

        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cs_domain::{
        repositories::RepositoryError,
        testing::{StubEquityRepo, StubOptionsRepo},
    };
    use rust_decimal::Decimal;

    fn mock_equity_repo() -> StubEquityRepo {
        StubEquityRepo::constant_spot(Decimal::new(10000, 2)).with_bars(|_, _| Ok(vec![]))
    }

    #[test]
    fn test_use_case_creation() {
        let use_case =
            GenerateIvTimeSeriesUseCase::new(mock_equity_repo(), StubOptionsRepo::empty());
        assert_eq!(use_case.market_close.hour(), 16);
    }

    #[tokio::test]
    async fn app11_atm_iv_fails_loudly_on_non_not_found_repo_errors() {
        let d = NaiveDate::from_ymd_opt(2025, 2, 25).unwrap();
        let cfg = AtmIvConfig::default();

        let bad_spot = GenerateIvTimeSeriesUseCase::new(
            StubEquityRepo::failing(|| RepositoryError::Storage("corrupt equity".into())),
            StubOptionsRepo::empty(),
        );
        assert!(
            bad_spot.execute("AAPL", d, d, &cfg).await.is_err(),
            "corrupt equity must return Err, not Ok with 0 observations"
        );

        let bad_opts = GenerateIvTimeSeriesUseCase::new(
            mock_equity_repo(),
            StubOptionsRepo::failing(|| RepositoryError::Storage("corrupt options".into())),
        );
        assert!(
            matches!(
                bad_opts.execute("AAPL", d, d, &cfg).await,
                Err(IvTimeSeriesError::Repository(RepositoryError::Storage(_)))
            ),
            "corrupt options must return Err, not Ok with 0 observations"
        );
    }

    #[tokio::test]
    async fn app11_atm_iv_counts_skips_by_reason_and_skips_weekends() {
        // Sat 2025-02-22 through Tue 2025-02-25 -> 2 trading days (Mon, Tue)
        let start = NaiveDate::from_ymd_opt(2025, 2, 22).unwrap();
        let end = NaiveDate::from_ymd_opt(2025, 2, 25).unwrap();
        let cfg = AtmIvConfig::default();

        let miss_spot = GenerateIvTimeSeriesUseCase::new(
            StubEquityRepo::failing(|| RepositoryError::NotFound("no spot".into())),
            StubOptionsRepo::empty(),
        )
        .execute("AAPL", start, end, &cfg)
        .await
        .unwrap();
        assert_eq!(miss_spot.total_days, 2);
        assert_eq!(miss_spot.skip_counts.days_missing_spot, 2);
        assert_eq!(miss_spot.skip_counts.days_missing_options, 0);

        let empty_opts =
            GenerateIvTimeSeriesUseCase::new(mock_equity_repo(), StubOptionsRepo::empty())
                .execute("AAPL", start, end, &cfg)
                .await
                .unwrap();
        assert_eq!(empty_opts.total_days, 2);
        assert_eq!(empty_opts.skip_counts.days_missing_options, 2);
    }

    #[tokio::test]
    async fn compute_observation_populates_rolling_and_constant_maturity_ivs() {
        let date = NaiveDate::from_ymd_opt(2025, 2, 25).unwrap();
        let bars: Vec<OptionBar> = [(30, 2.50), (60, 3.50)]
            .into_iter()
            .flat_map(|(dte, close)| {
                [CallPut::Call, CallPut::Put].map(|option_type| OptionBar {
                    strike: 100.0,
                    expiration: date + chrono::Duration::days(dte),
                    option_type,
                    close: Some(close),
                    timestamp: None,
                })
            })
            .collect();

        for method in [
            IvInterpolationMethod::Rolling,
            IvInterpolationMethod::ConstantMaturity,
        ] {
            let cfg = AtmIvConfig {
                interpolation_method: method,
                ..AtmIvConfig::default()
            };
            let result = GenerateIvTimeSeriesUseCase::new(
                mock_equity_repo(),
                StubOptionsRepo::empty().with_static_bars(bars.clone()),
            )
            .execute("AAPL", date, date, &cfg)
            .await
            .unwrap();

            assert_eq!(result.successful_days, 1, "{method:?}");
            let obs = &result.observations[0];
            assert!(
                obs.atm_iv_30d.is_some() && obs.atm_iv_60d.is_some(),
                "{method:?}"
            );
            if method == IvInterpolationMethod::ConstantMaturity {
                assert!(obs.cm_iv_30d.is_some() && obs.cm_iv_60d.is_some());
            }
        }
    }
}
