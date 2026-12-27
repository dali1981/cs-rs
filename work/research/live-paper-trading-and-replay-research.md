# Research: running a strategy "live", and standing at a point in the past

Date: 2026-12-03
Question: _"I want to just run whatever strategy live and see how it does … and eventually
replace myself at a point in the past to check a situation. Not really a backtest, but very
close. Is this something that is done often, what is it called, and how is it done?"_

Short answer: **yes, this is standard practice**, it has several established names, and the
"replace myself at a point in the past" idea is one of the oldest disciplines in systematic
trading. This note maps each part of the ask to the established term, who does it, and how.

---

## 1. The three things being asked for

| The ask                                                      | Established name                                                                       | What it actually is                                                                                                                                        |
| ------------------------------------------------------------ | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| "Run whatever strategy live and see how it does"             | **Paper trading** (also _forward testing_, _dry run_)                                  | The strategy runs against live/delayed market data with simulated money; decisions and fills are recorded but nothing trades                               |
| "Replace myself at a point in the past to check a situation" | **Market replay** / **historical paper trading** (a form of **walk-forward analysis**) | Stand at date D with _only the information knowable at D_, decide, advance time one step, repeat — then compare the journal against what actually happened |
| "Not really a backtest, but very close"                      | The **event-driven / point-in-time** distinction                                       | A classic backtest reads a fixed data file with full knowledge of the window; a replay constrains every query to an _as-of_ information set                |

## 2. What each is called, and who does it

### 2.1 Paper trading

Universal practice; every serious platform ships it:

- **Interactive Brokers** — paper trading account fed by live data (this repo's sibling
  `ib-data-collector` was built against it).
- **ThinkOrSwim PaperMoney**, **TradingView Paper Trading** — retail paper accounts.
- **QuantConnect (LEAN engine)** — "paper trading" is a first-class deployment target:
  the same algorithm object runs against a live data stream with a simulated brokerage.
  This is the closest analogue to what this spec builds: _one engine, two data sources
  (live feed vs replayed history), one journal format_.

The defining property is not the money being fake — it is that **the strategy sees data in
the same shape and latency it would see with real money**, and every decision is journaled
so it can be graded later.

### 2.2 Walk-forward analysis (the "replace myself in the past" idea)

Formalized by **Robert Pardo, _The Evaluation and Optimization of Trading Strategies_
(Wiley 2008)** as _walk-forward optimization_: optimize on a window, then _trade the next
window out-of-sample_, roll forward, repeat. The stitched out-of-sample equity curve is the
honest estimate of live performance.

The user's variant — no re-optimization, just _standing at a past date and running forward_ —
is **walk-forward evaluation** (evaluation without optimization). The same idea appears under
other names in adjacent fields:

- **Rolling-origin evaluation** — forecasting literature (Tashman 2000): train on
  [0, t], evaluate on [t, t+k], roll.
- **Forward chaining / rolling out-of-sample** — ML practice.
- **Event study with as-of data** — academic finance: every input is what was knowable at
  decision time (this is the _point-in-time_ discipline, §2.4).

### 2.3 Market replay

The tooling name for "replace myself at a point in the past":

- **NinjaTrader Market Replay** — records tick data; you re-open the market at any past
  time and place simulated orders while it replays.
- **Sierra Chart Replay**, **TradingView Bar Replay** — same idea at bar granularity.
- **Event-driven engines (LEAN, Backtrader)** — "replay mode": the data feed is a
  historical file, but the strategy still receives bars as if streaming, so no
  future information can leak into a decision.

The replay is what makes it "not really a backtest": the strategy is _not handed the
dataset_ — it is handed _today's data, then tomorrow's_, and must decide with what it has.

### 2.4 Point-in-time data (the correctness core)

The thing that separates a replay from a backtest is not the loop — it is the **information
set discipline**:

