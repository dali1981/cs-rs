//! One event's execution across every vehicle, sharing one market snapshot.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, NaiveDate, Utc};
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::{
    EarningsEvent, EquityDataRepository, ExpirySchedule, OptionDataPorts, ReadFailure,
    StructuredTrade, StructuredTradeResult, SurfaceFeatureSnapshot, TradableEvent,
};
use cs_position::{validate_structured_entry, ExecutionConfig};
use cs_pricing::composite_pricer::CompositePricer;
use cs_pricing::composite_pricer::CompositePricing;
use cs_strategy::market_snapshot::PreparedData;
use cs_strategy::selection::StrikeSelector;
use cs_strategy::{
    extract_surface_features, ComposedStrategy, EntryMetrics, SignalSpec, StrategyContext,
    VehicleBuilder, VehicleSpec,
};

use crate::backtest_use_case::TradeGenerationError;
use crate::runner::{
    drop_error, entry_price_per_contract, passes_market_rules, passes_trade_rules,
    prepare_density_entry_window, price_entry_with_fill_policy, simulate_and_finalize_trade,
    StepError, TradeExecutionOutcome,
};
use crate::trade_simulator::{PrepareError, TradeSimulator};

/// One vehicle's priced entry, ready to size or simulate.
pub(crate) struct PreparedEntryCandidate {
    pub(crate) vehicle_id: String,
    pub(crate) event: EarningsEvent,
    pub(crate) entry_time: DateTime<Utc>,
    pub(crate) exit_time: DateTime<Utc>,
    pub(crate) data: Arc<PreparedData>,
    pub(crate) trade: StructuredTrade,
    pub(crate) entry_pricing: CompositePricing,
    pub(crate) entry_surface_time: Option<DateTime<Utc>>,
    pub(crate) surface_features: SurfaceFeatureSnapshot,
}

pub(crate) struct PreparedEventEntries {
    pub(crate) candidates: Vec<PreparedEntryCandidate>,
    pub(crate) dropped: Vec<(String, TradeGenerationError)>,
}

/// What every event's execution reads, shared across worker threads.
pub(crate) struct EventExecutionContext {
    pub(crate) signal: SignalSpec,
    pub(super) vehicles: Vec<VehicleSpec>,
    pub(super) entry_metrics_strategy: Option<ComposedStrategy>,
    pub(super) pricer: CompositePricer,
    pub(super) exec_config: ExecutionConfig,
    pub(super) selector: Arc<dyn StrikeSelector>,
    pub(super) criteria: ExpirationCriteria,
    pub(super) expiries: ExpirySchedule,
    pub(super) options: OptionDataPorts,
    pub(super) equity_repo: Arc<dyn EquityDataRepository>,
}

