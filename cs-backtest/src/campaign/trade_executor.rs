//! Unified trade executor with hedging support
//!
//! This executor combines the capabilities of:
//! - RollingExecutor: Generic rolling execution for any trade type
//! - TradeOrchestrator: Delta hedging for trade results
//!
//! Key improvement: Rolling execution now supports hedging!

use chrono::{DateTime, NaiveDate, NaiveTime, Utc, Weekday};
use rust_decimal::Decimal;
use std::sync::Arc;

use cs_domain::{
    CompositeTrade, EarningsEvent, EquityDataRepository, HedgeConfig, MarketTime,
    OptionsDataRepository, RollPeriod, RollPolicy, RollReason, RollableTrade, RollingResult,
    TradeFactory, TradeResult, TradingCalendar,
};

use crate::trade_simulator::TradeSimulator;
use cs_position::{ExecutableTrade, ExecutionConfig, HedgePathInput, HedgingEngine};

/// Unified executor for any trade type with optional hedging
///
/// Supports:
/// - Single trade execution
/// - Rolling execution
/// - Optional delta hedging for both modes
///
/// # Example
/// ```ignore
/// // Create executor with hedging
/// let executor = TradeExecutor::<Straddle>::new(...)
///     .with_hedging(hedge_config, timing_strategy);
///
/// // Execute rolling with hedging (NEW!)
/// let result = executor.execute_rolling("AAPL", ...).await;
/// ```
pub struct TradeExecutor<T>
where
    T: RollableTrade + ExecutableTrade + CompositeTrade,
{
    options_repo: Arc<dyn OptionsDataRepository>,
    equity_repo: Arc<dyn EquityDataRepository>,
    pricer: T::Pricer,
    trade_factory: Arc<dyn TradeFactory>,
    config: ExecutionConfig,

    // Rolling support
    roll_policy: Option<RollPolicy>,

    // Hedging support (was missing from RollingExecutor!)
    hedge_config: Option<HedgeConfig>,

    // Attribution support (optional)
    attribution_config: Option<cs_domain::AttributionConfig>,
}

