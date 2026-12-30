// Generate ATM IV time series with minute-aligned prices
//
// Computes IV using time-aligned option and spot prices:
// - Each option's last trade timestamp → get spot at that timestamp
// - Compute IV with perfectly aligned data

use chrono::{DateTime, NaiveDate, Utc};
use cs_domain::decimal_to_f64;
use std::collections::HashMap;
use std::sync::Arc;

use cs_analytics::{
    AtmIvComputer, AtmMethod, BSConfig, ConstantMaturityInterpolator, ExpirationIv,
    StraddlePriceComputer,
};
use cs_domain::{
    repositories::{EquityDataRepository, OptionBarRepository, RepositoryError},
    value_objects::{
        AtmIvConfig, AtmIvObservation, CallPut, HvConfig, IvInterpolationMethod, OptionBar,
    },
    MarketTime, TradingCalendar, TradingDate,
};

/// Counts of days and contracts skipped during minute-aligned IV generation, by reason.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MinuteAlignedSkipCounts {
    pub days_missing_options: usize,
    pub days_no_valid_options: usize,
    pub days_missing_spot: usize,
    pub contracts_missing_spot: usize,
    pub contracts_expired: usize,
    pub contracts_iv_solve_failed: usize,
    pub contracts_iv_out_of_bounds: usize,
}

/// Result of IV time series generation
#[derive(Debug)]
pub struct MinuteAlignedIvResult {
    pub symbol: String,
    pub observations: Vec<AtmIvObservation>,
    pub date_range: (NaiveDate, NaiveDate),
    pub total_days: usize,
    pub successful_days: usize,
    pub skip_counts: MinuteAlignedSkipCounts,
}

/// Errors during IV time series generation
#[derive(Debug, thiserror::Error)]
pub enum MinuteAlignedIvError {
    #[error("No spot price for {symbol} at {time}")]
    NoSpotPrice { symbol: String, time: DateTime<Utc> },
    #[error("No options data for {symbol} on {date}")]
    NoOptionsData { symbol: String, date: NaiveDate },
    #[error("Repository error: {0}")]
    Repository(#[from] RepositoryError),
    #[error("DataFrame column error: {0}")]
    DataFrameError(String),
    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),
}

/// Option point with timestamp
#[derive(Debug, Clone)]
struct TimestampedOption {
    strike: f64,
    expiration: NaiveDate,
    price: f64,
    is_call: bool,
    timestamp: DateTime<Utc>,
}

/// Use case for generating minute-aligned ATM IV time series
pub struct MinuteAlignedIvUseCase {
    equity_repo: Arc<dyn EquityDataRepository>,
    options_repo: Arc<dyn OptionBarRepository>,
    atm_computer: AtmIvComputer,
}

