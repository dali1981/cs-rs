# What the triage review found, and which initiative handles it

Source: [01-findings.md](01-findings.md), compiled on 2026-12-31 from open loose notes.

| What the review found | ID | Initiatives | State |
|---|---|---|---|
| `BprCapped` labels buying-power shortfalls as `MinLotExceedsRiskBudget` and skips Pass 2 water-filling ([report](01-findings.md#trg2-01-bprcapped-labels-buying-power-shortfalls-as-minlotexceedsriskbudget-and-skips-pass-2-water-filling)) | TRG2-01 | None (not yet broken down) | Open |
| Silent `f64 -> Decimal` zero fallbacks in `cs-domain` trading-cost slippage models ([report](01-findings.md#trg2-02-silent-f64---decimal-zero-fallbacks-in-cs-domain-trading-cost-slippage-models)) | TRG2-02 | None (not yet broken down) | Open |
| Non-finite raw `f64` `sim.exit_spot` forwarded to downstream post-simulation consumers ([report](01-findings.md#trg2-03-non-finite-raw-f64-simexit_spot-forwarded-to-downstream-post-simulation-consumers)) | TRG2-03 | None (not yet broken down) | Open |
| TOML `[hedging] track_realized_vol = true` silently ignored when hedging is disabled ([report](01-findings.md#trg2-04-toml-hedging-track_realized_vol--true-silently-ignored-when-hedging-is-disabled)) | TRG2-04 | None (not yet broken down) | Open |
| `Avg Winner` / `Avg Loser` formatted as `$0.00 (0.00%)` when there are zero winners or losers ([report](01-findings.md#trg2-05-avg-winner--avg-loser-formatted-as-000-000-when-there-are-zero-winners-or-losers)) | TRG2-05 | None (not yet broken down) | Open |
| `TRADING_DAYS_PER_YEAR` (`252.0`) duplicated across four crates + bare literals ([report](01-findings.md#trg2-06-trading_days_per_year-2520-duplicated-across-four-crates--bare-literals)) | TRG2-06 | None (not yet broken down) | Open |
| Ignored unit tests in `cs-data/src/demo_repos.rs` query stale November 2024 dates ([report](01-findings.md#trg2-07-ignored-unit-tests-in-cs-datasrcdemo_reposrs-query-stale-november-2024-dates)) | TRG2-07 | None (not yet broken down) | Open |
