use cs_backtest::{BacktestConfig, BacktestResult, TradeResultMethods};
use cs_domain::{MarginConfig, ReturnBasis};
use rust_decimal::Decimal;
use std::path::Path;

#[derive(Debug, Clone)]
struct DummyTrade {
    pnl: Decimal,
    pnl_pct: Decimal,
}

impl TradeResultMethods for DummyTrade {
    fn is_winner(&self) -> bool {
        self.pnl > Decimal::ZERO
    }

    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn pnl_pct(&self) -> Decimal {
        self.pnl_pct
    }

    fn pnl_pct_basis(&self) -> Decimal {
        self.pnl * Decimal::from(100) / self.pnl_pct
    }
}

fn sample_result() -> BacktestResult<DummyTrade> {
    BacktestResult {
        results: vec![
            DummyTrade {
                pnl: Decimal::new(1250, 2),
                pnl_pct: Decimal::new(500, 2),
            },
            DummyTrade {
                pnl: Decimal::new(-300, 2),
                pnl_pct: Decimal::new(-100, 2),
            },
        ],
        total_opportunities: 3,
        dropped_events: vec![],
        return_basis: ReturnBasis::Premium,
        margin_config: MarginConfig::default(),
        hedge_capital_basis: cs_domain::HedgeCapitalBasis::default(),
        hedge_margin_rate: cs_domain::DEFAULT_HEDGE_MARGIN_RATE,
    }
}

#[test]
fn backtest_config_serializes_without_infrastructure_fields() {
    let config = BacktestConfig::default();
    let value = serde_json::to_value(&config).unwrap();
    assert!(value.get("data_dir").is_none());
    assert!(value.get("data_source").is_none());
    assert!(value.get("earnings_source").is_none());

    let round_trip: BacktestConfig = serde_json::from_value(value).unwrap();
    assert_eq!(round_trip.start_date, config.start_date);
    assert_eq!(round_trip.end_date, config.end_date);
    assert_eq!(round_trip.spread, config.spread);
    assert_eq!(round_trip.selection_strategy, config.selection_strategy);
    assert_eq!(round_trip.return_basis, config.return_basis);
}

#[test]
fn backtest_config_deserializes_legacy_json_with_data_dir() {
    let config = BacktestConfig::default();
    let mut value = serde_json::to_value(&config).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .insert("data_dir".into(), serde_json::json!("/tmp/legacy"));

    let round_trip: BacktestConfig = serde_json::from_value(value).unwrap();
    assert_eq!(round_trip.start_date, config.start_date);
    assert_eq!(round_trip.end_date, config.end_date);
}

#[test]
fn backtest_result_summary_invariants() {
    let result = sample_result();

    assert_eq!(result.total_opportunities, 3);
    assert_eq!(result.successful_trades(), 2);
    assert_eq!(result.total_pnl(), Decimal::new(950, 2));
    assert!((result.win_rate() - 0.5).abs() < 1e-12);
    assert!(!result.has_hedging());
}

#[test]
fn spec_docs_exist_with_required_sections() {
    let docs_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs");
    let architecture = docs_dir.join("ARCHITECTURE_AND_RUN_SPEC.md");
    let contract = docs_dir.join("run_contract.md");

    assert!(architecture.exists(), "missing {}", architecture.display());
    assert!(contract.exists(), "missing {}", contract.display());

    let architecture_text = std::fs::read_to_string(&architecture).unwrap();
    let contract_text = std::fs::read_to_string(&contract).unwrap();

    assert!(architecture_text.contains("Canonical Entrypoint"));
    assert!(architecture_text.contains("Run Lifecycle"));
    assert!(architecture_text.contains("Invariants"));
    assert!(contract_text.contains("BacktestConfig"));
    assert!(contract_text.contains("RecordedRunConfig"));

    for retired in [
        "RunInput",
        "RunOutput",
        "RunSummary",
        "StrategyFamily",
        "RunBacktestCommand",
        "command_to_config",
        "map_config_to_command",
    ] {
        assert!(
            !contract_text.contains(retired),
            "docs/run_contract.md still mentions retired symbol {retired}"
        );
        assert!(
            !architecture_text.contains(retired),
            "docs/ARCHITECTURE_AND_RUN_SPEC.md still mentions retired symbol {retired}"
        );
    }
}