impl MinuteAlignedIvUseCase {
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
        }
    }

    /// Generate ATM IV time series for a single symbol over date range
    pub async fn execute(
        &self,
        symbol: &str,
        start_date: NaiveDate,
        end_date: NaiveDate,
        config: &AtmIvConfig,
        hv_config: Option<&HvConfig>,
    ) -> Result<MinuteAlignedIvResult, MinuteAlignedIvError> {
        let mut observations = Vec::new();
        let mut successful_days = 0;
        let mut total_days = 0;
        let mut skip_counts = MinuteAlignedSkipCounts::default();

        // Iterate through trading days in date range
        let mut current_date = start_date;
        while current_date <= end_date {
            if TradingCalendar::is_trading_day(current_date) {
                total_days += 1;

                // Non-NotFound repository errors stop the run loudly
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
                MinuteAlignedIvError::IoError(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Date overflow",
                ))
            })?;
        }

        // Enrich with historical volatility if requested
        if let Some(hv_cfg) = hv_config {
            self.enrich_with_hv(symbol, &mut observations, hv_cfg)
                .await?;
        }

        Ok(MinuteAlignedIvResult {
            symbol: symbol.to_string(),
            observations,
            date_range: (start_date, end_date),
            total_days,
            successful_days,
            skip_counts,
        })
    }

    /// Compute single ATM IV observation for a specific date
    /// Uses minute-aligned pricing: each option's last trade time → spot at that time
    async fn compute_observation(
        &self,
        symbol: &str,
        date: NaiveDate,
        config: &AtmIvConfig,
        skip_counts: &mut MinuteAlignedSkipCounts,
    ) -> Result<Option<AtmIvObservation>, MinuteAlignedIvError> {
        // Get minute-level option bars for the day
        let chain = match self.options_repo.get_option_minute_bars(symbol, date).await {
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

        // Extract timestamped options (last trade per contract)
        let options_with_timestamps = self.extract_timestamped_options(&chain)?;

        if options_with_timestamps.is_empty() {
            skip_counts.days_no_valid_options += 1;
            return Ok(None);
        }

        // Fetch representative EOD spot before contract-level work so missing days
        // are counted as missing spot days and corrupt equity files fail immediately.
        let representative_spot = match self.get_representative_spot(symbol, date).await {
            Ok(spot) => spot,
            Err(MinuteAlignedIvError::Repository(RepositoryError::NotFound(_))) => {
                skip_counts.days_missing_spot += 1;
                return Ok(None);
            }
            Err(e) => return Err(e),
        };

        // Compute IV for each contract with time-aligned spot price
        let mut iv_results: HashMap<(i64, NaiveDate), Vec<(f64, f64, bool)>> = HashMap::new();

        for opt in &options_with_timestamps {
            // Get spot price at the option's trade timestamp
            let spot_price = match self.equity_repo.get_spot_price(symbol, opt.timestamp).await {
                Ok(sp) => sp,
                Err(RepositoryError::NotFound(_)) => {
                    skip_counts.contracts_missing_spot += 1;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };

            // Calculate time to maturity
            let pricing_date = opt.timestamp.date_naive();
            let dte = (opt.expiration - pricing_date).num_days();
            if dte <= 0 {
                skip_counts.contracts_expired += 1;
                continue; // Skip expired
            }
            let ttm = dte as f64 / cs_analytics::YEAR_DAYS;

            // Note: Do NOT filter by target maturity here
            // For constant-maturity interpolation, we need ALL available expirations
            // to build a complete term structure. Filtering happens later in
            // build_term_structure (by min_dte) and during interpolation (by target matching)

            // Compute IV using Black-Scholes
            if opt.price <= 0.0 {
                continue;
            }

            let Some(spot_f64) = spot_price.try_to_f64() else {
                continue;
            };
            let iv = cs_analytics::bs_implied_volatility(
                opt.price,
                spot_f64,
                opt.strike,
                ttm,
                opt.is_call,
                &self.atm_computer.bs_config,
            );

            if let Some(iv_value) = iv {
                // Skip unreasonable IVs
                if iv_value < config.iv_min_bound || iv_value > config.iv_max_bound {
                    skip_counts.contracts_iv_out_of_bounds += 1;
                    continue;
                }

                // Store (strike, IV, is_call) grouped by (dte, expiration)
                iv_results.entry((dte, opt.expiration)).or_default().push((
                    opt.strike,
                    iv_value,
                    opt.is_call,
                ));
            } else {
                skip_counts.contracts_iv_solve_failed += 1;
            }
        }

        // Select ATM strikes for each maturity and compute average IV
        let Some(spot_f64) = decimal_to_f64(representative_spot) else {
            skip_counts.days_missing_spot += 1;
            return Ok(None);
        };
        let mut obs = AtmIvObservation::new(symbol.to_string(), date, representative_spot);

        // Convert ATM method
        let atm_method = match config.atm_strike_method {
            cs_domain::value_objects::AtmMethod::Closest => AtmMethod::Closest,
            cs_domain::value_objects::AtmMethod::BelowSpot => AtmMethod::BelowSpot,
            cs_domain::value_objects::AtmMethod::AboveSpot => AtmMethod::AboveSpot,
        };

        // Find and compute nearest expiration IV (>3 DTE to avoid expiry effects)
        if let Some((nearest_dte, nearest_exp)) = iv_results
            .keys()
            .filter(|(dte, _)| *dte > 3) // Only consider >3 DTE
            .min_by_key(|(dte, _)| *dte)
        {
            let contracts = &iv_results[&(*nearest_dte, *nearest_exp)];
            let strikes: Vec<f64> = contracts.iter().map(|(s, _, _)| *s).collect();

            if let Some(strike) = self.select_atm_strike(&strikes, spot_f64, atm_method) {
                let mut call_iv: Option<f64> = None;
                let mut put_iv: Option<f64> = None;

                for (s, iv, is_call) in contracts {
                    if (s - strike).abs() < 1e-6 {
                        if *is_call {
                            call_iv = Some(*iv);
                        } else {
                            put_iv = Some(*iv);
                        }
                    }
                }

                let avg_iv = match (call_iv, put_iv) {
                    (Some(c), Some(p)) => Some((c + p) / 2.0),
                    (Some(c), None) => Some(c),
                    (None, Some(p)) => Some(p),
                    (None, None) => None,
                };

                obs.atm_iv_nearest = avg_iv;
                obs.nearest_dte = Some(*nearest_dte);
            }
        }

        // Branch based on interpolation method
        match config.interpolation_method {
            IvInterpolationMethod::Rolling => {
                self.compute_rolling_ivs(&mut obs, &iv_results, spot_f64, config, atm_method);
            }
            IvInterpolationMethod::ConstantMaturity => {
                // Build term structure and compute CM IVs
                let term_structure =
                    self.build_term_structure(&iv_results, spot_f64, config, atm_method);
                self.compute_constant_maturity_ivs(&mut obs, &term_structure, config);

                // Also compute rolling for comparison
                self.compute_rolling_ivs(&mut obs, &iv_results, spot_f64, config, atm_method);
            }
        }

        // Compute straddle prices and expected moves
        self.compute_straddle_and_expected_move(
            &mut obs,
            &options_with_timestamps,
            date,
            atm_method,
        );

        // Calculate term spreads
        obs.calculate_spreads();

        Ok(Some(obs))
    }

    /// Extract timestamped options from minute bars slice.
    /// Groups by contract (strike, expiration, option_type) and takes the latest bar per group.
    fn extract_timestamped_options(
        &self,
        chain: &[OptionBar],
    ) -> Result<Vec<TimestampedOption>, MinuteAlignedIvError> {
        // For each contract key, keep the bar with the latest timestamp
        let mut latest: std::collections::HashMap<
            (u64, NaiveDate, bool),
            (DateTime<Utc>, &OptionBar),
        > = std::collections::HashMap::new();

        for bar in chain {
            let ts = match bar.timestamp {
                Some(ts) => ts,
                None => continue,
            };
            if bar.close.map_or(true, |c| c <= 0.0) || bar.strike <= 0.0 {
                continue;
            }
            let key = (
                bar.strike.to_bits(),
                bar.expiration,
                matches!(bar.option_type, CallPut::Call),
            );
            let should_update = latest.get(&key).map_or(true, |(prev_ts, _)| ts > *prev_ts);
            if should_update {
                latest.insert(key, (ts, bar));
            }
        }

        let options: Vec<TimestampedOption> = latest
            .into_values()
            .filter_map(|(ts, bar)| {
                let close = bar.close.filter(|&c| c > 0.0)?;
                Some(TimestampedOption {
                    strike: bar.strike,
                    expiration: bar.expiration,
                    price: close,
                    is_call: matches!(bar.option_type, CallPut::Call),
                    timestamp: ts,
                })
            })
            .collect();

        Ok(options)
    }

    /// Get representative spot price for the day (last available)
    async fn get_representative_spot(
        &self,
        symbol: &str,
        date: NaiveDate,
    ) -> Result<rust_decimal::Decimal, MinuteAlignedIvError> {
        // Use EOD time as representative
        let eod_time = TradingDate::from_naive_date(date)
            .with_time(&MarketTime::MARKET_CLOSE)
            .to_datetime_utc();

        let spot = self.equity_repo.get_spot_price(symbol, eod_time).await?;

        Ok(spot.value)
    }

    /// Select ATM strike based on method
    fn select_atm_strike(
        &self,
        strikes: &[f64],
        spot_price: f64,
        method: AtmMethod,
    ) -> Option<f64> {
        if strikes.is_empty() {
            return None;
        }

        let mut unique_strikes = strikes.to_vec();
        unique_strikes.sort_by(|a, b| a.total_cmp(b));
        unique_strikes.dedup();

        match method {
            AtmMethod::Closest => unique_strikes
                .iter()
                .min_by(|a, b| {
                    let diff_a = (spot_price - **a).abs();
                    let diff_b = (spot_price - **b).abs();
                    diff_a.total_cmp(&diff_b)
                })
                .copied(),
            AtmMethod::BelowSpot => unique_strikes
                .iter()
                .filter(|&&s| s <= spot_price)
                .max_by(|a, b| a.total_cmp(b))
                .copied(),
            AtmMethod::AboveSpot => unique_strikes
                .iter()
                .filter(|&&s| s >= spot_price)
                .min_by(|a, b| a.total_cmp(b))
                .copied(),
        }
    }

    /// Compute rolling TTE IVs from iv_results HashMap
    fn compute_rolling_ivs(
        &self,
        obs: &mut AtmIvObservation,
        iv_results: &HashMap<(i64, NaiveDate), Vec<(f64, f64, bool)>>,
        spot_price: f64,
        config: &AtmIvConfig,
        atm_method: AtmMethod,
    ) {
        for (dte, expiration) in iv_results.keys() {
            let contracts = &iv_results[&(*dte, *expiration)];

            // Select ATM strike
            let strikes: Vec<f64> = contracts.iter().map(|(s, _, _)| *s).collect();
            let atm_strike = self.select_atm_strike(&strikes, spot_price, atm_method);

            if let Some(strike) = atm_strike {
                // Average call and put IV at this strike
                let mut call_iv: Option<f64> = None;
                let mut put_iv: Option<f64> = None;

                for (s, iv, is_call) in contracts {
                    if (s - strike).abs() < 1e-6 {
                        if *is_call {
                            call_iv = Some(*iv);
                        } else {
                            put_iv = Some(*iv);
                        }
                    }
                }

                let avg_iv = match (call_iv, put_iv) {
                    (Some(c), Some(p)) => Some((c + p) / 2.0),
                    (Some(c), None) => Some(c),
                    (None, Some(p)) => Some(p),
                    (None, None) => None,
                };

                // Assign to observation based on target DTE
                if (*dte - 30).abs() <= config.maturity_tolerance as i64 {
                    obs.atm_iv_30d = avg_iv;
                } else if (*dte - 60).abs() <= config.maturity_tolerance as i64 {
                    obs.atm_iv_60d = avg_iv;
                } else if (*dte - 90).abs() <= config.maturity_tolerance as i64 {
                    obs.atm_iv_90d = avg_iv;
                }
            }
        }
    }

    /// Build ExpirationIv term structure from iv_results HashMap
    fn build_term_structure(
        &self,
        iv_results: &HashMap<(i64, NaiveDate), Vec<(f64, f64, bool)>>,
        spot_price: f64,
        config: &AtmIvConfig,
        atm_method: AtmMethod,
    ) -> Vec<ExpirationIv> {
        let mut term_structure = Vec::new();

        for ((dte, expiration), contracts) in iv_results {
            // Filter out expirations below min_dte
            if *dte <= config.min_dte {
                continue;
            }

            // Select ATM strike
            let strikes: Vec<f64> = contracts.iter().map(|(s, _, _)| *s).collect();
            let atm_strike = self.select_atm_strike(&strikes, spot_price, atm_method);

            if let Some(strike) = atm_strike {
                // Average call and put IV at this strike
                let mut call_iv: Option<f64> = None;
                let mut put_iv: Option<f64> = None;

                for (s, iv, is_call) in contracts {
                    if (s - strike).abs() < 1e-6 {
                        if *is_call {
                            call_iv = Some(*iv);
                        } else {
                            put_iv = Some(*iv);
                        }
                    }
                }

                let avg_iv = match (call_iv, put_iv) {
                    (Some(c), Some(p)) => (c + p) / 2.0,
                    (Some(c), None) => c,
                    (None, Some(p)) => p,
                    (None, None) => continue,
                };

                term_structure.push(ExpirationIv {
                    expiration: *expiration,
                    dte: *dte,
                    atm_iv: avg_iv,
                    atm_strike: strike,
                });
            }
        }

        // Sort by DTE ascending
        term_structure.sort_by_key(|e| e.dte);
        term_structure
    }

    /// Compute constant-maturity IVs via variance interpolation
    fn compute_constant_maturity_ivs(
        &self,
        obs: &mut AtmIvObservation,
        term_structure: &[ExpirationIv],
        config: &AtmIvConfig,
    ) {
        if term_structure.is_empty() {
            return;
        }

        obs.cm_num_expirations = Some(term_structure.len());

        // Interpolate to target maturities
        let cm_results = ConstantMaturityInterpolator::interpolate_many(
            term_structure,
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
    }

    /// Compute straddle price and expected move from timestamped options
    fn compute_straddle_and_expected_move(
        &self,
        obs: &mut AtmIvObservation,
        options: &[TimestampedOption],
        date: NaiveDate,
        atm_method: AtmMethod,
    ) {
        if options.is_empty() {
            return;
        }

        let Some(spot_f64) = decimal_to_f64(obs.spot) else {
            return;
        };
        if spot_f64 <= 0.0 {
            return;
        }

        // Convert to format expected by StraddlePriceComputer
        let option_data: Vec<(f64, NaiveDate, f64, bool)> = options
            .iter()
            .map(|o| (o.strike, o.expiration, o.price, o.is_call))
            .collect();

        // Convert ATM method
        let straddle_atm_method = match atm_method {
            AtmMethod::Closest => cs_analytics::AtmMethod::Closest,
            AtmMethod::BelowSpot => cs_analytics::AtmMethod::BelowSpot,
            AtmMethod::AboveSpot => cs_analytics::AtmMethod::AboveSpot,
        };

        // Compute straddle for nearest expiration
        if let Some(straddle_nearest) = StraddlePriceComputer::compute_straddle(
            &option_data,
            spot_f64,
            date,
            None, // No target DTE, use nearest
            1,    // Min DTE
            straddle_atm_method,
        ) {
            obs.straddle_price_nearest = Some(straddle_nearest.straddle_price);
            obs.expected_move_pct = Some(StraddlePriceComputer::expected_move(
                straddle_nearest.straddle_price,
                spot_f64,
            ));
            obs.expected_move_85_pct = Some(StraddlePriceComputer::expected_move_85(
                straddle_nearest.straddle_price,
                spot_f64,
            ));
        }

        // Compute straddle for 30-day options (with 7-day tolerance)
        if let Some(straddle_30d) = StraddlePriceComputer::compute_straddle_for_dte(
            &option_data,
            spot_f64,
            date,
            30, // Target 30 DTE
            7,  // Tolerance
            straddle_atm_method,
        ) {
            obs.straddle_price_30d = Some(straddle_30d.straddle_price);
            obs.expected_move_30d_pct = Some(StraddlePriceComputer::expected_move(
                straddle_30d.straddle_price,
                spot_f64,
            ));
        }
    }

    /// Enrich observations with historical volatility calculations using trading-day closes.
    async fn enrich_with_hv(
        &self,
        symbol: &str,
        observations: &mut [AtmIvObservation],
        hv_config: &HvConfig,
    ) -> Result<(), MinuteAlignedIvError> {
        let Some((first, rest)) = observations.split_first() else {
            return Ok(());
        };
        let (first_date, last_date) = rest.iter().fold((first.date, first.date), |(lo, hi), o| {
            (lo.min(o.date), hi.max(o.date))
        });
        let max_window = hv_config
            .windows
            .iter()
            .max()
            .copied()
            .unwrap_or(60)
            .max(hv_config.min_data_points);
        let after_last = last_date.succ_opt().ok_or_else(|| {
            MinuteAlignedIvError::IoError(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Date overflow",
            ))
        })?;
        let span_trading_days = TradingCalendar::trading_days_between(first_date, last_date)
            .count()
            .max(1);

        let bars = self
            .equity_repo
            .get_daily_closes(symbol, after_last, span_trading_days + max_window + 1)
            .await?;

        let mut daily_closes = std::collections::BTreeMap::new();
        for bar in bars {
            let date = bar
                .timestamp
                .with_timezone(&cs_domain::datetime::EASTERN)
                .date_naive();
            daily_closes.insert(date, bar.close);
        }

        // For each observation, compute HV from trading-day closes up to and including obs.date
        for obs in observations.iter_mut() {
            let prices: Vec<f64> = daily_closes
                .range(..=obs.date)
                .map(|(_, &close)| close)
                .collect();

            // Skip if not enough data
            if prices.len() < hv_config.min_data_points {
                continue;
            }

            // Compute HV for each window
            for &window in &hv_config.windows {
                if prices.len() < window + 1 {
                    continue;
                }

                let hv = cs_analytics::realized_volatility(
                    &prices,
                    window,
                    hv_config.annualization_factor,
                );

                // Assign to appropriate field
                match window {
                    10 => obs.hv_10d = hv,
                    20 => obs.hv_20d = hv,
                    30 => obs.hv_30d = hv,
                    60 => obs.hv_60d = hv,
                    _ => {} // Other windows not stored
                }
            }

            // Calculate IV-HV spread if we have both values
            if let (Some(cm_iv_30d), Some(hv_30d)) = (obs.cm_iv_30d, obs.hv_30d) {
                obs.iv_hv_spread_30d = Some(cm_iv_30d - hv_30d);
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use cs_domain::{
        repositories::RepositoryError,
        testing::{StubEquityRepo, StubOptionsRepo},
        value_objects::SpotPrice,
    };
    use rust_decimal::Decimal;

    fn option_bar(date: NaiveDate) -> OptionBar {
        OptionBar {
            strike: 100.0,
            expiration: date + chrono::Duration::days(30),
            option_type: CallPut::Call,
            close: Some(5.0),
            timestamp: Some(Utc.with_ymd_and_hms(2025, 2, 25, 16, 0, 0).unwrap()),
        }
    }

    #[tokio::test]
    async fn app11_minute_aligned_iv_fails_loudly_on_non_not_found_repo_errors() {
        let d = NaiveDate::from_ymd_opt(2025, 2, 25).unwrap();
        let cfg = AtmIvConfig::default();

        // 1. Corrupt option minute bars
        let uc_opts = MinuteAlignedIvUseCase::new(
            StubEquityRepo::constant_spot(Decimal::from(100)),
            StubOptionsRepo::failing(|| RepositoryError::Storage("corrupt options".into())),
        );
        assert!(
            uc_opts.execute("AAPL", d, d, &cfg, None).await.is_err(),
            "corrupt option bars must return Err, not Ok with 0 observations"
        );

        // 2. Corrupt per-contract spot read
        let opt_ts = Utc.with_ymd_and_hms(2025, 2, 25, 16, 0, 0).unwrap();
        let uc_spot = MinuteAlignedIvUseCase::new(
            StubEquityRepo::new().with_spot(move |_, time| {
                if time == opt_ts {
                    Err(RepositoryError::Storage("corrupt equity".into()))
                } else {
                    Ok(SpotPrice::new(Decimal::from(100), time))
                }
            }),
            StubOptionsRepo::new().with_static_bars(vec![option_bar(d)]),
        );
        assert!(
            uc_spot.execute("AAPL", d, d, &cfg, None).await.is_err(),
            "corrupt per-contract spot must return Err"
        );

        // 3. Corrupt HV bars read
        let hv_cfg = HvConfig {
            windows: vec![20],
            ..Default::default()
        };
        let uc_hv = MinuteAlignedIvUseCase::new(
            StubEquityRepo::constant_spot(Decimal::from(100))
                .with_bars(|_, _| Err(RepositoryError::Storage("corrupt hv bars".into()))),
            StubOptionsRepo::new().with_static_bars(vec![option_bar(d)]),
        );
        assert!(
            uc_hv
                .execute("AAPL", d, d, &cfg, Some(&hv_cfg))
                .await
                .is_err(),
            "corrupt HV bars must return Err"
        );
    }

    #[tokio::test]
    async fn app11_minute_aligned_iv_counts_skips_by_reason() {
        let d = NaiveDate::from_ymd_opt(2025, 2, 25).unwrap();
        let ts_ok = Utc.with_ymd_and_hms(2025, 2, 25, 16, 0, 0).unwrap();
        let ts_miss = Utc.with_ymd_and_hms(2025, 2, 25, 16, 1, 0).unwrap();
        let bars = vec![
            // missing spot
            OptionBar {
                strike: 102.0,
                expiration: d + chrono::Duration::days(30),
                option_type: CallPut::Call,
                close: Some(5.0),
                timestamp: Some(ts_miss),
            },
            // expired (dte <= 0)
            OptionBar {
                strike: 101.0,
                expiration: d,
                option_type: CallPut::Call,
                close: Some(1.0),
                timestamp: Some(ts_ok),
            },
            // IV solve fails (price below intrinsic: call strike 50 with spot 100, close 1.0)
            OptionBar {
                strike: 50.0,
                expiration: d + chrono::Duration::days(30),
                option_type: CallPut::Call,
                close: Some(1.0),
                timestamp: Some(ts_ok),
            },
            // valid option
            OptionBar {
                strike: 100.0,
                expiration: d + chrono::Duration::days(30),
                option_type: CallPut::Call,
                close: Some(5.0),
                timestamp: Some(ts_ok),
            },
        ];
        let cfg = AtmIvConfig::default();
        let uc = MinuteAlignedIvUseCase::new(
            StubEquityRepo::new().with_spot(move |_, time| {
                if time == ts_miss {
                    Err(RepositoryError::NotFound("no spot".into()))
                } else {
                    Ok(SpotPrice::new(Decimal::from(100), time))
                }
            }),
            StubOptionsRepo::new().with_static_bars(bars),
        );
        let res = uc.execute("AAPL", d, d, &cfg, None).await.unwrap();
        assert_eq!(res.total_days, 1);
        assert_eq!(res.successful_days, 1);
        assert_eq!(res.skip_counts.contracts_missing_spot, 1);
        assert_eq!(res.skip_counts.contracts_expired, 1);
        assert_eq!(res.skip_counts.contracts_iv_solve_failed, 1);
    }

    #[tokio::test]
    async fn app12_hv_60d_lookback_counts_trading_days_not_calendar_days() {
        let obs_date = NaiveDate::from_ymd_opt(2025, 4, 1).unwrap();
        let step = 0.25_f64 / 252.0_f64.sqrt();
        let mut trading_days = vec![obs_date];
        let mut d = obs_date;
        for _ in 0..64 {
            d = TradingCalendar::previous_trading_day(d);
            trading_days.push(d);
        }
        trading_days.reverse(); // oldest first, 65 trading days ending on obs_date

        let mut closes_by_day = HashMap::new();
        let mut ordered_closes = Vec::new();
        let mut log_px = 100.0_f64.ln();
        for (i, day) in trading_days.iter().enumerate() {
            let px = log_px.exp();
            closes_by_day.insert(*day, px);
            ordered_closes.push(px);
            log_px += if i % 2 == 0 { step } else { -step };
        }

        let ts = cs_domain::datetime::eastern_to_utc(
            obs_date,
            chrono::NaiveTime::from_hms_opt(12, 0, 0).unwrap(),
        );
        let opt = OptionBar {
            strike: ordered_closes.last().unwrap().round(),
            expiration: obs_date + chrono::Duration::days(30),
            option_type: CallPut::Call,
            close: Some(5.0),
            timestamp: Some(ts),
        };
        let cfg = AtmIvConfig::default();
        let hv_cfg = HvConfig {
            windows: vec![10, 20, 30, 60],
            ..Default::default()
        };
        let uc = MinuteAlignedIvUseCase::new(
            StubEquityRepo::new().with_daily_closes(closes_by_day),
            StubOptionsRepo::new().with_static_bars(vec![opt]),
        );
        let res = uc
            .execute("AAPL", obs_date, obs_date, &cfg, Some(&hv_cfg))
            .await
            .unwrap();
        assert_eq!(res.observations.len(), 1);
        let expected_60 =
            cs_analytics::realized_volatility(&ordered_closes, 60, hv_cfg.annualization_factor)
                .unwrap();
        let actual_60 = res.observations[0]
            .hv_60d
            .expect("hv_60d must be populated when 65 prior trading days exist");
        assert!(
            (actual_60 - expected_60).abs() < 1e-12,
            "hv_60d mismatch: actual={actual_60} expected={expected_60}"
        );
    }
}
