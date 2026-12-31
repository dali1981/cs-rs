//! Shared-snapshot multi-vehicle matrix backtest runner.

use std::collections::BTreeMap;
use std::sync::Arc;

use cs_domain::{
    count_degraded_enrichments, count_degraded_trades, EnrichmentDegradation, HedgeCapitalBasis,
    MarginConfig, ReturnBasis, StructuredTradeResult,
};
use cs_strategy::{ComposedStrategy, SignalSpec, VehicleSpec};
use tracing::info;

use crate::backtest_use_case::{BacktestError, BacktestUseCase, TradeGenerationError};
use crate::runner::TradeExecutionOutcome;

pub(crate) mod event_execution;

#[cfg(test)]
mod attribution_and_strike_tests;
#[cfg(test)]
mod core_tests;
#[cfg(test)]
pub(crate) mod fixtures_tests;
#[cfg(test)]
mod lifecycle_and_expiry_tests;

use event_execution::EventExecutionContext;

/// Aggregated results across a shared-snapshot `(signal × vehicles)` matrix run.
#[derive(Debug)]
pub struct MatrixBacktestResult {
    pub signal_name: String,
    pub vehicles: Vec<String>,
    pub results: Vec<StructuredTradeResult>,
    pub dropped_events: Vec<(String, TradeGenerationError)>,
    pub total_opportunities: usize,
    pub return_basis: ReturnBasis,
    pub margin_config: MarginConfig,
    pub hedge_capital_basis: HedgeCapitalBasis,
    pub hedge_margin_rate: f64,
}

impl MatrixBacktestResult {
    /// Count how many executed trades recorded each enrichment degradation tag.
    pub fn degraded_enrichment_counts(&self) -> BTreeMap<EnrichmentDegradation, usize> {
        count_degraded_enrichments(self.results.iter().map(|r| &r.degraded_enrichments))
    }

    /// Number of executed trades with at least one degraded optional enrichment.
    pub fn degraded_trade_count(&self) -> usize {
        count_degraded_trades(self.results.iter().map(|r| &r.degraded_enrichments))
    }
}

impl BacktestUseCase {
    /// Execute a structure-blind `SignalSpec` across multiple `VehicleSpec`s sharing
    /// the exact same loaded events, `PreparedData` snapshot, and market-rule check.
    pub async fn execute_vehicle_matrix(
        &self,
        signal: &SignalSpec,
        vehicles: &[VehicleSpec],
    ) -> Result<MatrixBacktestResult, BacktestError> {
        self.execute_structured_vehicles(signal, vehicles, None)
            .await
    }

    /// Reject vehicles this data source or selector cannot execute, before any data is read.
    pub(crate) fn validate_vehicle_execution(
        &self,
        vehicles: &[VehicleSpec],
    ) -> Result<(), BacktestError> {
        let needs_bars = self
            .deps
            .exec_config
            .hedge_config
            .as_ref()
            .is_some_and(|h| {
                h.is_enabled()
                    && matches!(
                        h.delta_computation,
                        cs_domain::DeltaComputation::HistoricalAverageIV { .. }
                    )
            });
        if needs_bars && self.options.bars.is_none() {
            return Err(BacktestError::Config(
                "historical average IV hedging needs option day bars; this data source has none"
                    .to_string(),
            ));
        }

        self.deps
            .expiries
            .validate()
            .map_err(BacktestError::Config)?;
        if self.deps.selector.is_delta_selector() {
            let unsupported: Vec<&str> = vehicles
                .iter()
                .filter(|v| v.kind != cs_domain::StructureKind::Calendar)
                .map(|v| v.id.as_str())
                .collect();
            if !unsupported.is_empty() {
                return Err(BacktestError::Config(format!(
                    "delta strike selection is only supported for calendar vehicles; unsupported: {}",
                    unsupported.join(", ")
                )));
            }
        }
        for vehicle in vehicles {
            for leg in &vehicle.legs {
                if self.deps.expiries.get(&leg.expiry).is_none() {
                    return Err(BacktestError::Config(format!(
                        "vehicle '{}' references unknown expiry slot '{}'",
                        vehicle.id, leg.expiry
                    )));
                }
            }
        }

        Ok(())
    }

    pub(crate) fn event_context(
        &self,
        signal: &SignalSpec,
        vehicles: &[VehicleSpec],
        entry_metrics_strategy: Option<&ComposedStrategy>,
    ) -> EventExecutionContext {
        EventExecutionContext {
            signal: signal.clone(),
            vehicles: vehicles.to_vec(),
            entry_metrics_strategy: entry_metrics_strategy.cloned(),
            pricer: self.base_pricer(),
            exec_config: self.deps.exec_config.clone(),
            selector: Arc::clone(&self.deps.selector),
            criteria: self.deps.criteria,
            expiries: self.deps.expiries.clone(),
            options: self.options.clone(),
            equity_repo: Arc::clone(&self.equity_repo),
        }
    }

    pub(crate) async fn execute_structured_vehicles(
        &self,
        signal: &SignalSpec,
        vehicles: &[VehicleSpec],
        entry_metrics_strategy: Option<&ComposedStrategy>,
    ) -> Result<MatrixBacktestResult, BacktestError> {
        self.validate_vehicle_execution(vehicles)?;

        let filtered_events = self
            .load_and_filter_events(&signal.rules, &signal.name)
            .await?;

        let total_opportunities = filtered_events.len() * vehicles.len();
        let context = Arc::new(self.event_context(signal, vehicles, entry_metrics_strategy));
        let exec_config = &self.deps.exec_config;
        let per_event_outcomes =
            crate::batch::BatchRunner::try_run(filtered_events, self.deps.parallel, |tradable| {
                let context = Arc::clone(&context);
                async move { context.execute_event_across_vehicles(tradable).await }
            })
            .await?;

        let mut results = Vec::new();
        let mut dropped_events = Vec::new();
        for event_outcomes in per_event_outcomes {
            for (vehicle_id, outcome) in event_outcomes {
                match outcome {
                    TradeExecutionOutcome::Executed(result) => results.push(result),
                    TradeExecutionOutcome::Dropped(err) => dropped_events.push((vehicle_id, err)),
                }
            }
        }

        info!(
            signal = %signal.name,
            vehicles = vehicles.len(),
            total_opportunities,
            results_count = results.len(),
            dropped_count = dropped_events.len(),
            "Vehicle matrix backtest completed"
        );

        Ok(MatrixBacktestResult {
            signal_name: signal.name.clone(),
            vehicles: vehicles.iter().map(|v| v.id.clone()).collect(),
            results,
            dropped_events,
            total_opportunities,
            return_basis: self.deps.return_basis,
            margin_config: exec_config.margin_config.clone(),
            hedge_capital_basis: self.deps.hedge_capital_basis,
            hedge_margin_rate: self.deps.hedge_margin_rate,
        })
    }
}
