// Generate ATM IV time series for earnings detection
//
// Use case for computing daily ATM IV observations over a date range

use chrono::NaiveDate;
use polars::prelude::*;
use std::path::PathBuf;

use cs_analytics::{AtmIvComputer, AtmMethod, BSConfig, ConstantMaturityInterpolator, OptionPoint};
use cs_domain::{
    repositories::{EquityDataRepository, OptionsDataRepository},
    value_objects::{AtmIvConfig, AtmIvObservation, CallPut, IvInterpolationMethod, OptionBar},
    MarketTime, TradingDate,
};

/// Result of IV time series generation
#[derive(Debug)]
pub struct IvTimeSeriesResult {
    pub symbol: String,
    pub observations: Vec<AtmIvObservation>,
    pub date_range: (NaiveDate, NaiveDate),
    pub total_days: usize,
    pub successful_days: usize,
}

/// Errors during IV time series generation
#[derive(Debug, thiserror::Error)]
pub enum IvTimeSeriesError {
    #[error("No spot price for {symbol} on {date}")]
    NoSpotPrice { symbol: String, date: NaiveDate },
    #[error("No options data for {symbol} on {date}")]
    NoOptionsData { symbol: String, date: NaiveDate },
    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),
    #[error("Polars error: {0}")]
    PolarsError(#[from] PolarsError),
}

/// Use case for generating ATM IV time series
pub struct GenerateIvTimeSeriesUseCase<E, O>
where
    E: EquityDataRepository,
    O: OptionsDataRepository,
{
    equity_repo: E,
    options_repo: O,
    atm_computer: AtmIvComputer,
    market_close: MarketTime,
}

