# SPEC: Hypothesis-First Mechanism & Payoff Validation

- **Status:** Implemented (archived 2027-01-01) in [`work/archived/2026-12-23-01-signals-03-hypothesis-mechanism-first-validation/`](../archived/2026-12-23-01-signals-03-hypothesis-mechanism-first-validation/README.md)
- **Date:** 2026-12-23
- **Prerequisite Specs:**
  - [`SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md`](SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md)
  - [`SPEC-pure-signal-risk-targeting-and-capital-allocation.md`](SPEC-pure-signal-risk-targeting-and-capital-allocation.md)

---

## 1. Motivation & Core Principle

Before adding more portfolio complexity, risk overlays, or ML features, every empirical result must answer **three plain-English questions in order**:

1. **What is the simple market idea (hypothesis)?**
   *(Never lead with jargon like "`pre-earnings strangle-short` standalone edge" — lead with the economic claim, e.g., "Implied volatility rises in the 5 trading days before earnings" or "Options overprice the earnings jump so IV crush exceeds the realized move.")*
2. **Does the underlying market mechanism actually happen — and what is its full distribution?**
   *(Before looking at option P&L, measure the distribution of the market phenomenon itself: e.g., the distribution of `ΔIV` — % of events where IV increases, mean/median increase vs. mean/median decrease, quantiles — or the distribution of `|spot move| / implied move`, or signed `spot_ret_pct`.)*
3. **Does the instrument expressing that idea actually make money — and what is its win/loss return distribution?**
   *(Report wins vs. losses cleanly: `win_rate`, `loss_rate`, `mean_win_%`, `mean_loss_%`, `median_win_%`, `median_loss_%`, `payoff_ratio`, full return distribution on $C_{\min}$, breakeven half-spread, `pure_print_only` check, AND conditional strategy return when the mechanism fires vs. fails — separating **"the idea is false"** from **"the idea is true, but theta/gamma/spread eats the payoff"**.)*

---

## 2. Plain-English Hypothesis Catalog (Mapping Every Tested Result to Its Idea)

| ID | Plain-English Market Idea | Window | Market Mechanism Distribution Tested | Instruments Expressing the Idea | Diagnostic Question Answered |
|---|---|---|---|---|---|
| **H1** | **Pre-earnings IV ramp:** Implied volatility increases into the earnings announcement | Pre-earnings (`7→2d`) | `iv_change = iv_exit - iv_entry` (abs vol pts & relative `%`), `% ΔIV > 0`, mean/median IV rise vs. IV drop, quantiles | `straddle-long`, `strangle-long`, `calendar-call`, `calendar-put`, `calendar-straddle` | Does IV actually rise? When it rises, does vega profit beat theta decay and spread? |
| **H2** | **Pre-earnings calm drift (theta > gamma):** Stocks move less than implied before earnings, so selling options earns theta | Pre-earnings (`7→2d`) | `realized_to_implied_move = \|spot_exit - spot_entry\| / (spot_entry * atm_iv_front * sqrt(H/252))`, `% ratio < 1.0`, `realized_vol - atm_iv_front`, `iv_change` | `strangle-short`, `straddle-short`, `iron-butterfly-short`, `butterfly-call-long` *(defined-risk center-pinning)* | Do stocks stay calmer than implied? How often do tail moves wipe out the small wins? |
| **H3** | **Cross-earnings IV crush > realized jump:** Options overprice the earnings announcement move | Cross-earnings (`-1→+1d`) | `iv_change` (IV collapse distribution), `realized_to_implied_move` (diffusive `sqrt(H/252)` proxy), AND companion ATM `realized_to_straddle_implied = \|spot_exit - spot_entry\| / (\|entry_net_cost_straddle\| / 100)` (`% < 1×`, right tail `> 1.5× / > 2×`) | `straddle-short`, `strangle-short`, `iron-butterfly-short`, `butterfly-call-long` *(defined-risk pinning mirror of iron butterfly)* | Does IV crush consistently exceed the actual jump? Are wins enough to pay for jump losses and 2–4 leg spreads? |
| **H4** | **Cross-earnings surprise jump / cheap convexity:** Earnings produce fat-tailed moves bigger than implied | Cross-earnings (`-1→+1d`) | Right tail of `realized_to_implied_move` and ATM `realized_to_straddle_implied` (`% > 1.0×`, `% > 1.5×`, `% > 2.0×`) and `\|spot_ret_pct\|` | `straddle-long`, `strangle-long` | Are big jumps frequent/large enough to pay for frequent small losses? |
| **H5** | **Cross-earnings front-IV collapse (term-structure crush):** Front-month IV collapses faster than back-month IV across earnings | Cross-earnings (`-1→+1d`) | `iv_change` (front-weighted collapse), `\|spot_move\| / implied_move`, and (once exported) `Δ(iv_term_diff) = (iv_exit_front - iv_exit_back) - (atm_iv_front - atm_iv_back)` | `calendar-call`, `calendar-put`, `calendar-straddle` *(long calendars are **long** front-IV collapse relative to back IV, `∂V/∂σ_front = -Vega_front < 0`, `∂V/∂σ_back = +Vega_back > 0`, and **short** jump gamma + parallel/back-IV crush)* | Does front-IV collapse actually help long calendars relative to rising-IV events, and why do jump gamma, back-IV crush, and spread still eat overall P&L? |
| **H6** | **Earnings directional / skew drift:** Stocks systematically move up or down before/across earnings | Pre (`7→2d`) & Cross (`-1→+1d`) | Signed `spot_ret_pct` (`% > 0`, mean up-move %, mean down-move %, skewness) and `skew_25d_front` | `vertical-call-long` (upward drift), `vertical-put-long` (downward drift) | Is there real directional drift, or is P&L purely noise / surface-mark artifact? |

