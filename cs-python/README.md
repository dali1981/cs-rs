# cs-python: Python Bindings for Calendar Spread Backtest

PyO3 bindings exposing the Rust backtest engine to Python.

## Building

The Python bindings are built using [maturin](https://www.maturin.rs/):

```bash
# Install maturin (one-time setup)
pip install maturin

# Development build (installs in current Python environment)
cd cs-python
maturin develop --release

# Production wheel
maturin build --release
```

## Usage

### Analytics Functions

```python
from cs_rust import bs_price, bs_greeks, bs_implied_volatility

# Price an option
price = bs_price(
    spot=100.0,
    strike=100.0,
    time_to_expiry=0.25,  # 3 months
    volatility=0.20,      # 20% IV
    is_call=True,
    risk_free_rate=0.05
)
print(f"Option price: ${price:.2f}")

# Calculate Greeks
greeks = bs_greeks(
    spot=100.0,
    strike=100.0,
    time_to_expiry=0.25,
    volatility=0.20,
    is_call=True
)
print(f"Delta: {greeks.delta:.4f}")
print(f"Gamma: {greeks.gamma:.4f}")
print(f"Theta: {greeks.theta:.4f}")
print(f"Vega: {greeks.vega:.4f}")

# Calculate implied volatility
iv = bs_implied_volatility(
    option_price=5.50,
    spot=100.0,
    strike=100.0,
    time_to_expiry=0.25,
    is_call=True
)
print(f"Implied volatility: {iv:.2%}")
```

### Running Backtests

```python
from cs_rust import BacktestConfig, BacktestUseCase

# Configure backtest
config = BacktestConfig(
    data_dir="/path/to/your/data",
    entry_hour=10,  # the default; override as needed
    entry_minute=0,
    exit_hour=15,
    exit_minute=45,
    min_short_dte=0,
    min_long_dte=7,
    min_iv_ratio=1.05,  # ATM IV at 7 DTE must be >= 1.05x ATM IV at 30 DTE
    parallel=True
)

# Create backtest instance
backtest = BacktestUseCase(config)

# Run backtest
result = backtest.execute(
    start_date="2024-01-01",
    end_date="2024-01-31",
    option_type="call"
)

# Analyze results
print(f"Total opportunities: {result.total_opportunities}")
print(f"Total trades: {len(result.results)}")
print(f"Win rate: {result.win_rate():.2%}")
print(f"Total P&L: ${result.total_pnl():.2f}")
print(f"Average P&L: ${result.avg_pnl():.2f}")

# Access individual trades and raw per-leg records
for trade in result.results[:5]:
    print(f"{trade.symbol} ({trade.vehicle_id}): P&L ${trade.pnl:.2f} ({trade.pnl_pct:.2f}%), {len(trade.legs)} legs")
```

### Converting to Pandas

```python
import pandas as pd

# Convert results to DataFrame
trades_data = [
    {
        'symbol': t.symbol,
        'vehicle_id': t.vehicle_id,
        'earnings_date': t.earnings_date,
        'center_strike': t.center_strike,
        'entry_net_cost': t.entry_net_cost,
        'exit_net_cost': t.exit_net_cost,
        'pnl': t.pnl,
        'pnl_pct': t.pnl_pct,
        'net_delta': t.net_delta,
        'entry_iv_ratio': t.entry_iv_ratio,
        'spot_at_entry': t.spot_at_entry,
        'spot_at_exit': t.spot_at_exit,
        'legs': [
            {
                'position': leg.position,
                'option_type': leg.option_type,
                'strike': leg.strike,
                'expiration': leg.expiration,
                'entry_delta': leg.entry_delta,
                'entry_vega': leg.entry_vega,
            }
            for leg in t.legs
        ],
    }
    for t in result.results
]

df = pd.DataFrame(trades_data)
print(df.describe())
```

## API Reference

### Analytics Module

- **`bs_price(spot, strike, time_to_expiry, volatility, is_call, risk_free_rate=0.05)`**
  Calculate option price using Black-Scholes

- **`bs_implied_volatility(option_price, spot, strike, time_to_expiry, is_call)`**
  Calculate implied volatility from market price

- **`bs_greeks(spot, strike, time_to_expiry, volatility, is_call, risk_free_rate=0.05)`**
  Calculate option Greeks (delta, gamma, theta, vega, rho)

### Domain Types

- **`Greeks`**: Greeks container with `delta`, `gamma`, `theta`, `vega`, `rho` attributes

- **`LegResult`**: Raw per-leg execution record with:
  - Contract details: `symbol`, `strike`, `expiration`, `option_type`, `position` (`"long"`/`"short"`)
  - Prices & IVs: `entry_price`, `exit_price`, `entry_iv`, `exit_iv`, `entry_source`, `exit_source`
  - Raw unsigned per-share entry Greeks (`None` when IV solve failed): `entry_delta`, `entry_gamma`, `entry_theta`, `entry_vega`

- **`TradeResult`**: Strategy-agnostic executed trade result with:
  - Identity & structure: `signal_name`, `vehicle_id`, `structure_kind`, `direction`, `option_type`, `symbol`, `earnings_date`, `earnings_time`, `center_strike`, `lower_strike`, `upper_strike`, `front_expiry`, `back_expiry`
  - Pricing & P&L: `entry_net_cost`, `exit_net_cost`, `capital_required`, `pnl`, `pnl_pct`
  - Net Greeks & IV: `net_delta`, `net_gamma`, `net_theta`, `net_vega`, `iv_entry`, `iv_exit`, `iv_change`, `entry_iv_ratio` (`front / back`)
  - P&L attribution: `delta_pnl`, `gamma_pnl`, `theta_pnl`, `vega_pnl`, `unexplained_pnl`
  - Raw legs: `legs` (`list[LegResult]`)
  - Methods: `is_winner()`

### Backtest Module

- **`BacktestConfig`**: Configuration object with:
  - `data_dir`: Path to market data (default `~/polygon/data`)
  - `data_source`: `"finq"` (default), `"ib"` or `"demo"`
  - `entry_hour`, `entry_minute`: Entry time (default `10:00`)
  - `exit_hour`, `exit_minute`: Exit time (default `15:45`)
  - `min_short_dte`, `min_long_dte`: DTE filters
  - `target_delta`: Target delta for strike selection
  - `min_iv_ratio`: Minimum ATM IV(7 DTE) / ATM IV(30 DTE)
  - `symbols`: Optional list of symbols to trade
  - `min_market_cap`: Optional market cap filter
  - `parallel`: Enable parallel processing
  - `earnings_dir`: Earnings calendar directory (default: the app default; demo fixtures when `data_source="demo"`)
  - `earnings_source`: Earnings calendar source, `"nasdaq"` (default), `"tradingview"` or `"yahoo"`

- **`BacktestUseCase`**: Main backtest executor
  - `execute(start_date, end_date, option_type)`: Run backtest

- **`BacktestResult`**: Backtest results with:
  - `results`: List of `TradeResult` objects
  - `total_opportunities`: Total opportunities before filtering
  - Methods: `win_rate()`, `total_pnl()`, `avg_pnl()`

## Performance

The Rust implementation provides significant performance improvements over pure Python:

- **Black-Scholes calculations**: ~10-20x faster
- **Backtest execution**: ~5-10x faster with parallel processing
- **Memory efficiency**: Lower memory footprint for large backtests

## Requirements

- Python 3.9 to 3.13
- Data directory with:
  - Earnings data (Parquet format)
  - Options chain data (finq-flatfiles format)
  - Equity price data (finq-flatfiles format)

## Development

```bash
# Run library conversion tests (cs-python itself sets test = false for extension-module linking)
cargo test -p cs-backtest --lib -- trade_view

# Check compilation
PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --package cs-python

# Format code
cargo fmt --package cs-python
```
