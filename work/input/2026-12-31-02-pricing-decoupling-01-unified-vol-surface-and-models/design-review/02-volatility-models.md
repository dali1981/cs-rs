# Quantitative model review and alternatives

**State:** Open modeling recommendations; no alternative model has been benchmarked on the repository data

## 1. Separate the modeling questions correctly

The current initiative defines three axes: dynamics, intra-expiry smile, and inter-expiry rule. They are useful concepts, but not independent Cartesian-product plug-ins.

| Question                  | Examples                                                                            | Why it couples to the others                                                                                                                         |
| ------------------------- | ----------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| Query coordinate/dynamics | Strike \(K\), spot moneyness \(K/S\), forward log-moneyness \(k=\ln(K/F_T)\), delta | Delta depends on vol, time, rates, dividends, and the smile itself. SVI is naturally parameterized in \(k\), not arbitrary strike/delta coordinates. |
| Slice shape               | Linear IV, shape-preserving interpolation, raw SVI, SABR approximation              | Slice derivatives determine butterfly arbitrage and delta-to-strike behavior.                                                                        |
| Term structure            | Linear total variance, monotone spline, SSVI surface                                | Calendar constraints apply at fixed forward log-moneyness and can be violated by independently valid slices.                                         |
| Time/spot dynamics        | Sticky strike, sticky moneyness, sticky delta                                       | This defines how a calibrated artifact responds when evaluation state differs from calibration state.                                                |
| Valuation conventions     | European/American, rates, dividends, day count, delta convention                    | These determine IV inversion, forward, parity, Greeks, and the meaning of “implied vol.”                                                             |

**Recommendation:** one replaceable `VolatilityModel` owns a coherent combination of these choices. Configuration may expose a few vetted combinations, but the architecture should not promise that every dynamics variant can compose safely with every smile and term rule.

## 2. Correct the market conventions before adding models

### 2.1 Use forward/discount form with dividends