---

## 3. Required Metrics per Hypothesis Card

Every hypothesis card MUST report **three aligned blocks** (on both clean executed trades and `pure_print_only`, plus opportunity conversion `executed / opportunities`):

1. **Mechanism Distribution Block (Market Reality):**
   - `n_events` (deduplicated per `(symbol, earnings_date)` — never double-counting one earnings event across 11 vehicles!)
   - `%_mechanism_positive` (e.g., `% ΔIV > 0`, `% |move| < 1× implied`, `% spot_ret > 0`)
   - `mean`, `median`, `mean_when_positive`, `mean_when_negative`, `p5`, `p25`, `p75`, `p95`
2. **Payoff Distribution Block (Instrument Economics on $C_{\min}$):**
   - `clean_n`, `pure_print_n`, `fill_rate_pct` (`executed / opportunities`)
   - `win_rate_%`, `loss_rate_%`, `mean_win_%`, `mean_loss_%`, `median_win_%`, `median_loss_%`, `payoff_ratio` (`mean_win / |mean_loss|`), `gain_to_pain`
   - `mean_ret_%`, `median_ret_%`, `skew`, `ex_kurt`, `cvar_95_%`, `date_clustered_t`, `dsr`, `breakeven_half_spread_%`, `ret_at_1pct_hs_%`, `pure_print_mean_%`
3. **Mechanism → Payoff Attribution Block (Why It Worked or Failed):**
   - Conditional strategy return when mechanism **fired** vs. **failed** (e.g., `mean_ret | ΔIV > 0` vs. `mean_ret | ΔIV <= 0`, or `mean_ret | |move| < 1× implied` vs. `|move| >= 1× implied`)
   - Average Greek P&L share (`delta_pnl`, `gamma_pnl`, `theta_pnl`, `vega_pnl`, `unexplained_pnl`) so we can see immediately whether theta decay or gamma loss offset a true volatility move!

---

## 4. Non-Goals & Scope Discipline
- Do NOT add new portfolio optimizers, ML models, or complex filters in this step.
- Do NOT duplicate Rust statistical calculations in Python; add explicit win/loss fields cleanly in `cs-domain` / `cs-analytics` / `cs-backtest` / `cs-cli` and consume Parquet outputs in the explorer.
- Keep `fixtures/demo_golden.txt` and all `CONSTRAINTS.md` architectural invariants untouched.
