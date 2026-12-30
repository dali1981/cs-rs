# SPEC: Live paper trading and historical replay (`cs paper`, `cs replay`)

Status: Draft — unimplemented, normative target
Date: 2026-12-03
Research basis: [`work/research/live-paper-trading-and-replay-research.md`](../research/live-paper-trading-and-replay-research.md)
Related ADRs: 0001 (bounded contexts), 0003 (CLI DTOs), 0004 (repositories speak business queries), 0005 (test builders), 0010 (fill policy), 0011 (explicit chain methods)

---

## 1. Summary

Two new run modes on top of the existing backtest engine, sharing one decision journal:

| Mode | Command | What it does |
|---|---|---|
| **Live paper** | `cs paper` (or cron-driven `cs backtest`) | Each trading day: ingest fresh prices, run the strategy on the trailing window using only data known by each decision time, journal decisions and fills, accumulate a track record. No real money. |
| **Historical replay** | `cs replay --as-of 2025-08-20 --until 2025-09-05` | Stand at a past date D with **only the information knowable at D** (earnings calendar as snapshotted ≤ D, chains ≤ D, spot ≤ D), decide, advance one day, repeat. "Replace myself at a point in the past." |

Both modes are **walk-forward evaluation** (Pardo): the strategy is never handed the
dataset — it is handed one session's information set at a time. The difference from the
existing `cs backtest` is not the strategy code (unchanged) but the **information-set
discipline** and the **journal**.

## 2. Goals

- G1 — Run the earnings strategy on data from **any provider** (no finq/massive, no IB):
  a file-based parquet data source normalizes every provider into one layout.
- G2 — **Daily paper loop**: cron-friendly, idempotent, journaled; a track record builds
  up day by day from free data (yfinance snapshots + Nasdaq earnings).
- G3 — **Historical replay**: anchor at any past date, run forward session by session,
  with point-in-time earnings (append-only snapshots) and as-of prices.
- G4 — One journal format for live and replayed runs, so a replayed period and a paper
  period are directly comparable.
- G5 — Zero changes to strategy, pricing, or selection logic. All changes are data-layer
  and driver.

## 3. Non-goals

- Real order routing / brokerage integration (paper fills only, per ADR-0010 fill policy).
- Intraday tick replay. Sessions are daily; minute bars remain the engine's internal
  granularity but sources may supply daily snapshots (§4.4 defines the timing contract).
- Parameter optimization inside the loop (walk-forward *evaluation*, not *optimization*).
- Changing the demo golden (`fixtures/demo_golden.txt`) or any engine behavior.

## 4. Data layer

### 4.1 Design decision — normalize at the file boundary

Every provider (DoltHub history, yfinance snapshots, future sources) is converted **once**
into the same parquet layout on disk; the engine reads only that layout. Providers never
appear in `cs-domain` or `cs-backtest`. This mirrors the earnings side, where
`CustomFileEarningsReader` already accepts any parquet/JSON file.

```text
DoltHub clone ─┐
yfinance cron ─┼─► scripts/export_prices.py ─► data/prices/{options,equity}/…parquet ─► cs (File source)
future source ─┘
```

### 4.2 Parquet layouts

The layouts are the demo fixture schemas, generalized to any symbol
(evidence: `cs-data/src/demo_repos.rs` L492–506, L315):

**Options** — one row per (contract, snapshot):

| column | type | notes |
|---|---|---|
| `underlying` | Utf8 | e.g. `NVDA` |
| `timestamp` | Datetime(µs, UTC) | snapshot time; the as-of key |
| `expiration` | Date | contract expiry |
| `strike` | Float64 | |
| `option_type` | Utf8 | `call` / `put` |
| `close` | Float64 | last trade close, or mid `(bid+ask)/2` for quote-snapshot sources |

**Equity** — one row per (symbol, bar):

| column | type |
|---|---|
| `ticker` | Utf8 |
| `timestamp` | Datetime(µs, UTC) |
| `close` | Float64 |

Files are partitioned `underlying=…/year=…/month=…` for large sets (DoltHub export) or
single files per symbol (yfinance snapshots). The adapter scans a directory recursively.

