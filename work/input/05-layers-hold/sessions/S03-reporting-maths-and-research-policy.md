# S03: Reporting maths and research-stage policy out of `cs-cli`

- **Implements Spec:** [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md) (R3, R7; D4)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-layers-hold.md`](../audits/AUDIT-layers-hold.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `PRG-08` · `PRG-09` · `PRC-12`
- **Depends on:** S02 · **Blocked by:** Owner decision `D4`
- **Status:** Planned

## Scope

1. Extract `BprSummary` (replacing inline Sharpe/RoC/max-BPR maths in `cs-cli/src/output/backtest.rs:416-515`) and `MatrixSummary` (replacing inline win-rate/mean/return maths in `cs-cli/src/commands/matrix.rs:88-169`) into `cs-backtest`, respecting configured `ReturnBasis`.
2. Move hard-coded research/risk-sweep constants (`RollingVol(20, 20)`, `risk_aversion`, `alpha`, `max_cvar`, `assumed_pairwise_corr`, `stress_to_sigma_divisor`, open-risk/BPR cap ratios) out of `cs-cli/src/args/investment.rs` into named defaults/presets in `cs-domain::investment`.
3. Unify `CONTRACT_MULTIPLIER` (currently defined 3 times across `cs-domain` and `cs-analytics`) and replace `Result<_, String>` in `cs-analytics/src/investment/` with a typed error (per `D4`).

## Red-Phase First

- Add unit tests in `cs-backtest` for `BprSummary` and `MatrixSummary` parity against existing outputs.
- Add a `check_arch.sh` guard preventing duplicate `CONTRACT_MULTIPLIER` definitions.

## Acceptance

- `CARGO_LOCKED=1 CHECK_BASE=<branch-base> bash scripts/check.sh full` exits `0`.
- `fixtures/demo_golden.txt` SHA-256 and `configs/reference.toml` baseline match [`../STATUS.md`](../STATUS.md).
