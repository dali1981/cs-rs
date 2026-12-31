# Carry on the earnings matrix study beyond July 2025

**State:** Open

**Source:** a matrix run made on 2026-12-31, after [pull request 27](https://github.com/dali1981/cs-rs/pull/27) merged.

## What was run

```bash
NO_COLOR=1 cargo run --release --locked -q -p cs-cli --bin cs -- matrix --conf configs/reference.toml --start 2025-07-01 --end 2025-07-31
```

All stocks, one contract per trade, signal `cross-earnings-1-1`. 17,050 opportunities across 11 trade structures (about 1,550 earnings events), 1,969 executed, 15,081 dropped.

## Results

| Trade structure | Trades | Win rate | Total profit or loss | Mean return |
|---|---|---|---|---|
| straddle-long | 325 | 47.7% | $37697.62 | 6.92% |
| straddle-short | 325 | 52.0% | $-38269.10 | -2.75% |
| strangle-long | 104 | 41.3% | $5077.42 | 2.28% |
| strangle-short | 104 | 58.7% | $-5142.90 | -1.12% |
| butterfly-call-long | 101 | 44.6% | $594.59 | 0.76% |
| iron-butterfly-short | 115 | 50.4% | $1923.98 | 1.98% |
| vertical-call-long | 155 | 38.7% | $-7274.08 | -3.89% |
| vertical-put-long | 161 | 47.2% | $8454.74 | 12.25% |
| calendar-call | 220 | 44.1% | $-1842.29 | 0.08% |
| calendar-put | 187 | 38.0% | $-11739.08 | 8.89% |
| calendar-straddle | 172 | 55.2% | $-956.31 | 3.37% |

## What is left to do

1. Find out why about 88% of opportunities are dropped, and which kind of stock survives.
2. Confirm whether any trading cost is deducted. None was seen in the reference configuration. If none is, rerun with costs.
3. Run more earnings seasons, so that the result does not rest on July 2025 alone.
4. Compare the structures on the same set of events, because their trade counts run from 101 to 325.

## How far to trust the results so far

One month, unexplained drops and unconfirmed costs: these numbers do not yet show that any structure makes money.