impl<E, O> GenerateIvTimeSeriesUseCase<E, O>
where
    E: EquityDataRepository,
    O: OptionsDataRepository,
{
    pub fn new(equity_repo: E, options_repo: O) -> Self {
        Self {
            equity_repo,
            options_repo,
            atm_computer: AtmIvComputer::new(),
            market_close: MarketTime::new(16, 0),
        }
    }

    pub fn with_bs_config(equity_repo: E, options_repo: O, bs_config: BSConfig) -> Self {
        Self {
            equity_repo,
            options_repo,
            atm_computer: AtmIvComputer::with_config(bs_config),
            market_close: MarketTime::new(16, 0),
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

        // Iterate through date range (trading days only)
        let mut current_date = start_date;
        while current_date <= end_date {
            total_days += 1;

            // Attempt to compute observation for this date
            match self.compute_observation(symbol, current_date, config).await {
                Ok(Some(obs)) => {
                    observations.push(obs);
                    successful_days += 1;
                }
                Ok(None) => {
                    // No data available for this date, skip silently
                }
                Err(e) => {
                    eprintln!("Warning: Error on {}: {:?}", current_date, e);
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
        })
    }

    /// Compute single ATM IV observation for a specific date
    async fn compute_observation(
        &self,
        symbol: &str,
        date: NaiveDate,
        config: &AtmIvConfig,
    ) -> Result<Option<AtmIvObservation>, IvTimeSeriesError> {
        // Build pricing time (EOD = 16:00 Eastern)
        let pricing_timestamp = TradingDate::from_naive_date(date).with_time(&self.market_close);
        let pricing_time = pricing_timestamp.to_datetime_utc();

        // Get spot price at EOD
        let spot_price = match self.equity_repo.get_spot_price(symbol, pricing_time).await {
            Ok(sp) => sp,
            Err(_) => return Ok(None), // No data for this date
        };

        // Get option chain for this date
        let chain = match self.options_repo.get_option_bars(symbol, date).await {
            Ok(bars) => bars,
            Err(_) => return Ok(None), // No options data
        };

        if chain.is_empty() {
            return Ok(None);
        }

        // Convert OptionBar slice to OptionPoints
        let options = self.option_bars_to_points(&chain)?;

        if options.is_empty() {
            return Ok(None);
        }

        // Compute ATM IVs for all maturity targets
        let atm_method = match config.atm_strike_method {
            cs_domain::value_objects::AtmMethod::Closest => AtmMethod::Closest,
            cs_domain::value_objects::AtmMethod::BelowSpot => AtmMethod::BelowSpot,
            cs_domain::value_objects::AtmMethod::AboveSpot => AtmMethod::AboveSpot,
        };

        let _results = self.atm_computer.compute_atm_ivs(
            &options,
            spot_price.to_f64(),
            pricing_time,
            &config.maturity_targets,
            config.maturity_tolerance,
            atm_method,
        );

        // Build observation
        let mut obs = AtmIvObservation::new(symbol.to_string(), date, spot_price.value);

        // Branch based on interpolation method
        match config.interpolation_method {
            IvInterpolationMethod::Rolling => {
                // Existing rolling TTE logic
                self.compute_rolling_ivs(
                    &mut obs,
                    &options,
                    spot_price.to_f64(),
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
                    spot_price.to_f64(),
                    pricing_time,
                    config,
                    atm_method,
                )?;

                // Also compute rolling for comparison
                self.compute_rolling_ivs(
                    &mut obs,
                    &options,
                    spot_price.to_f64(),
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
            spot_price.to_f64(),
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

    /// Save observations to Parquet file
    pub fn save_to_parquet(
        result: &IvTimeSeriesResult,
        output_path: &PathBuf,
    ) -> Result<(), IvTimeSeriesError> {
        // Build DataFrame from observations
        let symbols: Vec<String> = result
            .observations
            .iter()
            .map(|o| o.symbol.clone())
            .collect();
        let dates: Vec<i32> = result
            .observations
            .iter()
            .map(|o| {
                // Convert NaiveDate to days since Unix epoch
                o.date
                    .signed_duration_since(NaiveDate::from_ymd_opt(1970, 1, 1).unwrap())
                    .num_days() as i32
            })
            .collect();
        let spots: Vec<f64> = result
            .observations
            .iter()
            .map(|o| o.spot.to_string().parse::<f64>().unwrap_or(0.0))
            .collect();

        // Rolling TTE fields (existing)
        let iv_nearest: Vec<Option<f64>> = result
            .observations
            .iter()
            .map(|o| o.atm_iv_nearest)
            .collect();
        let nearest_dte: Vec<Option<i64>> =
            result.observations.iter().map(|o| o.nearest_dte).collect();
        let iv_30d: Vec<Option<f64>> = result.observations.iter().map(|o| o.atm_iv_30d).collect();
        let iv_60d: Vec<Option<f64>> = result.observations.iter().map(|o| o.atm_iv_60d).collect();
        let iv_90d: Vec<Option<f64>> = result.observations.iter().map(|o| o.atm_iv_90d).collect();
        let spread_30_60: Vec<Option<f64>> = result
            .observations
            .iter()
            .map(|o| o.term_spread_30_60)
            .collect();
        let spread_30_90: Vec<Option<f64>> = result
            .observations
            .iter()
            .map(|o| o.term_spread_30_90)
            .collect();

        // Constant-Maturity fields (new)
        let cm_iv_7d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_7d).collect();
        let cm_iv_14d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_14d).collect();
        let cm_iv_21d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_21d).collect();
        let cm_iv_30d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_30d).collect();
        let cm_iv_60d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_60d).collect();
        let cm_iv_90d: Vec<Option<f64>> = result.observations.iter().map(|o| o.cm_iv_90d).collect();
        let cm_interpolated: Vec<Option<bool>> = result
            .observations
            .iter()
            .map(|o| o.cm_interpolated)
            .collect();
        let cm_num_expirations: Vec<Option<u32>> = result
            .observations
            .iter()
            .map(|o| o.cm_num_expirations.map(|n| n as u32))
            .collect();
        let cm_spread_7_30: Vec<Option<f64>> = result
            .observations
            .iter()
            .map(|o| o.cm_spread_7_30)
            .collect();
        let cm_spread_30_60: Vec<Option<f64>> = result
            .observations
            .iter()
            .map(|o| o.cm_spread_30_60)
            .collect();
        let cm_spread_30_90: Vec<Option<f64>> = result
            .observations
            .iter()
            .map(|o| o.cm_spread_30_90)
            .collect();

        let df = DataFrame::new(vec![
            Series::new("symbol", symbols),
            Series::new("date", dates),
            Series::new("spot", spots),
            // Rolling TTE columns
            Series::new("atm_iv_nearest", iv_nearest),
            Series::new("nearest_dte", nearest_dte),
            Series::new("atm_iv_30d", iv_30d),
            Series::new("atm_iv_60d", iv_60d),
            Series::new("atm_iv_90d", iv_90d),
            Series::new("term_spread_30_60", spread_30_60),
            Series::new("term_spread_30_90", spread_30_90),
            // Constant-Maturity columns
            Series::new("cm_iv_7d", cm_iv_7d),
            Series::new("cm_iv_14d", cm_iv_14d),
            Series::new("cm_iv_21d", cm_iv_21d),
            Series::new("cm_iv_30d", cm_iv_30d),
            Series::new("cm_iv_60d", cm_iv_60d),
            Series::new("cm_iv_90d", cm_iv_90d),
            Series::new("cm_interpolated", cm_interpolated),
            Series::new("cm_num_expirations", cm_num_expirations),
            Series::new("cm_spread_7_30", cm_spread_7_30),
            Series::new("cm_spread_30_60", cm_spread_30_60),
            Series::new("cm_spread_30_90", cm_spread_30_90),
        ])?;

        // Write to parquet
        let mut file = std::fs::File::create(output_path)?;
        ParquetWriter::new(&mut file).finish(&mut df.clone())?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use chrono::{DateTime, Utc};
    use cs_domain::{repositories::RepositoryError, value_objects::SpotPrice};
    use rust_decimal::Decimal;

    // Mock repositories for testing
    struct MockEquityRepo;
    #[async_trait]
    impl EquityDataRepository for MockEquityRepo {
        async fn get_spot_price(
            &self,
            _symbol: &str,
            _time: DateTime<Utc>,
        ) -> Result<SpotPrice, RepositoryError> {
            Ok(SpotPrice::new(Decimal::new(10000, 2), Utc::now())) // 100.00
        }

        async fn get_bars(
            &self,
            _symbol: &str,
            _date: NaiveDate,
        ) -> Result<Vec<cs_domain::EquityBar>, RepositoryError> {
            Ok(vec![])
        }
    }

    struct MockOptionsRepo;
    #[async_trait]
    impl OptionsDataRepository for MockOptionsRepo {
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
            _symbol: &str,
            _date: NaiveDate,
        ) -> Result<Vec<cs_domain::OptionBar>, RepositoryError> {
            Ok(vec![])
        }

        async fn get_option_minute_bars(
            &self,
            _symbol: &str,
            _date: NaiveDate,
        ) -> Result<Vec<cs_domain::OptionBar>, RepositoryError> {
            Ok(vec![])
        }

        async fn get_option_bars_at_time(
            &self,
            _symbol: &str,
            _time: chrono::DateTime<chrono::Utc>,
        ) -> Result<Vec<cs_domain::OptionBar>, RepositoryError> {
            Ok(vec![])
        }

        async fn get_option_bars_at_or_after_time(
            &self,
            _symbol: &str,
            _time: chrono::DateTime<chrono::Utc>,
            _max_forward_minutes: u32,
        ) -> Result<(Vec<cs_domain::OptionBar>, chrono::DateTime<chrono::Utc>), RepositoryError>
        {
            Err(RepositoryError::NotFound("mock".to_string()))
        }

        async fn get_available_expirations(
            &self,
            _underlying: &str,
            _as_of_date: NaiveDate,
        ) -> Result<Vec<NaiveDate>, RepositoryError> {
            Ok(vec![])
        }

        async fn get_available_strikes(
            &self,
            _underlying: &str,
            _expiration: NaiveDate,
            _as_of_date: NaiveDate,
        ) -> Result<Vec<cs_domain::value_objects::Strike>, RepositoryError> {
            Ok(vec![])
        }
    }

    #[test]
    fn test_use_case_creation() {
        let equity_repo = MockEquityRepo;
        let options_repo = MockOptionsRepo;
        let use_case = GenerateIvTimeSeriesUseCase::new(equity_repo, options_repo);
        assert_eq!(use_case.market_close.hour, 16);
    }
}
