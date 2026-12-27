//! Unified single-trade executor with hedging support.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::sync::Arc;

use cs_domain::{
    CompositeTrade, EarningsEvent, EquityDataRepository, HedgeConfig, OptionsDataRepository,
    TradeResult,
};

use crate::trade_simulator::TradeSimulator;
use cs_position::{ExecutableTrade, ExecutionConfig, HedgePathInput, HedgingEngine};

/// Unified executor for any trade type with optional hedging.
pub struct TradeExecutor<T>
where
    T: ExecutableTrade + CompositeTrade,
{
    options_repo: Arc<dyn OptionsDataRepository>,
    equity_repo: Arc<dyn EquityDataRepository>,
    pricer: T::Pricer,
    config: ExecutionConfig,

    // Hedging support
    hedge_config: Option<HedgeConfig>,

    // Attribution support (optional)
    attribution_config: Option<cs_domain::AttributionConfig>,
}

impl<T> TradeExecutor<T>
where
    T: ExecutableTrade + CompositeTrade + Clone,
{
    /// Create a new trade executor
    pub fn new(
        options_repo: Arc<dyn OptionsDataRepository>,
        equity_repo: Arc<dyn EquityDataRepository>,
        pricer: T::Pricer,
        config: ExecutionConfig,
    ) -> Self {
        Self {
            options_repo,
            equity_repo,
            pricer,
            config,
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
        let Some(symbol) = ExecutableTrade::symbol(trade) else {
            let dummy = TradeSimulator {
                options_repo: self.options_repo.as_ref(),
                equity_repo: self.equity_repo.as_ref(),
                symbol: event.map(|e| e.symbol.as_str()).unwrap_or_default(),
                entry_time,
                exit_time,
                config: &self.config,
            };
            return trade.to_failed_result(
                &dummy.failed_output(),
                event,
                cs_position::ExecutionError::InvalidSpread(
                    "trade has no legs (missing symbol)".into(),
                ),
            );
        };
        // 1. Execute trade using TradeSimulator
        let simulator = TradeSimulator {
            options_repo: self.options_repo.as_ref(),
            equity_repo: self.equity_repo.as_ref(),
            symbol,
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
                        symbol,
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
        .await
        .map_err(|e| e.to_string())?;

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
}
