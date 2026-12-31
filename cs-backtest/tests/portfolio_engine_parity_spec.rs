//! The portfolio engine's public surface, used from outside the crate. Engine-vs-replay parity
//! needs the crate-private `Portfolio`, so it lives in `engine/portfolio_execution/tests/`.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::NaiveDate;
use cs_analytics::PricingModel;
use cs_backtest::{
    BacktestDependencies, BacktestUseCase, PortfolioAllocationMode, PortfolioBacktestResult,
    PortfolioExecutionConfig, PortfolioStrategyStream,
};
use cs_domain::portfolio::RiskTargetPolicy;
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::testing::{StubEquityRepo, StubOptionsRepo};
use cs_domain::{
    ConditionPricingConfig, EarningsEvent, EarningsRepository, ExpirySchedule, FillPolicy,
    FilterCriteria, HedgeCapitalBasis, OptionDataPorts, RepositoryError, ReturnBasis, RulesConfig,
    TimingConfig, TradingPeriodSpec, TradingRange, WingWidthSpec, DEFAULT_HEDGE_MARGIN_RATE,
    DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
};
use cs_position::ExecutionConfig;
use cs_strategy::selection::ATMStrategy;
use cs_strategy::{ComposedStrategy, RuleEvaluator, SignalSpec, VehicleSpec};
use rust_decimal::Decimal;

struct NoEvents;

#[async_trait]
impl EarningsRepository for NoEvents {
    async fn load_earnings(
        &self,
        _: NaiveDate,
        _: NaiveDate,
        _: Option<&[String]>,
    ) -> Result<Vec<EarningsEvent>, RepositoryError> {
        Ok(Vec::new())
    }
}

fn use_case() -> BacktestUseCase {
    let day = |d| NaiveDate::from_ymd_opt(2025, 2, d).unwrap();
    let timing = TimingConfig::default();
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let deps = BacktestDependencies {
        strategy: ComposedStrategy::new(
            SignalSpec::new("public", RuleEvaluator::new(RulesConfig::default())),
            VehicleSpec::parse(
                "straddle-short",
                WingWidthSpec::Absolute(Decimal::ONE),
                None,
            )
            .unwrap(),
        ),
        selector: Arc::new(ATMStrategy::default()),
        exec_config: ExecutionConfig::new(None),
        pricing_model: PricingModel::default(),
        fill_policy: FillPolicy::FixedWindow,
        condition_pricing: ConditionPricingConfig::default(),
        max_option_bar_age_minutes: DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
        trading_range: TradingRange::new(day(1), day(28)),
        timing_spec: TradingPeriodSpec::CrossEarnings {
            entry_days_before: 1,
            exit_days_after: 1,
            entry_time: timing.entry_time(),
            exit_time: timing.exit_time(),
        },
        filter_criteria: FilterCriteria::default(),
        criteria,
        expiries: ExpirySchedule::from_legacy_criteria(&criteria),
        parallel: false,
        return_basis: ReturnBasis::Premium,
        hedge_capital_basis: HedgeCapitalBasis::default(),
        hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        earnings_source_label: "none".to_string(),
    };
    BacktestUseCase::new(
        Box::new(NoEvents),
        OptionDataPorts::from_combined(Arc::new(StubOptionsRepo::new())),
        Arc::new(StubEquityRepo::new()),
        deps,
    )
}

#[tokio::test]
async fn portfolio_runs_are_reachable_from_outside_the_crate() {
    let case = use_case();
    let equity = Decimal::from(10_000);
    let stream = PortfolioStrategyStream::from_composed("s", case.strategy());
    let config = PortfolioExecutionConfig {
        initial_equity: equity,
        mode: PortfolioAllocationMode::SingleStrategy {
            policy: RiskTargetPolicy::BprCapped {
                max_bpr_utilization: 0.8,
                max_single_trade_bpr_pct: 0.2,
                max_contracts_per_trade: None,
            },
        },
        ..PortfolioExecutionConfig::from_risk_target(equity, &Default::default())
    };
    let composed: PortfolioBacktestResult =
        case.execute_portfolio(&[stream], &config).await.unwrap();
    let signal = case
        .execute_signal_portfolio(
            case.strategy().signal(),
            std::slice::from_ref(case.strategy().vehicle()),
            equity,
            &Default::default(),
        )
        .await
        .unwrap();
    for out in [composed, signal] {
        assert_eq!(out.total_opportunities, 0);
        assert_eq!(out.final_equity, equity);
        assert!(!out.has_unresolved_exits());
    }
}
