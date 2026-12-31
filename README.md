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
- `cs backtest --spread` runs 7 spread types: `calendar`, `iron-butterfly`, `long-iron-butterfly`, `straddle`, `short-straddle`, `calendar-straddle`, `post-earnings-straddle`
- `cs matrix` runs one signal across several payoff structures (straddle, strangle, butterfly, iron butterfly, condor, iron condor, vertical, calendar, calendar straddle) on shared market snapshots
- Staged capital workflow on matrix results: `cs evaluate` (unit economics), `cs risk-sweep` (target risk), `cs allocate` (walk-forward allocation)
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
- Sized chronological portfolio: `cs backtest --account-equity 100000` (optionally `--sizing-policy target-vol --target-risk 0.15`); without the flag every trade is one contract

### Configuration & Data
- Configurable strategy rules via TOML configs or CLI flags (layered: multiple TOML files + CLI overrides)
- Two data sources: finq-sdk and Interactive Brokers
- Demo mode with embedded fixture data for testing without external dependencies

### Integrations
- Python bindings via PyO3 (`cs_rust` module: Black-Scholes pricing, Greeks, IV solver, backtest execution)

## Full Usage Example

With market data connected (requires `finq-sdk` and `earnings-rs` data):

```bash
cargo run --release -p cs-cli --bin cs -- backtest \
  --start 2025-01-01 \
  --end 2025-12-31 \
  --timing-strategy PreEarnings \
  --entry-days-before 7 \
  --exit-days-before 2 \
  --min-iv-ratio 1.10 \
  --selection delta \
  --target-delta 0.50
```

## Architecture

```
cs-rs/
├── cs-analytics/        # Black-Scholes, Greeks, IV surface interpolation
├── cs-portfolio-math/  # Return distributions, portfolio allocation
├── cs-domain/           # Domain models, strategy traits, repository interfaces
├── cs-data/             # Demo fixture and file-based repositories
├── cs-data-finq/        # finq-sdk adapter
├── cs-data-ib/          # Interactive Brokers adapter
├── cs-data-earnings/    # earnings-rs adapter
├── cs-pricing/          # Leg and structure pricing
├── cs-strategy/         # Entry rules and trade construction
├── cs-position/         # Positions and delta hedging
├── cs-studies/          # Research studies (ATM IV, pricing study)
├── cs-backtest/         # Execution engine, causal portfolio, evaluation
├── cs-app/              # Composition root: wires adapters to use cases
├── cs-cli/              # Command-line interface
└── cs-python/           # PyO3 bindings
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
- **Inline test modules** (`#[cfg(test)]`) across the crates
- **Integration tests** in `cs-analytics/tests/`, `cs-backtest/tests/`, `cs-cli/tests/`, `cs-data-finq/tests/`, `cs-data-ib/tests/` and `cs-position/tests/`
- **Fixtures** in `fixtures/` — NVDA options/equity parquet files + earnings CSV
- **Library examples** in `cs-app/examples/` and `cs-pricing/examples/`

## License

MIT