Current BS price/Greeks use \(r\) but no dividend yield ([`black_scholes.rs:76-108`](../../../../cs-analytics/src/black_scholes.rs#L76-L108)); current parity uses \(C-P=S-Ke^{-rT}\) ([`spread_pricer.rs:566-603`](../../../../cs-pricing/src/spread_pricer.rs#L566-L603)); SVI uses \(F=Se^{rT}\) ([`vol_slice.rs:165-166`](../../../../cs-analytics/src/vol_slice.rs#L165-L166)).

For a European option with continuous dividend yield \(q\), define:

\[
F_T=S e^{(r-q)T},\qquad D=e^{-rT},\qquad k=\ln(K/F_T),\qquad w(k,T)=\sigma^2(k,T)T.
\]

Then:

\[
d_1=\frac{-\,k+\tfrac12w}{\sqrt w},\qquad d_2=d_1-\sqrt w,
\]

\[
C=D[F_TN(d_1)-KN(d_2)],\qquad
P=D[KN(-d_2)-F_TN(-d_1)].
\]

Equivalently, \(d_1=[\ln(S/K)+(r-q+\sigma^2/2)T]/(\sigma\sqrt T)\). Spot delta includes \(e^{-qT}\), while the current delta coordinate \(N(d_1)\) is a forward-delta convention when \(q\ne0\). The spec must name which delta it stores.

Put-call parity becomes:

\[
C-P=S e^{-qT}-K e^{-rT}=D(F_T-K).
\]

Use one `ValuationConventions` owner for calibration, model evaluation, BS Greeks, and parity. Start with scalar `risk_free_rate` and `dividend_yield`; curves can come later only if a caller needs them. Setting `q=0` preserves current formulas but must be explicit and measured when changed.

**Literature:** [[Books/hull-j-options-futures-and-other-derivatives-2008-7th-ed/03-index-options]] (`pdf-page: 345`, `book-page: 323`) gives dividend-adjusted parity and Black–Scholes–Merton formulas. [[Books/gatheral-j-the-volatility-surface-a-practitioner-s-guide-wiley-2006-isbn/01-pages-31-60]] (`pdf-page: 42`, `book-page: 11`) defines total variance and log-strike relative to the forward.

### 2.2 State the European approximation to American equity options

Exchange-traded single-stock options are generally American, while the current inversion, parity, valuation, and Greeks are European BS. This does not make the existing backtest unusable—prints remain actual fill prices—but model-derived prices/Greeks and BS-implied IVs inherit that approximation.

- Document this as model risk in every artifact.
- Keep `ExerciseStyle::European` explicit in valuation conventions if the code can support only that style; otherwise reject unsupported styles.
- Do not apply European parity silently as an exact identity for American prints. Keep it as a named legacy fill policy, with freshness/validity checks and recorded provenance.
- A CRR binomial model is a possible later American valuation model, not a faster drop-in. An analytic American approximation could be benchmarked later, but dividend/forward consistency is the first correction.

[[Books/hull-j-options-futures-and-other-derivatives-2008-7th-ed/03-index-options]] (`pdf-page: 345`, `book-page: 323`) gives inequalities rather than exact European parity for American options; the same book notes exchange-traded stock options are generally American (`pdf-page: 203`, `book-page: 181`).

## 3. Review of the current models

### 3.1 Sticky strike

**Strengths:** direct \(O(\log n)\) lookup after indexing; no iterative solver; useful parity baseline and a reasonable regime assumption for some range-bound markets.

**Weaknesses:** a fixed-strike smile does not float with spot; linear IV across strikes plus flat wings is not globally arbitrage-free. It should be a named dynamics choice, not the hidden behavior of direct `IVSurface` calls.

### 3.2 Sticky moneyness

**Strengths:** direct and fast; captures a floating smile without sticky-delta's implicit solve; a good first runtime default after precomputation.

**Weaknesses:** current \(K/S\) moneyness ignores carry. For the quant target, prefer \(k=\ln(K/F_T)\) or explicitly retain `LegacySpotMoneyness` for parity. Those are different models and may move results.

A useful conformance identity for a pure moneyness model is:

\[
\sigma(\lambda K,\lambda S,T)=\sigma(K,S,T)
\]

when rates, dividends, time, and artifact are unchanged. Do not apply that identity to sticky strike.

### 3.3 Sticky delta

**Strengths:** common smile coordinate and useful for delta-based contract selection.

**Weaknesses:** delta is vol-dependent, so strike-to-vol evaluation is implicit and iterative. Current code rebuilds point deltas/smiles repeatedly and uses latest surface spot/time rather than each observation's state. `VolSlice`, used by delta selection, discards points whose delta rounds to 0 or 1; the private sticky-delta `DeltaSmile` has different filtering behavior. Selection and pricing also mix query spot and surface spot.

Use one named delta convention (spot/forward, call/put, premium-adjusted or not) and one evaluation state. Precompute what is fixed at calibration. Keep sticky delta as an opt-in model, not the performance default.

The floating-smile interpretation of sticky delta is discussed in [[Books/market-risk-analysis/09-pages-271-300]] (`pdf-page: 289-290`, `book-page: 256-257`; vault quality `warn`, content checked against its section headings and page anchors).

### 3.4 Linear interpolation and term structure

Current “linear” has several meanings: IV versus strike, IV versus \(K/S\), IV versus delta, and delta converted back to strike. Unifying them will not necessarily be number-preserving.

Linear total variance between expiries is a reasonable transparent baseline, **not** a proof of no arbitrage:

- At fixed forward log-moneyness \(k\), calendar no-arbitrage requires \(\partial w(k,T)/\partial T\ge0\).
- Two slices can satisfy endpoint constraints at some points and cross elsewhere.
- Nonnegative total variance alone does not rule out butterfly arbitrage.
- Current flat-IV extrapolation outside expiries is not flat total variance and should have a separate explicit name.

The current initiative's `w2 < w1` rule is therefore incomplete and can be wrong if evaluated only at fixed strike as rates/forwards change. Specify the coordinate, a calibration grid plus query-time check, and the extrapolation policy.

For a twice-differentiable slice, butterfly validation can use:

\[
g(k)=\left(1-\frac{k w_k}{2w}\right)^2
-\frac{w_k^2}{4}\left(\frac1w+\frac14\right)
+\frac{w_{kk}}2\ge0.
\]

For non-smooth linear/piecewise models, validate option-price convexity discretely on the supported grid and at knots rather than pretending analytic derivatives exist. A grid is a practical numerical check, not a proof for all \(k\); constrain the functional form where a proof is required.

[[Books/gatheral-j-the-volatility-surface-a-practitioner-s-guide-wiley-2006-isbn/01-pages-31-60]] (`pdf-page: 42-44`, `book-page: 11-13`) develops local variance in forward log-moneyness/total-variance coordinates and the derivative denominator behind butterfly/calendar consistency.

### 3.5 Raw SVI

Raw SVI is a sensible first parametric upgrade:

\[
w(k)=a+b\left[\rho(k-m)+\sqrt{(k-m)^2+\varsigma^2}\right].
\]

Current implementation issues:

- [`SVIParams::is_valid`](../../../../cs-analytics/src/svi.rs#L41-L53) checks basic parameter/nonnegative-variance conditions, not the full \(g(k)\ge0\) butterfly condition its comment claims.
- [`SVIParams::iv`](../../../../cs-analytics/src/svi.rs#L61-L69) silently returns zero on invalid variance/time.
- Five free parameters at a five-point minimum give no effective overfit protection for noisy last-trade data.
- The fit uses unweighted total-variance least squares; quote staleness/liquidity does not affect the fit.
- The file header says Gauss–Newton, but [`fit_scaled`](../../../../cs-analytics/src/svi_fitter.rs#L83-L142) is adaptive gradient descent with finite-difference gradients and up to 500 iterations.
- Slices are fitted independently, so calendar consistency is not established.

Gatheral introduces SVI and describes fitting expiries jointly subject to cross-expiry no-arbitrage, then interpolating total variance, in [[Books/gatheral-j-the-volatility-surface-a-practitioner-s-guide-wiley-2006-isbn/02-pages-61-90]] (`pdf-page: 68`, `book-page: 37`). That supports joint constraints, not the claim that independent raw-SVI slices are automatically arbitrage-free.

## 4. Alternatives, ranked for this repository

| Model                                               |                      Runtime cost after calibration | Quant value                                                           | Main risk for sparse last-trade equity data                                                       | Recommendation                                                                       |
| --------------------------------------------------- | --------------------------------------------------: | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| Indexed legacy linear                               |                                            Very low | Transparent parity baseline; easy diagnostics                         | No global no-arbitrage guarantee; inconsistent coordinates today                                  | Implement first as `LegacyLinear` with explicit semantics                            |
| Forward-moneyness linear total variance             |                                            Very low | Carry-consistent, direct, fast                                        | Still needs discrete butterfly/calendar validation                                                | Best simple new-model candidate to benchmark against legacy                          |
| Raw SVI slices                                      | Closed-form strike lookup; delta lookup may iterate | Parsimonious smooth smile and wing behavior                           | Overfit/local minima; independent slices can cross                                                | First parametric upgrade, offline only, with robust fit and arbitrage gates          |
| Shape-preserving/PCHIP/Stineman-style interpolation |                                                 Low | Less overshoot than unconstrained cubic; data-driven                  | Shape preservation in one coordinate does not guarantee option convexity or calendar no-arbitrage | Benchmark as nonparametric alternative; do not call it arbitrage-free without checks |
| SSVI/eSVI                                           |                          Low closed-form evaluation | Coherent surface parameterization with published arbitrage conditions | More global calibration and conventions to implement/verify                                       | Research after raw SVI; do not make first default                                    |
| SABR per expiry                                     |                        Low approximation evaluation | Useful forward-based smile dynamics and few interpretable parameters  | Approximation/regime limits, slice calibration and calendar joining still needed                  | Benchmark only for suitable expiries; not an obvious equity backtest default         |
| Heston/local vol/local-stochastic vol               |       High calibration; local vol needs derivatives | Full dynamics and consistent valuation in a broader modeling program  | Ill-posed/noisy derivatives and substantial complexity on sparse prints                           | Defer; not a faster interpolation replacement                                        |
| Flat IV/HV                                          |                                              Lowest | Useful benchmark and explicit-vol hedge path                          | No smile/term information                                                                         | Keep as a real implementation and control in model comparisons                       |

Gatheral cautions that SABR vol does not mean revert and presents it as suitable for short expirations in [[Books/gatheral-j-the-volatility-surface-a-practitioner-s-guide-wiley-2006-isbn/04-pages-121-150]] (`pdf-page: 122`, `book-page: 91`). This is why SABR should be a benchmark with an expiry regime, not a universal surface answer.

**SSVI citation limitation:** a vault-wide `SSVI` search found no usable direct chapter. The only returned SSRN item was a references-only book with quality `fail`, so this review does not use it to claim specific SSVI sufficient conditions. The normative spec must verify the original Gatheral–Jacquier SSVI/eSVI conditions before saying “arbitrage-free by construction.”

## 5. Recommended quant implementation path

### Stage A — coherent precomputed baseline

1. Load direct IV observations or an offline calibrated artifact; no runtime inversion.
2. Implement `LegacyLinear` to characterize existing results.
3. Implement a forward-aware sticky-moneyness model with pre-indexed slices and direct lookup.
4. Define native-coordinate term interpolation, no-look-ahead artifact selection, missing-data errors, and explicit extrapolation.
5. Use the same model for selection, pricing, hedging, and attribution at the same evaluation state.
6. Benchmark against flat vol and legacy linear using both numerical and backtest metrics.

This is the fastest meaningful improvement because it removes repeated calibration/inversion without introducing a difficult global fit.

### Stage B — robust raw SVI

1. Calibrate offline in \(k=\ln(K/F_T)\), \(w=\sigma^2T\).
2. Require enough independent, fresh observations; five points is a numerical minimum, not evidence of a reliable smile.
3. Weight according to a declared objective: quote freshness/spread/volume/open interest where available, and report IV and price errors. Do not add “vega weighting” as an unexplained magic default.
4. Use analytic derivatives or variable projection: conditional on \((\rho,m,\varsigma)\), raw SVI is linear in \((a,b)\), so those can be solved by constrained linear least squares while optimizing only three nonlinear parameters.
5. Use bounded multi-start optimization if measurements show local minima; record convergence and parameter status.
6. Validate \(g(k)\), cross-expiry total variance, wing behavior, and held-out error. Reject or mark failed slices; never silently return zero or linear fallback.
7. Persist accepted parameters and reports so execution remains closed-form and deterministic.

### Stage C — compare, do not collect models

Compare raw SVI, shape-preserving interpolation, and SSVI/eSVI only after direct quote quality is adequate. Promote a model only if it improves out-of-sample quote/price error and backtest stability without unacceptable calibration/runtime cost. SABR and full dynamic models belong in separate research with a clear use case.

## 6. Model validation metrics

A reference backtest alone cannot establish a better volatility model. Track:

- per-expiry observation count and staleness distribution;
- weighted and unweighted IV RMSE/MAE;
- price error in currency per share and as a fraction of vega where meaningful;
- maximum butterfly violation and calendar violation over a declared grid;
- extrapolation frequency and distance beyond support;
- calibration failures by reason/expiry;
- delta-to-strike error and convergence count;
- out-of-sample/held-out quote error where data permits;
- model construction and query timings;
- existing backtest significant results, recorded separately rather than treated as model-fit proof.

These metrics make “better” and “faster” falsifiable and prevent a smoother but economically worse surface from being promoted merely because the architecture is cleaner.
