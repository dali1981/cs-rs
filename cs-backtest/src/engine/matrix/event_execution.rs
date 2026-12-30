//! One event's execution across every vehicle, sharing one market snapshot.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::NaiveDate;
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::{
    EquityDataRepository, ExpirySchedule, OptionDataPorts, ReadFailure, StructuredTrade,
    StructuredTradeResult, SurfaceFeatureSnapshot, TradableEvent,
};
use cs_position::{validate_structured_entry, ExecutionConfig};
use cs_pricing::composite_pricer::CompositePricer;
use cs_pricing::composite_pricer::CompositePricing;
use cs_strategy::selection::StrikeSelector;
use cs_strategy::{
    extract_surface_features, ComposedStrategy, EntryMetrics, SignalSpec, StrategyContext,
    VehicleBuilder, VehicleSpec,
};

use crate::runner::{
    drop_error, entry_price_per_contract, passes_market_rules, passes_trade_rules,
    prepare_density_entry_window, price_entry_with_fill_policy, simulate_and_finalize_trade,
    StepError, TradeExecutionOutcome,
};
use crate::trade_simulator::{PrepareError, TradeSimulator};

/// What every event's execution reads, shared across worker threads.
pub(super) struct EventExecutionContext {
    pub(super) signal: SignalSpec,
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
    pub(super) async fn execute_event_across_vehicles(
        &self,
        tradable: TradableEvent,
    ) -> Result<Vec<(String, TradeExecutionOutcome<StructuredTradeResult>)>, ReadFailure> {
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
            Ok(data) => data,
            Err(PrepareError::Repository(rf)) => return Err(rf),
            Err(err) => {
                let details = err.to_string();
                return Ok(vehicles
                    .iter()
                    .map(|v| {
                        (
                            v.id.clone(),
                            TradeExecutionOutcome::Dropped(drop_error(
                                event,
                                "NO_MARKET_DATA",
                                details.clone(),
                                "data",
                            )),
                        )
                    })
                    .collect::<Vec<_>>());
            }
        };

        // 2. Evaluate signal market rules ONCE per event.
        if let Err(error) = passes_market_rules(&signal.rules, event, &data) {
            return Ok(vehicles
                .iter()
                .map(|v| (v.id.clone(), TradeExecutionOutcome::Dropped(error.clone())))
                .collect::<Vec<_>>());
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
            Err(StepError::Drop(error)) => {
                return Ok(vehicles
                    .iter()
                    .map(|v| (v.id.clone(), TradeExecutionOutcome::Dropped(error.clone())))
                    .collect::<Vec<_>>());
            }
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
                let details = err.to_string();
                return Ok(vehicles
                    .iter()
                    .map(|v| {
                        (
                            v.id.clone(),
                            TradeExecutionOutcome::Dropped(drop_error(
                                event,
                                "SELECTION_FAILED",
                                details.clone(),
                                "selection",
                            )),
                        )
                    })
                    .collect::<Vec<_>>());
            }
        };

        let mut surface_cache: HashMap<
            (Option<NaiveDate>, Option<NaiveDate>),
            SurfaceFeatureSnapshot,
        > = HashMap::new();
        let mut outcomes = Vec::with_capacity(vehicles.len());

        for vehicle in vehicles {
            let trade = match VehicleBuilder::build_trade_with_expiries(
                vehicle,
                &strat_ctx,
                selector.as_ref(),
                &resolved_expiries,
            ) {
                Ok(trade) => trade,
                Err(err) => {
                    outcomes.push((
                        vehicle.id.clone(),
                        TradeExecutionOutcome::Dropped(drop_error(
                            event,
                            "SELECTION_FAILED",
                            err.to_string(),
                            "selection",
                        )),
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
                    outcomes.push((vehicle.id.clone(), TradeExecutionOutcome::Dropped(error)));
                    continue;
                }
            };

            if let Err(err) = validate_structured_entry(&trade, &entry_pricing, exec_config) {
                outcomes.push((
                    vehicle.id.clone(),
                    TradeExecutionOutcome::Dropped(drop_error(
                        event,
                        "ENTRY_VALIDATION_FAILED",
                        err.to_string(),
                        "entry",
                    )),
                ));
                continue;
            }

            let entry_price = entry_price_per_contract(&entry_pricing);
            if let Err(error) = passes_trade_rules(&signal.rules, event, entry_price) {
                outcomes.push((vehicle.id.clone(), TradeExecutionOutcome::Dropped(error)));
                continue;
            }

            if let Some(strategy) = entry_metrics_strategy {
                let metrics = EntryMetrics {
                    success: true,
                    iv_ratio_entry: entry_iv_ratio_from_pricing(&trade, &entry_pricing),
                };
                if let Err(rej) = strategy.check_entry_metrics(&metrics) {
                    outcomes.push((
                        vehicle.id.clone(),
                        TradeExecutionOutcome::Dropped(drop_error(
                            event,
                            rej.reason,
                            rej.details,
                            rej.phase,
                        )),
                    ));
                    continue;
                }
            }

            let structure_kind = trade.structure_kind();
            let outcome = simulate_and_finalize_trade(
                trade.clone(),
                pricer,
                entry_pricing,
                entry_surface_time,
                &data,
                options.clone(),
                Arc::clone(equity_repo),
                exec_config,
                event,
                entry_time,
                exit_time,
                structure_kind,
            )
            .await?;

            let outcome = match outcome {
                TradeExecutionOutcome::Executed(mut result) => {
                    result.signal_name = signal.name.clone();
                    result.surface_features = surface_features;
                    TradeExecutionOutcome::Executed(result)
                }
                other => other,
            };

            outcomes.push((vehicle.id.clone(), outcome));
        }

        Ok::<_, ReadFailure>(outcomes)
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
