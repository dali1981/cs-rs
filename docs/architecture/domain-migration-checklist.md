# Domain Migration Checklist

Date: 2026-04-07
Status: Living document — update each row when work is completed.

This checklist tracks the migration status of every term in `canonical-domain-vocabulary.md`.
Each row answers: is the codebase consistent with the canonical definition?

See the vocabulary doc for what "canonical" means per concept.

---

## Checklist

| Concept | Canonical? | Old names in code? | Builder exists? | DTO split done? | Priority | Notes |
|---------|-----------|-------------------|-----------------|-----------------|----------|-------|
| `EarningsEvent` | ✅ Yes | ⚠️ Yes — `date`, `time` in stale test mocks | ❌ No | N/A | **High** | Test mocks in `cs-domain/src/rules/event.rs` and `cs-backtest/src/rules/evaluator.rs` use old field names |
| `EarningsTime` | ✅ Yes | ❌ No | N/A | N/A | Low | Stable — 3 clean variants |
| `TradingCampaign` | 🗑️ Retired | ❌ No | — | — | — | Deleted in `one-execution-path` S01 (`DOM-01`, `DOM-10`, `DOM-15`) |
| `TradeDirection` | ✅ Yes | ❌ No | N/A | N/A | Low | Stable — 2 clean variants |
| `Greeks` | ✅ Yes | ❌ No | N/A | N/A | Low | Clean; `PositionGreeks` wrapper is correct |
| `TradeIntent` | ❌ Does not exist | N/A | N/A | N/A | Deferred | Legacy `TradeOpportunity` deleted in `one-execution-path` S02 |
| `ExecutedTrade` | ❌ Does not exist | N/A | N/A | N/A | Deferred | Sole completed-trade record: `StructuredTradeResult` (legacy `*Result` types deleted in `one-execution-path` S02) |
| `TradeAccounting` | ✅ Yes | ❌ No | ✅ Factory methods | N/A | Low | Well-designed — factory pattern already in place |
| `BacktestCommand` | ⚠️ Partial | `data_dir` deprecated in `BacktestConfig` | ✅ `BacktestConfigBuilder` | ❌ No — `BacktestConfig` is DTO/domain hybrid | **High** | ADR-0003 target |
| `CampaignCommand` | 🗑️ Retired | ❌ No | — | — | — | Deleted in `one-execution-path` S01 (`APP-01`, `APP-02`) |

---

## Action items by priority

### High — do next

#### 1. Introduce `EarningsEventBuilder`

**Scope:** Add builder type in `cs-domain`, replace test helpers.

**Files to touch:**
- `cs-domain/src/entities.rs` or a new `cs-domain/src/builders/earnings_event.rs`
- `cs-domain/src/rules/event.rs` — replace `mock_event()` helper
- `cs-backtest/src/rules/evaluator.rs` — replace duplicate `mock_event()` helper
- Any test file using `EarningsEvent { ... }` direct brace init

**Acceptance:** `rg "EarningsEvent {" --type rust` returns zero results outside the builder
and the infrastructure adapter mapping function.

**Linked ADR:** ADR-0005

---

#### 2. Split `BacktestConfig` into DTO + application command

**Scope:** Separate the parsing/IO concerns from the domain intent.

**Files to touch:**
- `cs-backtest/src/config/mod.rs` — extract domain fields into `RunBacktestCommand`
- `cs-cli/src/config/builder.rs` — produce `RunBacktestCommand` from CLI args
- `cs-backtest/src/backtest_use_case.rs` — consume `RunBacktestCommand` instead of `BacktestConfig`

**Acceptance:** `BacktestConfig` contains only serialization fields (TOML-parseable).
`RunBacktestCommand` contains no `PathBuf`, no `Option<String>` timing fields.

**Linked ADR:** ADR-0003

---

#### 3. ~~Split `CampaignConfig` into DTO + application command~~ *(Retired in `one-execution-path` S01)*

`cs campaign`, `CampaignConfig`, `CampaignConfigBuilder`, and `CampaignUseCase` were deleted in `one-execution-path` S01 (`APP-01`, `APP-02`).

---

### Medium — after High items

#### 4. ~~Introduce `TradingCampaignBuilder`~~ *(Retired in `one-execution-path` S01)*

`TradingCampaign` and `TradingCampaignBuilder` were deleted in `one-execution-path` S01 (`DOM-01`, `DOM-10`, `DOM-15`).

---

#### 5. Remove `BacktestConfig.data_dir` deprecated field

**Scope:** Remove after confirming no config files in production use the old key.

**Prerequisite:** Step 2 above completed. Verify with `rg "data_dir" configs/`.

**Acceptance:** `#[serde(skip_serializing_if = "Option::is_none")] pub data_dir` removed.

---

### Deferred — needs design first

#### 6. Define `TradeIntent`

**Current state:** Legacy `TradeOpportunity` was deleted alongside the legacy trade structs in
`one-execution-path` S02. Any future `TradeIntent` design starts from `StructuredTrade` /
`VehicleSpec`.

---

#### 7. Define `ExecutedTrade`

**Current state:** The 8 legacy `*Result` structs were deleted in `one-execution-path` S02;
flat `StructuredTradeResult` (Model A) is now the sole completed-trade result type. Decomposition
into an execution envelope + accounting record (Models B/C) remains deferred.

---

## How to update this checklist

When you complete one of the action items above:

1. Change the table cell: `❌ No` → `✅ Done (YYYY-MM-DD)`
2. Strike through or remove the action item below the table.
3. Update the linked ADR if its consequences section changes.
4. Note in the PR description which checklist item was completed.
