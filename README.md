# cs-rs


> **Part of the options research platform** — one earnings strategy run through three
> independent engines (`cs-q` in q/kdb+, `cs-rs` in Rust, `options_strategy` in Python)
> on the same Polygon minute bars. The engines differ on staleness, cost modelling and
> units in ways that matter when comparing their numbers: **`~/cs-q/PLATFORM.md`**.

A quantitative research and backtesting engine for options volatility strategies,
with realistic execution modeling, capital constraints, and risk attribution.

## Quickstart (Demo)

Run a backtest with embedded sample data (no external dependencies required):

```bash
cargo run --release --no-default-features -p cs-cli --bin cs -- \
  backtest --data-source demo --no-system-config --conf configs/demo.toml --start 2024-08-14 --end 2024-08-28
```

The demo uses real NVDA options data around the August 2024 earnings event
(2024-08-28 AMC). Canonical parameters are defined in `scripts/demo_command.sh`.

## Features

### Strategies
- 8 spread types: calendar spreads, straddles (long/short), iron butterflies, calendar straddles, strangles, butterflies, condors, iron condors
- Campaign system for declarative multi-symbol trade scheduling (daily, weekly, monthly entry policies)
- Configurable entry/exit rules engine (IV slope, market cap, delta, DTE, bid-ask)

### Analytics
- Volatility term structure analysis (IV7 / IV20 / IV30)
- P&L attribution by Greeks (delta, gamma, vega, theta)
- IBKR-style margin and buying power (BPR) tracking

### Execution
- Event-driven options strategies (earnings-focused)
- Realistic execution with transaction costs and slippage (commission, half-spread, IV-based, percentage models)
- Delta hedging with pluggable providers (entry IV, market IV, historical HV, gamma approximation, historical average IV)
- Portfolio-level aggregation across underlyings (per-symbol breakdown not yet implemented)

### Configuration & Data
- Configurable strategy rules via TOML configs or CLI flags (layered: multiple TOML files + CLI overrides)
- Two data sources: finq-sdk and Interactive Brokers
- Demo mode with embedded fixture data for testing without external dependencies

### Integrations
- Python bindings via PyO3 (`cs_rust` module: Black-Scholes pricing, Greeks, IV solver, backtest execution)

## Full Usage Example

With market data connected (requires `finq-rs` and `earnings-rs`):

```bash
cargo run --release -- backtest \
  --start 2025-01-01 \
  --end 2025-12-31 \
  --timing-strategy PreEarnings \
  --entry-days-before 7 \
  --exit-days-before 2 \
  --min-iv-ratio 1.10 \
  --target-delta 0.50
```

## Architecture

```
cs-rs/
├── cs-analytics/   # Black-Scholes, Greeks, IV surface interpolation
├── cs-investment-math/  # Return distributions, portfolio allocation
├── cs-domain/      # Domain models, strategy traits, repository interfaces
├── cs-backtest/    # Execution engine, pricers, use cases
├── cs-cli/         # Command-line interface
└── cs-python/      # PyO3 bindings (optional)
```

Each crate follows clean architecture: domain logic is pure and testable,
infrastructure concerns are isolated at the boundaries.

Working in this repo (people and agents): the quality bar is in `CONSTRAINTS.md` (run
`scripts/check.sh task` before handing work back, and do not weaken it to make a change pass);
the reasons behind the design and the config choices are in `docs/adr/`.

## Tech Stack

- Rust (decimal arithmetic for financial precision)
- Polars (DataFrame operations)
- Tokio (concurrent async execution of a batch of trades)
- CLI-based workflows

## Feature Flags

| Flag | Default | Description |
|------|---------|-------------|
| `full` | Yes | Enables all vendor adapter features (`finq`, `ib`, `earnings`) |
| `finq` | via `full` | Enables `cs-data-finq` (`finq-sdk`) |
| `ib` | via `full` | Enables `cs-data-ib` (`ib-data-collector`) |
| `earnings` | via `full` | Enables `cs-data-earnings` (`earnings-rs`) |

Demo fixture repositories (`cs-data`) are always compiled and selected at runtime via `--data-source demo` (auto-defaulting earnings to demo fixtures unless overridden) and `--no-system-config`.

```bash
# Full build (default — enables finq, ib, earnings)
cargo build --release

# Demo-capable build with zero vendor adapter crates compiled
cargo build --release --no-default-features -p cs-cli
```

## Build

External private sibling crates (`finq-sdk`, `earnings-rs`, `ib-data-collector`, and transitive `ib-data`) are pinned by exact commit `rev` in `Cargo.toml` and locked in `Cargo.lock`. Enable git CLI authentication for Cargo when fetching private repos:

```bash
export CARGO_NET_GIT_FETCH_WITH_CLI=true
# If your machine authenticates to GitHub over SSH rather than HTTPS:
# git config --global url."git@github.com:dali1981/".insteadOf "https://github.com/dali1981/"

# Build all crates (locked)
cargo build --locked --release

# Build specific crate
cargo build --locked --release -p cs-backtest

# Build Python bindings (requires maturin)
cd cs-python && maturin develop --release
```

### Local sibling-repo overrides (optional)

When developing `cs-rs` alongside a local checkout of a sibling repo, create a local `.cargo/config.toml` (gitignored so local paths never leak):

```toml
[patch."https://github.com/dali1981/finq-rs.git"]
finq-sdk = { path = "../finq-rs/crates/finq-sdk" }

[patch."https://github.com/dali1981/earnings-rs.git"]
earnings-rs = { path = "../trading_project/earnings-rs" }

[patch."https://github.com/dali1981/ib-data-collector.git"]
ib-data-collector = { path = "../trading_project/ib-data-collector" }

[patch."https://github.com/dali1981/ib-data.git"]
ib-data = { path = "../trading_project/ib-data" }
```

## Testing

```bash
# Run demo smoke test (zero vendor adapters, hermetic)
cargo test --no-default-features -p cs-cli --test demo_smoke

# Run all workspace tests (includes demo_smoke)
cargo test --workspace

# Run tests for a specific crate
cargo test -p cs-analytics
cargo test -p cs-domain

# Run with debug logging
RUST_LOG=debug cargo test -- --nocapture
```

**Test organization:**
- **76 inline test modules** (`#[cfg(test)]`) across all crates — heaviest in cs-domain (52) and cs-analytics (17)
- **Integration tests** in `cs-backtest/tests/` (real data execution paths)
- **Fixtures** in `fixtures/` — NVDA options/equity parquet files + earnings CSV
- **Example binaries** in `cs-domain/examples/`

## License

MIT