impl EventExecutionContext {
    /// Entry preparation for one event, reading nothing after `entry_time`: market snapshot,
    /// market rules, strikes, entry pricing and entry checks.
    pub(crate) async fn prepare_event_entries(
        &self,
        tradable: TradableEvent,
    ) -> Result<PreparedEventEntries, ReadFailure> {
        let EventExecutionContext {
            signal,
            vehicles,
            entry_metrics_strategy,
            pricer,
            exec_config,
            selector,
            criteria,
            expiries,
            options,
            equity_repo,
        } = self;
        let event = &tradable.event;
        let entry_time = tradable.entry_datetime();
        let exit_time = tradable.exit_datetime();

        let simulator = TradeSimulator::new(
            options.chain.as_ref(),
            equity_repo.as_ref(),
            &event.symbol,
            entry_time,
            exit_time,
            exec_config,
        );

        // 1. Prepare market snapshot ONCE per event.
        let data = match simulator.prepare().await {
            Ok(data) => Arc::new(data),
            Err(PrepareError::Repository(rf)) => return Err(rf),
            Err(err) => {
                return Ok(self.drop_all(drop_error(
                    event,
                    "NO_MARKET_DATA",
                    err.to_string(),
                    "data",
                )));
            }
        };

        // 2. Evaluate signal market rules ONCE per event.
        if let Err(error) = passes_market_rules(&signal.rules, event, &data) {
            return Ok(self.drop_all(error));
        }

        // 3. Precompute optional FillPolicy::Density long-window snapshot ONCE per event.
        let density_window = match prepare_density_entry_window(
            &event.symbol,
            pricer.inner().fill_policy(),
            options.chain.as_ref(),
            equity_repo.as_ref(),
            event,
            entry_time,
        )
        .await
        {
            Ok(window) => window,
            Err(StepError::Fatal(rf)) => return Err(rf),
            Err(StepError::Drop(error)) => return Ok(self.drop_all(error)),
        };
        let active_surface = match &density_window {
            None => Some(&data.surface),
            Some((_, surface)) => surface.as_ref(),
        };

        // 4. Construct shared StrategyContext and resolve expiry slots ONCE per event.
        let strat_ctx = StrategyContext::with_expiries(
            event,
            entry_time,
            exit_time,
            &data.spot,
            &data.surface,
            criteria,
            expiries.clone(),
        );
        let resolved_expiries = match VehicleBuilder::resolve_expiries(&strat_ctx, expiries) {
            Ok(resolved) => resolved,
            Err(err) => {
                return Ok(self.drop_all(drop_error(
                    event,
                    "SELECTION_FAILED",
                    err.to_string(),
                    "selection",
                )));
            }
        };

        let mut surface_cache: HashMap<
            (Option<NaiveDate>, Option<NaiveDate>),
            SurfaceFeatureSnapshot,
        > = HashMap::new();
        let mut candidates = Vec::with_capacity(vehicles.len());
        let mut dropped = Vec::new();

        for vehicle in vehicles {
            let trade = match VehicleBuilder::build_trade_with_expiries(
                vehicle,
                &strat_ctx,
                selector.as_ref(),
                &resolved_expiries,
            ) {
                Ok(trade) => trade,
                Err(err) => {
                    dropped.push((
                        vehicle.id.clone(),
                        drop_error(event, "SELECTION_FAILED", err.to_string(), "selection"),
                    ));
                    continue;
                }
            };

            let expiry_key = (trade.front_expiry(), trade.back_expiry());
            let surface_features =
                *surface_cache
                    .entry(expiry_key)
                    .or_insert_with(|| match active_surface {
                        Some(surface) => extract_surface_features(
                            &data.spot,
                            surface,
                            entry_time,
                            Some(event.earnings_date),
                            expiry_key.0,
                            expiry_key.1,
                        ),
                        None => {
                            let entry_date = entry_time.date_naive();
                            SurfaceFeatureSnapshot {
                                dte_front: expiry_key
                                    .0
                                    .map(|exp| (exp - entry_date).num_days() as i32),
                                dte_back: expiry_key
                                    .1
                                    .map(|exp| (exp - entry_date).num_days() as i32),
                                days_to_earnings: Some(
                                    (event.earnings_date - entry_date).num_days() as i32,
                                ),
                                ..SurfaceFeatureSnapshot::default()
                            }
                        }
                    });

            let (entry_pricing, entry_surface_time) = match price_entry_with_fill_policy(
                &trade,
                pricer,
                &data,
                density_window.as_ref(),
                options.chain.as_ref(),
                equity_repo.as_ref(),
                event,
                entry_time,
            )
            .await
            {
                Ok(priced) => priced,
                Err(StepError::Fatal(rf)) => return Err(rf),
                Err(StepError::Drop(error)) => {
                    dropped.push((vehicle.id.clone(), error));
                    continue;
                }
            };

            if let Err(err) = validate_structured_entry(&trade, &entry_pricing, exec_config) {
                dropped.push((
                    vehicle.id.clone(),
                    drop_error(event, "ENTRY_VALIDATION_FAILED", err.to_string(), "entry"),
                ));
                continue;
            }

            let entry_price = entry_price_per_contract(&entry_pricing);
            if let Err(error) = passes_trade_rules(&signal.rules, event, entry_price) {
                dropped.push((vehicle.id.clone(), error));
                continue;
            }

            if let Some(strategy) = entry_metrics_strategy {
                let metrics = EntryMetrics {
                    success: true,
                    iv_ratio_entry: entry_iv_ratio_from_pricing(&trade, &entry_pricing),
                };
                if let Err(rej) = strategy.check_entry_metrics(&metrics) {
                    dropped.push((
                        vehicle.id.clone(),
                        drop_error(event, rej.reason, rej.details, rej.phase),
                    ));
                    continue;
                }
            }

            candidates.push(PreparedEntryCandidate {
                vehicle_id: vehicle.id.clone(),
                event: tradable.event.clone(),
                entry_time,
                exit_time,
                data: Arc::clone(&data),
                trade,
                entry_pricing,
                entry_surface_time,
                surface_features,
            });
        }

        Ok(PreparedEventEntries {
            candidates,
            dropped,
        })
    }

