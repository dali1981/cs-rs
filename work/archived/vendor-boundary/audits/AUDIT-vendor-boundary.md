# Audit: vendor dependencies at `3486ffb`

- **Author (model):** claude-sonnet-5-6 (Anthropic), via Hermes Agent · 2026-12-26
- **Method:** static search of manifests and `.rs` files. Full discussion: `work/review/2026-12-26/08-vendor-boundary.md` (untracked unless committed).

## Dependencies

| Crate | finq dependency | Use |
|---|---|---|
| cs-domain, cs-strategy, cs-position, cs-pricing, cs-backtest, cs-cli, cs-python | `finq-core` | `OptionType` only |
| cs-data | `finq-core`, `finq-flatfiles` | `Timeframe`, `FlatfileConfig`, bar repositories and readers |

The workspace also declares `finq-rest`, `finq-websocket` and `finq-sdk`; no code references them. `earnings-rs` and `ib-data-collector` are used only by `cs-data`.

## Findings

| ID | Rule | Finding | Session | Status (2026-12-27) |
|---|---|---|---|---|
| VEN-01 | R1, R3 | Vendor enum in the domain's public model; `CallPut` duplicates it (`cs-domain/src/value_objects.rs:158`) | S01 | Done |
| VEN-02 | R2 | Adapter imports `finq-flatfiles` (`cs-data/src/finq_options_repo.rs:4`, `finq_equity_repo.rs:4`) | S04 | Done |
| VEN-03 | R3 | `DataSourceConfig` names vendors and paths in the domain (`cs-domain/src/config/data_source.rs`). **Original audit oversight (caught 2026-12-27):** `cs-domain/src/config/earnings_source.rs` (`EarningsProvider`, `EarningsSourceConfig`, `EARNINGS_DATA_DIR`, `~/trading_project/nasdaq_earnings/data`) sat alongside it and was missed in the initial audit; both are also noted in `DOM-11` and `LAY-12`. | S05 + follow-up | Done |
| VEN-04 | R4 | One enum variant per vendor (`cs-cli/src/factory/use_case_factory.rs:31`); Python builds finq repositories (`cs-python/src/backtest.rs:323`) | S05 | Done |
| VEN-05 | R4 | All adapters in one crate; `ib-data-collector` mandatory (`cs-data/Cargo.toml:18`) | S05 | Done |
| VEN-06 | R5 | No vendor rule in `scripts/check_dependencies.py` | S02 | Done |
| VEN-07 | R4 | Test reproduces finq's path layout (`cs-data/tests/asof_entry_time_spec.rs:54`) | S04 | Done |

## finq-sdk gaps (`~/finq-rs`, working tree with uncommitted changes)

- `Finq` requires an API key even to read local files (`finq-sdk/src/config.rs`).
- `options().bars` and `stocks().bars` turn every read error into `NoData`.
- `options().chain_df` and `bars_minute` cover what the adapter reads today.