impl<T> TradeExecutor<T>
where
    T: RollableTrade + ExecutableTrade + CompositeTrade + Clone,
{
    /// Create a new trade executor
    pub fn new(
        options_repo: Arc<dyn OptionsDataRepository>,
        equity_repo: Arc<dyn EquityDataRepository>,
        pricer: T::Pricer,
        trade_factory: Arc<dyn TradeFactory>,
        config: ExecutionConfig,
    ) -> Self {
        Self {
            options_repo,
            equity_repo,
            pricer,
            trade_factory,
            config,
            roll_policy: None,
            hedge_config: None,
            attribution_config: None,
        }
    }

    /// Enable hedging (builder pattern)
    pub fn with_hedging(mut self, config: HedgeConfig) -> Self {
        self.hedge_config = Some(config);
        self
    }

    /// Enable P&L attribution (builder pattern)
    ///
    /// Attribution requires hedging to be enabled (`with_hedging`). Within a
    /// hedged run, daily attribution runs mechanically on every executed trade,
    /// both hedged (`rehedge_count() > 0`) and unhedged (`rehedge_count() == 0`).
    pub fn with_attribution(mut self, config: cs_domain::AttributionConfig) -> Self {
        self.attribution_config = Some(config);
        self
    }

    /// Set roll policy for rolling execution (builder pattern)
    pub fn with_roll_policy(mut self, policy: RollPolicy) -> Self {
        self.roll_policy = Some(policy);
        self
    }

    /// Execute a single trade with optional hedging
    ///
    /// Works for ANY trade implementing ExecutableTrade
    ///
    /// `event` is optional to support non-earnings scenarios like rolling trades.
    pub async fn execute(
        &self,
        trade: &T,
        event: Option<&EarningsEvent>,
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
    ) -> <T as ExecutableTrade>::Result {
        // 1. Execute trade using TradeSimulator
        let simulator = TradeSimulator {
            options_repo: self.options_repo.as_ref(),
            equity_repo: self.equity_repo.as_ref(),
            symbol: ExecutableTrade::symbol(trade),
            entry_time,
            exit_time,
            config: &self.config,
        };

        let mut result = match simulator.run(trade, &self.pricer).await {
            Ok(raw) => {
                let mut result = trade.to_result(
                    raw.entry_pricing.clone(),
                    raw.exit_pricing.clone(),
                    &raw.output,
                    event,
                );
                // Apply trading costs (post-processing pattern)
                if self.config.has_trading_costs() {
                    self.config.apply_trading_costs(
                        &mut result,
                        &raw.entry_pricing,
                        &raw.exit_pricing,
                        ExecutableTrade::symbol(trade),
                        raw.output.entry_spot,
                        raw.output.exit_spot,
                        raw.output.entry_time,
                        raw.output.exit_time,
                        T::trade_type(),
                    );
                }
                result
            }
            Err(err) => trade.to_failed_result(&simulator.failed_output(), event, err),
        };

        // 2. Apply hedging if enabled and trade succeeded
        if result.success() {
            if let Some(ref hedge_config) = self.hedge_config {
                tracing::info!(
                    symbol = %result.symbol(),
                    strategy = ?hedge_config.strategy,
                    delta_mode = ?hedge_config.delta_computation,
                    "Applying hedging"
                );

                // A configured hedge that fails fails the trade: kept, its
                // unhedged P&L would be reported as a hedged result (RS-0.4)
                if let Err(e) = self
                    .apply_hedging(trade, &mut result, entry_time, exit_time)
                    .await
                {
                    tracing::warn!("Hedging failed: {}", e);
                    return trade.to_failed_result(
                        &simulator.failed_output(),
                        event,
                        cs_position::ExecutionError::HedgeFailed(e),
                    );
                }
            }
        }

        result
    }

    /// Execute rolling strategy with optional hedging
    ///
    /// KEY IMPROVEMENT: This now supports hedging, which RollingExecutor couldn't do!
    pub async fn execute_rolling(
        &self,
        symbol: &str,
        start_date: NaiveDate,
        end_date: NaiveDate,
        entry_time: MarketTime,
        exit_time: MarketTime,
    ) -> RollingResult {
        let roll_policy = self.roll_policy.clone().unwrap_or(RollPolicy::Weekly {
            roll_day: Weekday::Fri,
        });

        let mut rolls = Vec::new();
        let mut current_date = start_date;

        // Ensure we start on a trading day
        if !TradingCalendar::is_trading_day(current_date) {
            current_date = TradingCalendar::next_trading_day(current_date);
        }

        while current_date < end_date {
            // Construct trade using trait method
            let entry_dt = self.to_datetime(current_date, entry_time);
            let min_expiration = current_date + chrono::Duration::days(1);

            let trade = match T::create(
                self.trade_factory.as_ref(),
                symbol,
                entry_dt,
                min_expiration,
            )
            .await
            {
                Ok(t) => t,
                Err(e) => {
                    tracing::warn!("Failed to create trade at {}: {}", current_date, e);
                    current_date = TradingCalendar::next_trading_day(current_date);
                    continue;
                }
            };

            // Determine exit date based on roll policy
            let (exit_date, roll_reason) =
                self.determine_exit_date(current_date, end_date, trade.expiration(), &roll_policy);

            let exit_dt = self.to_datetime(exit_date, exit_time);

            // Execute WITH HEDGING (no earnings event for rolling trades)
            let result = self.execute(&trade, None, entry_dt, exit_dt).await;

            // Convert to roll period (now includes hedge data!)
            let roll_period = self.to_roll_period(&trade, result, roll_reason);
            rolls.push(roll_period);

            // Move to next roll date
            current_date = TradingCalendar::next_trading_day(exit_date);
        }

        let trade_type = std::any::type_name::<T>()
            .split("::")
            .last()
            .unwrap_or("unknown")
            .to_lowercase();

        RollingResult::from_rolls(
            symbol.to_string(),
            start_date,
            end_date,
            roll_policy.description(),
            trade_type,
            rolls,
        )
    }

    /// Apply hedging to any trade result via `cs_position::HedgingEngine`.
    async fn apply_hedging(
        &self,
        trade: &T,
        result: &mut <T as ExecutableTrade>::Result,
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
    ) -> Result<(), String> {
        let hedge_config = self.hedge_config.as_ref().ok_or("Hedge config not set")?;

        let symbol = result.symbol();
        let entry_spot = result.spot_at_entry();
        let exit_spot = result.spot_at_exit();
        let attribution_enabled = self
            .attribution_config
            .as_ref()
            .map(|c| c.enabled)
            .unwrap_or(false);

        let hedge_position = HedgingEngine::simulate_hedge_path(
            trade,
            &HedgePathInput {
                symbol,
                entry_time,
                exit_time,
                entry_spot,
                exit_spot: Some(exit_spot),
                entry_delta: result.net_delta(),
                entry_gamma: result.net_gamma(),
                entry_iv: result.entry_iv().map(|iv| iv.primary),
                exit_iv: result.exit_iv().map(|iv| iv.primary),
                attribution_enabled,
            },
            hedge_config,
            Arc::clone(&self.options_repo),
            Arc::clone(&self.equity_repo),
        )
        .await?;

        let hedge_pnl = hedge_position.try_calculate_pnl(exit_spot)?;
        let total_pnl = result.pnl() + hedge_pnl - hedge_position.total_cost;

        // Compute attribution mechanically for every trade when enabled
        // (both hedged trades with rehedge_count > 0 and unhedged trades with rehedge_count == 0)
        let attribution = if attribution_enabled {
            match self
                .compute_attribution(
                    trade,
                    &hedge_position,
                    entry_time,
                    exit_time,
                    total_pnl,
                    result.entry_iv().map(|iv| iv.primary),
                )
                .await
            {
                Ok(attr) => Some(attr),
                Err(e) => {
                    tracing::warn!("Attribution failed for {}: {}", symbol, e);
                    None
                }
            }
        } else {
            None
        };

        // Apply results
        tracing::debug!(
            symbol = %symbol,
            rehedge_count = hedge_position.rehedge_count(),
            attribution_present = attribution.is_some(),
            "Hedge position stats before apply"
        );

        if hedge_position.rehedge_count() > 0 || attribution.is_some() {
            tracing::info!(
                symbol = %symbol,
                hedge_pnl = %hedge_pnl,
                total_cost = %hedge_position.total_cost,
                total_pnl = %total_pnl,
                "Applied hedge results"
            );
            result.apply_hedge_results(hedge_position, hedge_pnl, total_pnl, attribution);
        } else {
            tracing::debug!(
                symbol = %symbol,
                "No hedges executed - hedge_position.rehedge_count() == 0"
            );
        }

        Ok(())
    }

    /// Compute P&L attribution from hedge history
    ///
    /// Delegates to standalone `compute_position_attribution` function.
    async fn compute_attribution(
        &self,
        trade: &T,
        hedge_position: &cs_domain::HedgePosition,
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
        actual_pnl: Decimal,
        entry_iv: Option<f64>,
    ) -> Result<cs_domain::PositionAttribution, String> {
        let attr_config = self
            .attribution_config
            .as_ref()
            .ok_or("Attribution config not set")?;

        let contract_multiplier = self
            .hedge_config
            .as_ref()
            .map(|c| c.contract_multiplier)
            .unwrap_or(100);

        cs_position::compute_position_attribution(
            trade.clone(),
            hedge_position,
            entry_time,
            exit_time,
            actual_pnl,
            attr_config,
            entry_iv,
            self.options_repo.clone(),
            self.equity_repo.clone(),
            contract_multiplier,
        )
        .await
    }

    /// Determine when to exit based on roll policy and expiration
    fn determine_exit_date(
        &self,
        entry_date: NaiveDate,
        campaign_end: NaiveDate,
        expiration: NaiveDate,
        roll_policy: &RollPolicy,
    ) -> (NaiveDate, RollReason) {
        if campaign_end <= entry_date {
            return (entry_date, RollReason::EndOfCampaign);
        }

        let next_roll = roll_policy
            .next_roll_date(entry_date)
            .unwrap_or(campaign_end);

        let exit_date = next_roll.min(expiration).min(campaign_end);

        let reason = if exit_date >= campaign_end {
            RollReason::EndOfCampaign
        } else if exit_date >= expiration {
            RollReason::Expiry
        } else {
            RollReason::Scheduled
        };

        (exit_date, reason)
    }

    /// Convert execution result to roll period
    fn to_roll_period(
        &self,
        trade: &T,
        result: <T as ExecutableTrade>::Result,
        roll_reason: RollReason,
    ) -> RollPeriod {
        let iv_change = result.iv_change();

        RollPeriod {
            entry_date: result.entry_time().date_naive(),
            exit_date: result.exit_time().date_naive(),
            strike: trade.strike(),
            expiration: trade.expiration(),

            entry_debit: result.entry_cost(),
            exit_credit: result.exit_value(),
            pnl: result.pnl(),

            spot_at_entry: result.spot_at_entry(),
            spot_at_exit: result.spot_at_exit(),
            spot_move_pct: ((result.spot_at_exit() - result.spot_at_entry())
                / result.spot_at_entry()
                * 100.0),

            // Greeks from result
            net_delta: result.net_delta(),
            net_gamma: result.net_gamma(),
            net_theta: None, // Could be added to TradeResult trait if needed
            net_vega: None,

            // IV now derived automatically from CompositeIV!
            iv_entry: result.entry_iv().map(|iv| iv.primary),
            iv_exit: result.exit_iv().map(|iv| iv.primary),
            iv_change: iv_change.map(|c| c.primary_change),

            // P&L attribution
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,

            // Hedging (NOW POPULATED!)
            hedge_pnl: result.hedge_pnl(),
            hedge_count: result
                .hedge_position()
                .map(|p| p.rehedge_count())
                .unwrap_or(0),
            transaction_cost: result
                .hedge_position()
                .map(|p| p.total_cost)
                .unwrap_or(Decimal::ZERO),

            roll_reason,
            position_attribution: None,

            // Extract realized vol metrics from hedge position (Phase 1c)
            realized_vol_metrics: result
                .hedge_position()
                .and_then(|hp| hp.realized_vol_metrics.clone()),

            // Extract capital metrics from hedge position (Phase 2b + Issue B/D fix)
            hedge_capital: {
                let margin_rate = self
                    .hedge_config
                    .as_ref()
                    .map(|c| c.margin_rate)
                    .unwrap_or(cs_domain::DEFAULT_HEDGE_MARGIN_RATE);
                result.hedge_position().and_then(|hp| {
                    use cs_domain::entities::rolling_result::HedgeCapitalMetrics;
                    Some(HedgeCapitalMetrics {
                        peak_long_shares: hp.peak_long_shares,
                        peak_short_shares: hp.peak_short_shares,
                        avg_hedge_price: hp.avg_hedge_price,
                        peak_long_spot: hp.peak_long_spot,
                        peak_short_spot: hp.peak_short_spot,
                        long_capital: hp.long_hedge_capital()?,
                        short_margin: hp.short_hedge_margin(margin_rate)?,
                    })
                })
            },

            // Detailed hedge trades with per-trade metrics (includes unwind at exit)
            hedge_trade_details: result.hedge_position().and_then(|hp| {
                let gamma = result.net_gamma();
                let entry_spot = result.spot_at_entry();
                let exit_spot = result.spot_at_exit();
                let exit_time = result.exit_time();
                hp.build_trade_details(gamma, entry_spot, exit_spot, exit_time)
                    .ok()
            }),
        }
    }

    /// Convert date + time to UTC DateTime
    fn to_datetime(&self, date: NaiveDate, time: MarketTime) -> DateTime<Utc> {
        use cs_domain::datetime::eastern_to_utc;

        let naive_time = NaiveTime::from_hms_opt(time.hour as u32, time.minute as u32, 0)
            .unwrap_or_else(|| NaiveTime::from_hms_opt(15, 45, 0).unwrap());

        eastern_to_utc(date, naive_time)
    }
}