    /// Run one prepared entry through hedging, exit pricing and finalization.
    pub(crate) async fn simulate_prepared_entry(
        &self,
        candidate: PreparedEntryCandidate,
    ) -> Result<TradeExecutionOutcome<StructuredTradeResult>, ReadFailure> {
        let PreparedEntryCandidate {
            vehicle_id: _,
            event,
            entry_time,
            exit_time,
            data,
            trade,
            entry_pricing,
            entry_surface_time,
            surface_features,
        } = candidate;
        let structure_kind = trade.structure_kind();
        let outcome = simulate_and_finalize_trade(
            trade,
            &self.pricer,
            entry_pricing,
            entry_surface_time,
            &data,
            self.options.clone(),
            Arc::clone(&self.equity_repo),
            &self.exec_config,
            &event,
            entry_time,
            exit_time,
            structure_kind,
        )
        .await?;

        Ok(match outcome {
            TradeExecutionOutcome::Executed(mut result) => {
                result.signal_name = self.signal.name.clone();
                result.surface_features = surface_features;
                TradeExecutionOutcome::Executed(result)
            }
            dropped @ TradeExecutionOutcome::Dropped(_) => dropped,
        })
    }

    pub(super) async fn execute_event_across_vehicles(
        &self,
        tradable: TradableEvent,
    ) -> Result<Vec<(String, TradeExecutionOutcome<StructuredTradeResult>)>, ReadFailure> {
        let PreparedEventEntries {
            candidates,
            dropped,
        } = self.prepare_event_entries(tradable).await?;
        let mut outcomes: Vec<_> = dropped
            .into_iter()
            .map(|(id, error)| (id, TradeExecutionOutcome::Dropped(error)))
            .collect();
        for candidate in candidates {
            let vehicle_id = candidate.vehicle_id.clone();
            let outcome = self.simulate_prepared_entry(candidate).await?;
            outcomes.push((vehicle_id, outcome));
        }
        // Report in vehicle order, whichever phase decided each one.
        outcomes.sort_by_key(|(id, _)| self.vehicles.iter().position(|v| v.id == *id));
        Ok(outcomes)
    }

    fn drop_all(&self, error: TradeGenerationError) -> PreparedEventEntries {
        PreparedEventEntries {
            candidates: Vec::new(),
            dropped: self
                .vehicles
                .iter()
                .map(|v| (v.id.clone(), error.clone()))
                .collect(),
        }
    }
}

fn entry_iv_ratio_from_pricing(trade: &StructuredTrade, pricing: &CompositePricing) -> Option<f64> {
    if !trade.structure_kind().is_multi_expiry() {
        return None;
    }
    let front_expiry = trade.front_expiry()?;
    let back_expiry = trade.back_expiry()?;
    let mean_iv = |expiry: NaiveDate| -> Option<f64> {
        let mut sum = 0.0;
        let mut count = 0usize;
        for (leg, _) in &pricing.legs {
            if leg.expiration == expiry {
                if let Some(iv) = leg.iv.filter(|v| v.is_finite() && *v > 0.0) {
                    sum += iv;
                    count += 1;
                }
            }
        }
        if count == 0 {
            None
        } else {
            let mean = sum / count as f64;
            (mean.is_finite() && mean > 0.0).then_some(mean)
        }
    };
    let front = mean_iv(front_expiry)?;
    let back = mean_iv(back_expiry)?;
    let ratio = front / back;
    ratio.is_finite().then_some(ratio)
}
