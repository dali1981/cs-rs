use chrono::NaiveDate;
use std::sync::Arc;
use tracing::{debug, info, warn};

use crate::config::BacktestDependencies;
use cs_domain::*;

mod results;
#[cfg(test)]
mod results_tests;

pub use results::{BacktestResult, TradeResultMethods};

/// Trade generation error
#[derive(Debug, Clone, serde::Serialize)]
pub struct TradeGenerationError {
    pub symbol: String,
    pub earnings_date: NaiveDate,
    pub earnings_time: EarningsTime,
    pub reason: String,
    pub details: Option<String>,
    pub phase: String,
}

/// Main backtest use case (pure simulation runner with injected dependencies)
pub struct BacktestUseCase {
    earnings_repo: Arc<dyn EarningsRepository>,
    pub(crate) options: OptionDataPorts,
    pub(crate) equity_repo: Arc<dyn EquityDataRepository>,
    pub(crate) deps: BacktestDependencies,
}

impl BacktestUseCase {
    pub fn new(
        earnings_repo: Box<dyn EarningsRepository>,
        options: OptionDataPorts,
        equity_repo: Arc<dyn EquityDataRepository>,
        deps: BacktestDependencies,
    ) -> Self {
        Self {
            earnings_repo: Arc::from(earnings_repo),
            options,
            equity_repo,
            deps,
        }
    }

    /// The injected strategy.
    pub fn strategy(&self) -> &cs_strategy::ComposedStrategy {
        &self.deps.strategy
    }

    pub(crate) fn base_pricer(&self) -> cs_pricing::composite_pricer::CompositePricer {
        cs_pricing::composite_pricer::CompositePricer::with_pricing_model(self.deps.pricing_model)
            .with_fill_policy(self.deps.fill_policy)
            .with_condition_pricing(self.deps.condition_pricing)
            .with_max_bar_age_minutes(self.deps.max_option_bar_age_minutes)
    }

    /// Execute backtest using the injected `ComposedStrategy` through the single
    /// unified structured-trade execution pipeline.
    pub async fn execute(&self) -> Result<BacktestResult<StructuredTradeResult>, BacktestError> {
        let matrix = self
            .execute_structured_vehicles(
                self.deps.strategy.signal(),
                std::slice::from_ref(self.deps.strategy.vehicle()),
                Some(&self.deps.strategy),
            )
            .await?;
        let dropped_events = matrix
            .dropped_events
            .into_iter()
            .map(|(_, err)| err)
            .collect();

        Ok(BacktestResult {
            results: matrix.results,
            total_opportunities: matrix.total_opportunities,
            dropped_events,
            return_basis: matrix.return_basis,
            margin_config: matrix.margin_config,
            hedge_capital_basis: matrix.hedge_capital_basis,
            hedge_margin_rate: matrix.hedge_margin_rate,
        })
    }