- **Look-ahead bias** — using data timestamped after the decision (today's close to decide
  at today's open).
- **Restatement bias** — using a _current_ version of a calendar/estimate instead of what
  it said on decision day. Earnings calendars are restated constantly: a date announced as
  "expected" moves, times flip BMO/AMC, symbols get dropped. A replay that loads _today's_
  earnings calendar to stand at last June is silently cheating.
- **Survivorship bias** — the universe contains only symbols that still exist.

The standard fix is **bitemporal data**: every record carries _valid-time_ (when it is
true about the world) and _transaction-time_ (when we learned it). Queries are as-of both.

This repo is already halfway there:

- The `nasdaq_earnings` fetcher stores **append-only snapshots** with a `timeline` command
  that shows how a report's data evolved — transaction-time is preserved by design.
- `cs-rs` option lookups are already as-of with staleness bounds
  (`get_option_bars_at_time_within`, `last_prints_within`, RS-6.2/RS-6.8, ADR-0011) —
  the engine never asks "what is the price" but "what was the last price _by T_".
- The DoltHub dataset (see `SPEC-live-paper-trading-and-historical-replay.md`) is
  snapshot-per-date: one row per (date, contract), so any date's chain is naturally
  point-in-time.

### 2.5 Shadow trading

Prop desks run a candidate strategy **in parallel with a discretionary trader** ("shadow
book") to measure whether the algorithm adds or subtracts value relative to the human.
The user's phrase "replace myself" is the inverse of the same instrument: the journal from
the replay/paper run is graded against what the human actually did — same data, same day,
two decision makers.

## 3. How it is done in practice (the recipe every implementation converges on)

1. **One decision journal format** for live and replayed runs, so results are comparable.
   Append-only JSONL/parquet: one line per decision, fill, and mark-to-market.
2. **A driver that advances time in sessions** (one trading day per session):
   - build the information set _as of the session's decision time_,
   - run the strategy,
   - journal decisions,
   - advance, mark fills with the next session's data.
3. **As-of data access everywhere** — no query may return data newer than the session's
   decision time. Enforced in the data layer, not by developer discipline.
4. **Idempotent sessions** — re-running a session replaces that session's journal segment
   (crashes and re-runs are routine).
5. **Staged rollout**: backtest → replay → paper → small capital. Each stage uses the same
   strategy object and the same journal; only the data source changes.

## 4. Mapping to cs-rs

| Research concept       | cs-rs reality                                                                                                                          |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Event-driven engine    | Already: per-event processing, as-of chain lookups with staleness bounds (RS-6.2, ADR-0011)                                            |
| Point-in-time earnings | Already: append-only Nasdaq snapshots (`nasdaq_earnings ingest`, `timeline`)                                                           |
| Paper trading          | Missing: a daily driver + journal (the backtest engine does the per-event work)                                                        |
| Market replay          | Missing: an as-of _earnings_ cutoff in the driver; option/equity as-of lookups already exist                                           |
| Data source            | Missing: the file-based parquet adapter (spec §4) that makes any source — DoltHub history, yfinance snapshots — usable without finq/IB |

The gap is small and additive: a data adapter, a session driver, a journal. No engine
rewrite. The full design and acceptance criteria are in
[`work/specs/SPEC-live-paper-trading-and-historical-replay.md`](../specs/SPEC-live-paper-trading-and-historical-replay.md).

## 5. Sources

- Pardo, R. _The Evaluation and Optimization of Trading Strategies_, Wiley 2008 (walk-forward).
- Tashman, L. "Out-of-sample tests of forecasting accuracy," _Int. J. Forecasting_ 2000 (rolling origin).
- QuantConnect LEAN docs — paper trading & event-driven replay model.
- NinjaTrader Market Replay docs; TradingView Bar Replay docs.
- DoltHub `post-no-preference/options` — verified live 2026-12-03: 124,218,956 rows,
  schema `date, act_symbol, expiration, strike, call_put, bid, ask, vol, delta, gamma, theta, vega, rho`.
