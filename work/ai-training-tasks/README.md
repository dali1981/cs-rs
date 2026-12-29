# AI Training Tasks

Curated complex quantitative-finance and systems-engineering tasks distilled from real `cs-rs` investigations. Each card is self-contained for a human reader and includes **exact Git branches, full 40-character commit SHAs** (so any before/after state can be checked out even if feature branches are deleted), **reproduction commands**, root-cause analysis, and before/after numbers.

## Task Index

| # | Card | Branch | Key Commit(s) | Core Lesson | Headline Metric / Shift |
|---|---|---|---|---|---|
| 01 | [Positive P&L with Negative Simple Return](01-positive-pnl-negative-simple-return.md) | `fix/trustworthy-results`, `refactor/layers-hold` | `1b67bfe` (`DOM-05`), `d97673b` | Equal-weighted vs. capital-weighted return divergence & >100% tail losses | Total P&L `+$66.55` (`+3.38%` capital-weighted) vs. `-11.00%` simple mean return |
| 02 | [Tenor Volatility Interpolation ($\sigma^2 T$) & Negative Forward Variance](02-tenor-vol-interpolation-total-variance.md) | `refactor/one-definition` | `4aabfdf` → `2317ba2` (S03) | Linear IV in $\sqrt{T}$ → linear total variance $\sigma^2 T$, plus single-point wing extrapolation causing negative forward variance | `configs/reference.toml` Total P&L `-$94.96` → `+$66.55` (`+$161.51`), PF `0.85 → 1.11` |
| 03 | [Minute-Aligned Surface Spot, Sticky Models & Attribution Coupling](03-surface-spot-sticky-models-and-attribution.md) | `refactor/one-definition` | `8706874` → `29986c8` (S06) | `latest_spot` vs. snapshot spot silently collapsing `StickyStrike == StickyMoneyness`; hardcoded `StickyMoneyness` in attribution | Attribution Vega `-$1,446.74 → -$1,043.66`, Delta `$207.73 → $103.80` |
| 04 | [Missing-Quote Parity Fallback & Calendar-Arb Clamping](04-missing-quote-parity-and-calendar-arb-clamping.md) | `fix/trustworthy-results` | `bcf23f1` (`PRC-03`, S02) | "Helpful" fallbacks (`OppositeTypeParity`, `CalendarArbPolicy::Clamp`) erase backwardation and rescue invalid entries | `+$661.55` spurious exit P&L (`OppositeTypeParity`); `+$313.73` to `+$985.00` synthetic profit (`Clamp`) |
| 05 | [Put-Delta Sign Inversion & Silently Ignored `--vol-model svi`](05-put-delta-sign-and-ignored-svi-vol-model.md) | `fix/trustworthy-results` | `ba902f1` (`PRC-01/02/07`, S03) | Sign convention mismatch killing all put calendars; SVI option silently reading linear smile | Put calendars `0` → live; delta-scan `$1,005.03` (8 trades, linear) vs. `$325.73` (2 trades, SVI) |
| 06 | [Surface Marks Bias, Same-Event Expiry Mismatch & Jump Dilution](06-surface-marks-bias-and-same-event-expiry-mismatch.md) | `fix/trustworthy-results` | `d835fc3`, `c447350` (`STR-02`, S01) | Surface marks flattering long straddles; mismatched DTE floors breaking payoff identities; diffusive $\sqrt{H/252}$ diluting 1-night jumps | `straddle-long` `-$92.26/trade` (pure prints) vs. `+$16,058.57` (surface marks) |

## Using These Cards to Reconstruct a Task

To recreate a "before vs. after" benchmark from any card (even if the branch has been deleted):

```bash
# Check out the exact "before" commit (or <fix-sha>~1) in a detached worktree:
git worktree add /tmp/cs-task-before <before-sha>
# Compare against the exact "after" commit:
git show <after-sha> --stat
```