    pub(crate) async fn load_and_filter_events(
        &self,
        rule_evaluator: &cs_strategy::RuleEvaluator,
        run_label: &str,
    ) -> Result<Vec<TradableEvent>, BacktestError> {
        let exec_config = &self.deps.exec_config;
        let trading_range = &self.deps.trading_range;
        let timing_spec = &self.deps.timing_spec;
        let filter_criteria = &self.deps.filter_criteria;

        info!(
            strategy = run_label,
            start = %trading_range.start,
            end = %trading_range.end,
            "Starting trade-centric backtest"
        );

        let (search_start, search_end) = timing_spec.event_search_range(trading_range);

        debug!(
            search_start = %search_start,
            search_end = %search_end,
            "Loading events in search range"
        );

        let all_events = self
            .earnings_repo
            .load_earnings(search_start, search_end, filter_criteria.symbols.as_deref())
            .await?;

        info!(events_loaded = all_events.len(), "Events loaded");
        if all_events.is_empty() {
            warn!(
                source = %self.deps.earnings_source_label,
                from = %search_start,
                to = %search_end,
                "No earnings events loaded; check the earnings source"
            );
        }
        if let Some(wanted) = filter_criteria.symbols.as_deref() {
            let missing = symbols_without_events(wanted, &all_events);
            if !missing.is_empty() {
                warn!(
                    ?missing,
                    source = %self.deps.earnings_source_label,
                    "No earnings events for these symbols"
                );
            }
        }

        let tradable_events = trading_range.discover_tradable_events(&all_events, timing_spec);

        info!(
            tradable_events = tradable_events.len(),
            "Tradable events discovered"
        );

        info!("Applying entry filters:");
        if let Some(min_cap) = filter_criteria.min_market_cap {
            info!(
                "  - Market cap >= ${:.0}B",
                min_cap as f64 / 1_000_000_000.0
            );
        } else {
            info!("  - Market cap filter: NOT CONFIGURED");
        }
        if let Some(ref symbols) = filter_criteria.symbols {
            info!("  - Symbol whitelist: {:?}", symbols);
        }
        info!(
            "  - Entry checks: premium per share >= {}, per-leg IV <= {}",
            exec_config.min_entry_cost,
            exec_config
                .max_leg_iv
                .map_or("no limit".to_string(), |iv| format!("{:.0}%", iv * 100.0))
        );
        if rule_evaluator.has_rules() {
            let rules_config = rule_evaluator.config();
            if !rules_config.event.is_empty() {
                info!("  - Event rules: {} rule(s)", rules_config.event.len());
                for rule in &rules_config.event {
                    info!("    • {}", rule.name());
                }
            }
            if !rules_config.market.is_empty() {
                info!(
                    "  - Market rules: {} rule(s) (checked during execution)",
                    rules_config.market.len()
                );
                for rule in &rules_config.market {
                    info!("    • {}", rule.name());
                }
            }
        }

        let mut filtered_by_symbol = 0;
        let mut filtered_by_cap = 0;
        let mut filtered_no_cap = 0;
        let mut filtered_by_event_rules = 0;
        let mut filtered_events = Vec::new();

        for te in tradable_events {
            let symbol_ok = filter_criteria.symbol_matches(te.symbol());
            let cap_ok = filter_criteria.market_cap_matches(te.event.market_cap);
            let rules_ok = rule_evaluator.eval_event_rules(&te.event);

            if !symbol_ok {
                filtered_by_symbol += 1;
                continue;
            }
            if !cap_ok {
                if te.event.market_cap.is_none() {
                    filtered_no_cap += 1;
                } else {
                    filtered_by_cap += 1;
                }
                continue;
            }
            if !rules_ok {
                filtered_by_event_rules += 1;
                continue;
            }

            filtered_events.push(te);
        }

        // Repositories return events in no particular order.
        filtered_events.sort_by(|a, b| {
            let key = |t: &TradableEvent| {
                (
                    t.entry_datetime(),
                    t.event.symbol.clone(),
                    t.event.earnings_date,
                    t.event.earnings_time as u8,
                )
            };
            key(a).cmp(&key(b))
        });

        let total_filtered =
            filtered_by_symbol + filtered_by_cap + filtered_no_cap + filtered_by_event_rules;
        let total_input = filtered_events.len() + total_filtered;

        info!(
            "Event filtering: {} → {} events ({} filtered out)",
            total_input,
            filtered_events.len(),
            total_filtered
        );

        if total_filtered == 0 {
            info!("  ✓ All events passed filters");
        } else {
            if filtered_by_symbol > 0 {
                info!("  ✗ Filtered by symbol: {}", filtered_by_symbol);
            }
            if filtered_by_cap > 0 {
                info!("  ✗ Filtered by market cap: {}", filtered_by_cap);
            }
            if filtered_no_cap > 0 {
                info!(
                    "  ✗ No market cap in the earnings data: {}",
                    filtered_no_cap
                );
            }
            if filtered_by_event_rules > 0 {
                info!("  ✗ Filtered by event rules: {}", filtered_by_event_rules);
            }
        }

        Ok(filtered_events)
    }
}

/// The requested symbols with no event among `events` (case-insensitive)
pub fn symbols_without_events(wanted: &[String], events: &[EarningsEvent]) -> Vec<String> {
    wanted
        .iter()
        .filter(|symbol| {
            !events
                .iter()
                .any(|event| event.symbol.eq_ignore_ascii_case(symbol))
        })
        .cloned()
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub enum BacktestError {
    #[error("{0}")]
    DataRead(#[from] ReadFailure),
    #[error("Repository error: {0}")]
    Repository(#[from] RepositoryError),
    #[error("Config error: {0}")]
    Config(String),
    #[error("Strategy error: {0}")]
    Strategy(String),
    #[error("Pricing error: {0}")]
    Pricing(String),
    #[error(transparent)]
    Portfolio(#[from] crate::portfolio::PortfolioError),
}
