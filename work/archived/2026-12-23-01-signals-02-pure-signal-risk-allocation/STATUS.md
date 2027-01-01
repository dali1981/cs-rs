# Status: Pure Signal Evaluation, Target-Risk Sizing & Capital Allocation

- **Implements Spec:** [`SPEC-pure-signal-risk-targeting-and-capital-allocation.md`](../../specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md)
- **Initiative Home:** [`README.md`](README.md)
- **Plan:** [`PLAN.md`](PLAN.md)
- **Branch:** `feat/pure-signal-risk-allocation` (branched from `refactor/signal-structure-decoupling` @ `b48e653`)

## Round Tracker

| Round | Session | Dev (`Helium`) | Review (`Neon High`) | Improvement (`Helium`) | Verification | Status |
|---|---|---|---|---|---|---|
| 1 | [S01](sessions/S01-pure-signal-domain-and-analytics.md) | Done (276 + 131 tests) | Done (0 critical, 8 major, 11 minor) | Done (all 8 major + minor fixes applied) | Passed (`cs-domain` 278, `cs-analytics` 135, clippy 0, `check_arch.sh` 56/56 + 91/91 + 0 warn) | Done |
| 2 | [S02](sessions/S02-daily-mtm-unit-risk-and-discrete-sizer.md) | Done (38 + 59 tests) | Done (Helium + Neon High sign-off) | Done (all 21 + 5 residual fixes) | Passed (`cs-position` 44, `cs-backtest` 82, clippy 0, `check_arch.sh` 56/56 + 91/91 + 0 warn, `demo_smoke` 2/2) | Done |
| 3 | [S03](sessions/S03-portfolio-allocator-and-cli-commands.md) | Done (77 + 85 tests) | Done (Neon High sign-off) | Done (all 21 fixes) | Passed (workspace 0 fail, `experimental-cli` 92, `demo_smoke` 2/2, clippy 0, `check_arch.sh` 56/56 + 91/91 + 0 warn) | Done |
| 4 | [S04](sessions/S04-interactive-explorer-and-empirical-validation.md) | Done (explorer + Q3 & FY2025 runs + audit) | Done (Neon High sign-off) | Done (all 10 fixes) | Passed (`ipython` exit 0, `check_arch.sh` 56/56 + 91/91 + 0 warn, workspace 0 fail, `experimental-cli` 92, `demo_smoke` 2/2) | Done |
| 5 | [S05](sessions/S05-followup-largecap-net-costs-and-win-loss-metrics.md) | Planned | Pending | Pending | Pending | Planned (Follow-up) |