### 4.3 The adapter (new code)

1. `DataSourceConfig::File { data_dir: PathBuf }` variant in
   `cs-app/src/data_source.rs` (alongside `Finq` and `Ib`). *(Updated 2026-12-27: moved from `cs-domain/src/config/data_source.rs` to `cs-app/src/data_source.rs` in S05; `EarningsSourceConfig` and `EarningsProvider` likewise moved to `cs-app/src/earnings_source.rs`.)*
2. `CustomFileOptionsRepository` and `CustomFileEquityRepository` in `cs-data`,
   generalizing `DemoOptionsRepository`/`DemoEquityRepository` from a hard-coded fixture
   path to `data_dir`. They implement the full repository surface
   (`cs-domain/src/repositories.rs`):

   | Options trait method | daily-snapshot behavior |
   |---|---|
   | `get_option_bars(underlying, date)` | all rows with snapshot date = `date` |
   | `get_option_minute_bars(…)` | same rows (one snapshot per day) |
   | `get_option_bars_at_time(underlying, t)` | last snapshot ≤ `t` within `max_bar_age` |
   | `get_option_bars_at_time_within(…, max_age)` | same, explicit bound (ADR-0011: no default body) |
   | `get_option_bars_at_or_after_time(…)` | backward then forward lookup, per trait contract |
   | `get_available_expirations / get_available_strikes` | distinct values from the latest snapshot ≤ `t` |

   Equity: `get_spot_price`, `get_bars`, `get_daily_closes` — last bar ≤ `t` within the
   spot age bound (RS-0.11).

3. Factory wiring: `cs-app/src/repository_factory.rs::RepositoryFactory` gains a `File` branch
   *(updated 2026-12-27: `IbRepositoryFactory` was removed in S05; `cs-app` is the single composition root)*;
   `DataSourceConfig::File` flows through `BacktestConfigBuilder` (`--data-source file
   --data-dir …`). CLI types stay DTOs (ADR-0003); dependency direction holds (ADR-0001).

### 4.4 Timing contract for daily-snapshot data (important)

The engine's default staleness bound is `DEFAULT_MAX_OPTION_BAR_AGE_MINUTES = 15`
(RS-6.2). A daily 16:00 snapshot is **stale by one trading day** at a 09:35 entry — with
default timing, a daily source produces zero trades. The contract:

- Configs that run on daily snapshots set `[timing] entry_hour = 15, entry_minute = 55`
  (the snapshot is stamped 15:55 ET of its date) and the adapter is constructed with a
  `max_bar_age` of one trading day (the factory already threads `max_bar_age`).
- The adapter stamps each snapshot's `timestamp` at 15:55 ET of the snapshot date
  (conversion in the export script, not the engine).
- Intraday sources (future yfinance hourly snapshots) relax this naturally: more
  snapshots per day → tighter effective staleness, same code.

This is a **documented consequence of data granularity**, not an engine change: the same
config on minute data and on daily data must produce identical decisions given identical
information sets; only the decision time moves.

### 4.5 Sources

| Source | Gives | Verified | Role |
|---|---|---|---|
| **DoltHub `post-no-preference/options`** | daily EOD chains 2019→present: `date, act_symbol, expiration, strike, call_put, bid, ask, vol (IV), delta, gamma, theta, vega, rho` | ✅ live 2026-12-03 — 124,218,956 rows in `option_chain`; hosted SQL API works (small queries); bulk via `dolt clone` | Historical replay + backtests |
| **yfinance** (Yahoo) | current chains (15-min delayed), daily equity history | ⚠️ endpoint live (429 without cookies; the lib handles it) | Daily paper loop; forward-building snapshot store |
| **Nasdaq earnings** (`nasdaq_earnings`) | append-only calendar snapshots, `timeline` per report | ✅ already wired as the default `EarningsSourceConfig::Provider` | Earnings calendar, point-in-time capable |
| CBOE delayed chains | full chain JSON per symbol | ❌ could not verify (403/404 on both hosts, 2026-12-03) | Optional future snapshotter |
| Tradier/Schwab/tastytrade APIs | delayed chains | not attempted (account required) | Optional future snapshotter |

