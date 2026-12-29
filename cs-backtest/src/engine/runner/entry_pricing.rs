//! Density long-window preparation and fill-policy entry pricing.

use super::{drop_error, StepError};

use chrono::{DateTime, Utc};
use cs_domain::*;
use cs_position::ExecutableTrade;
use cs_pricing::composite_pricer::{CompositePricer, CompositePricing};
use cs_strategy::market_snapshot::PreparedData;

pub(crate) async fn prepare_density_entry_window(
    symbol: &str,
    fill_policy: FillPolicy,
    options_repo: &dyn OptionChainRepository,
    equity_repo: &dyn EquityDataRepository,
    event: &EarningsEvent,
    entry_time: DateTime<Utc>,
) -> Result<Option<(Vec<OptionBar>, Option<cs_analytics::IVSurface>)>, StepError> {
    match fill_policy {
        FillPolicy::FixedWindow => Ok(None),
        FillPolicy::Density(fill) => {
            let chain = match options_repo
                .get_option_bars_at_time_within(
                    symbol,
                    entry_time,
                    chrono::Duration::minutes(fill.surface_window_minutes.into()),
                )
                .await
            {
                Ok(chain) => chain,
                Err(RepositoryError::NotFound(err)) => {
                    return Err(StepError::Drop(drop_error(
                        event,
                        "PRICING_FAILED",
                        err,
                        "entry",
                    )));
                }
                Err(err) => {
                    return Err(StepError::Fatal(ReadFailure::new(symbol, entry_time, err)))
                }
            };
            let surface = cs_pricing::iv_surface_builder::build_iv_surface_minute_aligned(
                &chain,
                equity_repo,
                symbol,
            )
            .await
            .map_err(StepError::Fatal)?;
            Ok(Some((chain, surface)))
        }
    }
}

pub(crate) async fn price_entry_with_fill_policy<T>(
    trade: &T,
    pricer: &CompositePricer,
    data: &PreparedData,
    long_window: Option<&(Vec<OptionBar>, Option<cs_analytics::IVSurface>)>,
    options_repo: &dyn OptionChainRepository,
    equity_repo: &dyn EquityDataRepository,
    event: &EarningsEvent,
    entry_time: DateTime<Utc>,
) -> Result<(CompositePricing, Option<DateTime<Utc>>), StepError>
where
    T: ExecutableTrade<Pricing = CompositePricing> + CompositeTrade,
{
    let (pricing_chain, pricing_surface) = match long_window {
        Some((chain, surface)) => (chain.as_slice(), surface.as_ref()),
        None => (data.entry_chain.as_slice(), Some(&data.surface)),
    };
    let Some(spot_f64) = data.spot.try_to_f64() else {
        return Err(StepError::Drop(drop_error(
            event,
            "PRICING_FAILED",
            "entry spot is not representable".to_string(),
            "entry",
        )));
    };
    let entry_pricing = match cs_pricing::price_trade_with_same_day_fallback(
        pricer,
        trade,
        cs_pricing::SameDayPricingInput {
            symbol: ExecutableTrade::symbol(trade).unwrap_or(&event.symbol),
            chain: pricing_chain,
            spot: spot_f64,
            timestamp: entry_time,
            iv_surface: pricing_surface,
        },
        options_repo,
        equity_repo,
    )
    .await
    {
        Ok(pricing) => pricing,
        Err(cs_pricing::PricingError::Repository(rf)) => {
            return Err(StepError::Fatal(rf));
        }
        Err(err) => {
            return Err(StepError::Drop(drop_error(
                event,
                "PRICING_FAILED",
                err.to_string(),
                "entry",
            )));
        }
    };

    Ok((entry_pricing, pricing_surface.map(|s| s.as_of_time())))
}
