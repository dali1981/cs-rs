//! Price a long ATM straddle on a synthetic option chain and print its Greeks.
//!
//! `cargo run -p cs-pricing --example price_and_greeks`

use std::error::Error;

use chrono::{DateTime, NaiveDate, Utc};
use cs_analytics::PricingModel;
use cs_domain::{
    CallPut, LegPosition, OptionBar, OptionLeg, Strike, StructureKind, StructuredTrade,
    TradeDirection,
};
use cs_pricing::{build_iv_surface, CompositePricer};
use rust_decimal::Decimal;

fn main() -> Result<(), Box<dyn Error>> {
    let symbol = "DEMO";
    let spot = 100.0;
    let pricing_time: DateTime<Utc> = "2025-07-21T14:30:00Z".parse()?;
    // The one-minute bar that opened at 14:29 has closed by the pricing time
    let bar_time: DateTime<Utc> = "2025-07-21T14:29:00Z".parse()?;
    let expiration: NaiveDate = "2025-08-15".parse()?;

    let chain: Vec<OptionBar> = [
        (95.0, CallPut::Call, 6.90),
        (100.0, CallPut::Call, 3.70),
        (105.0, CallPut::Call, 1.70),
        (95.0, CallPut::Put, 1.50),
        (100.0, CallPut::Put, 3.40),
        (105.0, CallPut::Put, 6.40),
    ]
    .into_iter()
    .map(|(strike, option_type, close)| OptionBar {
        strike,
        expiration,
        option_type,
        close: Some(close),
        timestamp: Some(bar_time),
    })
    .collect();

    let strike = Strike::new(Decimal::from(100))?;
    let legs = [CallPut::Call, CallPut::Put]
        .into_iter()
        .map(|right| {
            let leg = OptionLeg::new(symbol.to_string(), strike, expiration, right);
            (leg, LegPosition::Long)
        })
        .collect();
    let trade = StructuredTrade::new(
        "straddle-long",
        StructureKind::Straddle,
        TradeDirection::Long,
        CallPut::Call,
        legs,
        None,
        false,
    )?;

    let surface = build_iv_surface(&chain, spot, pricing_time, symbol);
    let pricing = CompositePricer::with_pricing_model(PricingModel::StickyStrike).price(
        &trade,
        &chain,
        spot,
        pricing_time,
        surface.as_ref(),
    )?;

    let (Some(delta), Some(gamma), Some(theta), Some(vega), Some(iv)) = (
        pricing.net_delta,
        pricing.net_gamma,
        pricing.net_theta,
        pricing.net_vega,
        pricing.avg_iv,
    ) else {
        return Err("the straddle priced without Greeks or implied volatility".into());
    };

    println!("{symbol} long 100 straddle, expiry {expiration}, spot {spot}");
    println!("net cost (per share): {}", pricing.net_cost);
    println!("delta {delta:.4}  gamma {gamma:.4}  theta {theta:.4}  vega {vega:.4}");
    println!("average IV: {:.2}%", iv * 100.0);
    println!("leg price sources: {:?}", pricing.leg_sources());
    Ok(())
}