Survivorship: the DoltHub dataset's symbol coverage (delisted names included or not) must
be checked on first clone — recorded as an open question (§11).

### 4.6 Point-in-time discipline (the replay correctness rule)

Every query in replay mode is bounded by the session's **decision time** `T`:

- **Prices**: adapter as-of lookups already enforce "last bar closed by `T`, within age
  bound" (RS-6.2, RS-6.8, ADR-0011). No change.
- **Earnings**: the driver passes a `knowledge_cutoff` to the earnings repository. In
  replay, `EarningsReaderAdapter` (`cs-data-earnings/src/earnings_reader_adapter.rs`, split from `cs-data` in S05) loads from the **latest snapshot ingested ≤ cutoff**
  (the `nasdaq_earnings` store is append-only with per-fetch snapshots — transaction time
  is preserved). Loading today's calendar to stand at last June is look-ahead bias and is
  the failure mode this rule exists to prevent.
- **Universe**: symbols come from the as-of earnings calendar, not from today's list.

## 5. Mode A — live paper loop

```bash
# cron 16:10 ET, weekdays
cs paper --conf configs/short_straddle_iv_filtered.toml \
         --data-source file --data-dir ~/data/prices \
         --earnings-source nasdaq
```

One session per invocation:

1. **Ingest** — the snapshotter (external script, §6 P4) has already appended today's
   yfinance chain + equity bars to `data/prices/`.
2. **Decide** — run the existing engine over the trailing window with today as the
   decision date; entries price at today's 15:55 snapshot, exits mark with the latest data.
3. **Journal** — append decisions/fills/marks (§7). A session is idempotent: re-running
   replaces that date's journal segment.
4. **Report** — the open-position mark and the cumulative track record print; a weekly
   job renders the summary table.

The engine is reused as-is: `cs paper` is a thin driver that fixes the window to
"trailing N days ending today" and turns the journal on. No new strategy code.

## 6. Mode B — historical replay

```bash
cs replay --as-of 2025-08-20 --until 2025-09-05 \
          --conf configs/short_straddle_iv_filtered.toml \
          --data-source file --data-dir ~/data/dolthub-export \
          --earnings-source nasdaq
```

The driver stands at `--as-of` date D and advances one trading day per session until
`--until`:

1. **Information set at D**: chains ≤ D (adapter as-of), spot ≤ D, earnings calendar =
   latest Nasdaq snapshot ingested ≤ D (§4.6).
2. **Decide** at the config's entry time (15:55 ET for daily data, §4.4); journal the
   decision with the information set's fingerprint (§7).
3. **Fill** at the next available price per ADR-0010 fill policy; journal the fill.
4. **Mark** open positions each session with that session's snapshot; journal the mark.
5. Repeat until `--until`. Output: the stitched out-of-session equity curve and the
   journal — the answer to "what would the strategy have done if I stood there".

