use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use cs_domain::datetime::eastern_to_utc;
use cs_domain::entities::{OptionLeg, StructuredTrade};
use cs_domain::{
    AttributionConfig, CallPut, DeltaComputation, EquityBar, EquityDataRepository, HedgeConfig,
    HedgeStrategy, LegPosition, OptionBar, OptionsDataRepository, RepositoryError, SpotPrice,
    Strike, StructureKind, TradeDirection, TradeResult, TradingCostConfig,
};
use cs_position::{
    compute_position_attribution, ExecutableTrade, ExecutionConfig, HedgePathInput, HedgingEngine,
    SimulationOutput,
};
use cs_pricing::composite_pricer::CompositePricing;
use cs_pricing::spread_pricer::LegPricing;
use rust_decimal::Decimal;
use std::sync::Arc;

struct MockEquityRepo;

#[async_trait]
impl EquityDataRepository for MockEquityRepo {
    async fn get_spot_price(
        &self,
        _symbol: &str,
        at: DateTime<Utc>,
    ) -> Result<SpotPrice, RepositoryError> {
        // Spot moves from 100 at entry (14:35 UTC) to 104 at exit (20:55 UTC)
        let price = if at.hour() >= 15 {
            Decimal::new(104, 0)
        } else {
            Decimal::new(100, 0)
        };
        Ok(SpotPrice::new(price, at))
    }

    async fn get_bars(
        &self,
        _symbol: &str,
        _date: NaiveDate,
    ) -> Result<Vec<EquityBar>, RepositoryError> {
        Ok(vec![])
    }
}

struct MockOptionsRepo;

#[async_trait]
impl OptionsDataRepository for MockOptionsRepo {
    async fn get_option_bars(
        &self,
        _symbol: &str,
        _date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        Ok(vec![])
    }

    async fn get_option_bars_at_time(
        &self,
        _symbol: &str,
        as_of: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let (call_close, put_close) = if as_of.hour() >= 15 {
            (5.65, 1.31)
        } else {
            (3.30, 2.96)
        };
        Ok(vec![
            OptionBar {
                strike: 100.0,
                expiration: exp,
                option_type: cs_domain::CallPut::Call,
                close: Some(call_close),
                timestamp: Some(as_of),
            },
            OptionBar {
                strike: 100.0,
                expiration: exp,
                option_type: cs_domain::CallPut::Put,
                close: Some(put_close),
                timestamp: Some(as_of),
            },
        ])
    }

    async fn get_option_bars_at_or_after_time(
        &self,
        _symbol: &str,
        as_of: DateTime<Utc>,
        _max_wait_minutes: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
        Ok((vec![], as_of))
    }

    async fn get_option_bars_at_time_within(
        &self,
        _symbol: &str,
        _as_of: DateTime<Utc>,
        _max_age: Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        Ok(vec![])
    }

    async fn get_option_minute_bars(
        &self,
        _symbol: &str,
        _date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        Ok(vec![])
    }

    async fn get_available_expirations(
        &self,
        _symbol: &str,
        _as_of: NaiveDate,
    ) -> Result<Vec<NaiveDate>, RepositoryError> {
        Ok(vec![])
    }

    async fn get_available_strikes(
        &self,
        _symbol: &str,
        _as_of: NaiveDate,
        _expiration: NaiveDate,
    ) -> Result<Vec<Strike>, RepositoryError> {
        Ok(vec![])
    }
}

use chrono::Timelike;

#[tokio::test]
async fn position_settlement_hedging_and_attribution_run_without_backtest() {
    let day = NaiveDate::from_ymd_opt(2025, 1, 27).unwrap();
    let entry_time = eastern_to_utc(day, chrono::NaiveTime::from_hms_opt(9, 35, 0).unwrap());
    let exit_time = eastern_to_utc(day, chrono::NaiveTime::from_hms_opt(15, 55, 0).unwrap());
    let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();

    let straddle = StructuredTrade::new(
        "straddle-long",
        StructureKind::Straddle,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (
                OptionLeg::new(
                    "TEST".into(),
                    cs_domain::Strike::new(Decimal::new(100, 0)).unwrap(),
                    exp,
                    CallPut::Call,
                ),
                LegPosition::Long,
            ),
            (
                OptionLeg::new(
                    "TEST".into(),
                    cs_domain::Strike::new(Decimal::new(100, 0)).unwrap(),
                    exp,
                    CallPut::Put,
                ),
                LegPosition::Long,
            ),
        ],
        None,
        false,
    )
    .unwrap();

    let leg = |cents: i64| LegPricing {
        price: Decimal::new(cents, 2),
        iv: Some(0.30),
        greeks: None,
        expiration: exp,
        source: cs_domain::PriceSource::Print,
        conditions: Vec::new(),
    };
    let entry_pricing = CompositePricing::from_legs(vec![
        (leg(250), cs_domain::LegPosition::Long),
        (leg(250), cs_domain::LegPosition::Long),
    ]);
    let exit_pricing = CompositePricing::from_legs(vec![
        (leg(450), cs_domain::LegPosition::Long),
        (leg(100), cs_domain::LegPosition::Long),
    ]);

    let output = SimulationOutput::new(
        entry_time,
        exit_time,
        100.0,
        104.0,
        Some(entry_time),
        exit_time,
    );
    let mut result = straddle.to_result(entry_pricing.clone(), exit_pricing.clone(), &output, None);
    assert_eq!(result.pnl, Decimal::new(5000, 2)); // $0.50 * 100

    let exec_config = ExecutionConfig::new(None).with_trading_costs(TradingCostConfig::default());
    exec_config.apply_trading_costs(
        &mut result,
        &entry_pricing,
        &exit_pricing,
        "TEST",
        100.0,
        104.0,
        entry_time,
        exit_time,
        StructureKind::Straddle,
    );

    let hedge_config = HedgeConfig {
        strategy: HedgeStrategy::TimeBased {
            interval: Duration::hours(2),
        },
        delta_computation: DeltaComputation::GammaApproximation,
        ..HedgeConfig::default()
    };
    let options_repo: Arc<dyn OptionsDataRepository> = Arc::new(MockOptionsRepo);
    let equity_repo: Arc<dyn EquityDataRepository> = Arc::new(MockEquityRepo);

    let hedge_pos = HedgingEngine::simulate_hedge_path(
        &straddle,
        &HedgePathInput {
            symbol: "TEST",
            entry_time,
            exit_time,
            entry_spot: 100.0,
            exit_spot: Some(104.0),
            entry_delta: Some(0.05),
            entry_gamma: Some(0.02),
            entry_iv: Some(0.30),
            exit_iv: Some(0.32),
            attribution_enabled: true,
        },
        &hedge_config,
        Arc::clone(&options_repo),
        Arc::clone(&equity_repo),
    )
    .await
    .unwrap();
    assert!(hedge_pos.rehedge_count() > 0);

    let hedge_pnl = hedge_pos.try_calculate_pnl(104.0).unwrap();
    let total_pnl = TradeResult::pnl(&result) + hedge_pnl - hedge_pos.total_cost;

    let attr_cfg = AttributionConfig {
        enabled: true,
        ..AttributionConfig::default()
    };
    let attr = compute_position_attribution(
        straddle,
        &hedge_pos,
        entry_time,
        exit_time,
        total_pnl,
        &attr_cfg,
        Some(0.30),
        options_repo,
        equity_repo,
        100,
        cs_analytics::PricingModel::StickyMoneyness,
    )
    .await
    .unwrap();
    result.apply_hedge_results(hedge_pos, hedge_pnl, total_pnl, Some(attr));
    assert!(result.hedge_position.is_some());
}