Replay and paper share the driver and journal; they differ only in where the information
set comes from (history file vs today's snapshot store).

## 7. Decision journal

Append-only JSONL under `results/journal/<run_id>/`, one line per record:

```json
{"ts":"2025-08-20T19:55:00Z","kind":"decision","session":"2025-08-20","symbol":"NVDA",
 "event_date":"2025-08-28","event_time":"AMC","structure":"short_straddle",
 "legs":[{"strike":130.0,"expiration":"2025-09-05","type":"call","side":"short"}],
 "info":{"options_snapshot":"sha256:…","earnings_snapshot":"2025-08-20T12:00:00Z",
         "spot":129.45,"iv7":0.61,"iv30":0.44}}
{"ts":"…","kind":"fill","session":"2025-08-21","decision_id":"…","fills":[],"net_credit":4.85}
{"ts":"…","kind":"mark","session":"2025-08-22","decision_id":"…","mtm":-1.10}
{"ts":"…","kind":"exit","session":"2025-08-27","decision_id":"…","realized":3.20}
```

Rules: `info` fingerprints the exact information set used (hash of snapshot files +
earnings snapshot id) so any decision is auditable and reproducible; `session` is the
trading day the record belongs to; re-running a session rewrites only that session's
records. The journal is the unit of comparison between paper and replay runs.

## 8. Architecture mapping

| Concern | Crate | Notes |
|---|---|---|
| `DataSourceConfig::File` | `cs-app` (`data_source.rs`) | DTO, serde-tagged like `Finq`/`Ib` *(moved from `cs-domain` in S05; `EarningsSourceConfig` & `EarningsProvider` are in `cs-app/src/earnings_source.rs`)* |
| `CustomFile{Options,Equity}Repository` | `cs-data` | generalize `demo_repos.rs` (vendor-free crate); Polars stays behind ADR-0001 |
| `EarningsReaderAdapter` | `cs-data-earnings` | per-vendor `earnings-rs` adapter crate (split from `cs-data` in S05) |
| Driver (paper/replay sessions) | `cs-backtest` (use case) + `cs-app` (wiring) + `cs-cli` (command) | engine untouched; CLI args are DTOs (ADR-0003) |
| Journal writer/reader | `cs-backtest` (port) + impl in `cs-data` | append-only, session-idempotent |
| Export scripts (DoltHub, yfinance) | `scripts/` | Python; produce §4.2 layouts |

Dependency direction: `cs-domain` ← `cs-data` / `cs-data-earnings` ← `cs-app` ← `cs-cli` (ADR-0001, ADR-0013);
repositories speak business queries (ADR-0004); every adapter implements chain methods
explicitly (ADR-0011).

## 9. Phases & acceptance criteria

| Phase | Deliverable | Acceptance |
|---|---|---|
| **P1 — File adapter** | `DataSourceConfig::File` (in `cs-app`) + both repositories (in vendor-free `cs-data`) + `cs-app` factory / CLI wiring | `cs backtest --data-source file` runs on a copy of the demo fixtures and reproduces `fixtures/demo_golden.txt` exactly (golden untouched); unit tests with builder-built frames (ADR-0005) cover every trait method incl. staleness rejection |
| **P2 — DoltHub history** | `scripts/export_dolthub.py` (dolt SQL → §4.2 parquet) | ≥1 symbol exports with chains across ≥2 expiries; `cs backtest` over a 2024–2025 window with Nasdaq earnings produces trades |
| **P3 — Replay driver** | `cs replay --as-of … --until …` + journal + earnings knowledge cutoff | A replay anchored before a known earnings event journals decisions using only ≤-cutoff data; a test asserts a post-cutoff earnings snapshot is **not** visible (look-ahead guard) |
| **P4 — Live paper loop** | yfinance snapshotter (cron) + `cs paper` + weekly report | 5 consecutive weekday sessions journal idempotently; re-running a session replaces only its records |

`scripts/check.sh task` gates every phase (CONSTRAINTS.md floor); the demo golden must
not move.

## 10. Risks

| Risk | Mitigation |
|---|---|
| Look-ahead via restated earnings calendars | §4.6 knowledge cutoff on append-only snapshots; P3 test proves the guard |
| Daily snapshots + default 15-min staleness = zero trades | §4.4 timing contract; documented, config-level, no engine change |
| yfinance rate limits / missing symbols | snapshotter retries with backoff; missing symbols journal as `NO_DATA`, never silently skipped |
| DoltHub coverage gaps (dates/symbols, survivorship) | coverage report in P2 export; gaps journal as `NO_DATA` |
| Splits across a held position (chain strikes unadjusted per snapshot date) | replay marks positions per snapshot date; strikes are as-of each snapshot, so a split appears as a new contract — documented limitation for multi-week holds |
| Journal drift between paper and replay | one writer, one format (§7); `info` fingerprints make any row reproducible |

## 11. Open questions

1. DoltHub symbol coverage: are delisted names present? (check on first clone)
2. Does the DoltHub repo carry an equities/stocks table, or do equity bars come from
   yfinance history? (decide in P2)
3. Should `cs paper` wrap the existing `backtest` command (recommended) or add a new
   subcommand with its own session loop? (P3 decision)
4. Journal retention/rotation policy for long paper runs.
