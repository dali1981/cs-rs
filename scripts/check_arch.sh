#!/usr/bin/env bash
# Architecture fitness checks — run locally before pushing.
#
# Runs all architectural invariant checks:
#   1. Dependency direction (cargo metadata — structural, not grep)
#   2. Public API purity (no infra types in domain public signatures)
#   3. Vocabulary protection (deprecated aliases have not reappeared)
#   4. Warning budget (current counts must not exceed baseline; fails closed)
#   5. Notebook hygiene (zero .ipynb files, Python compiles, no import-time .env)
#
# Usage:  bash scripts/check_arch.sh
# Exit:   0 = all checks passed, 1 = at least one failed.

set -euo pipefail
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

overall_fail=0

section() { echo; echo "─── $1 ───"; }
pass() { echo "  OK   $1"; }
fail() { echo "  FAIL $1"; overall_fail=1; }

# ─────────────────────────────────────────────────────────────────────────────
# 1. Dependency direction (structural — cargo metadata)
# ─────────────────────────────────────────────────────────────────────────────
section "1. Dependency direction"
if python3 scripts/check_dependencies.py; then
  : # output already printed by the script
else
  overall_fail=1
fi

# ─────────────────────────────────────────────────────────────────────────────
# 2. Public API purity
# ─────────────────────────────────────────────────────────────────────────────
section "2. Public API purity"
if bash scripts/check_public_api.sh; then
  : # output already printed
else
  overall_fail=1
fi

# ─────────────────────────────────────────────────────────────────────────────
# 3. Vocabulary protection (grep — deprecated aliases must not reappear)
# ─────────────────────────────────────────────────────────────────────────────
section "3. Vocabulary protection"

vocab_fail=0
vocab_check() {
  local label=$1 pattern=$2 path=$3
  if grep -rn "$pattern" "$path" --include="*.rs" -q 2>/dev/null; then
    echo "  FAIL [$label]: pattern '$pattern' found in $path"
    grep -rn "$pattern" "$path" --include="*.rs" | sed 's/^/    /'
    vocab_fail=1
    overall_fail=1
  else
    pass "$label"
  fi
}

vocab_check "Straddle alias not reintroduced"           "pub type Straddle"           cs-domain/src/
vocab_check "ShortIronButterfly alias not reintroduced" "pub type ShortIronButterfly" cs-domain/src/
vocab_check "TradingStrategy trait not reintroduced"    "pub trait TradingStrategy"   cs-domain/src/
vocab_check "StraddleStrategy alias not reintroduced"   "pub type StraddleStrategy"   cs-backtest/src/
vocab_check "no clap:: in cs-analytics"                 "clap::\|use clap"            cs-analytics/src/
vocab_check "no polars:: in cs-analytics"               "polars::\|use polars"        cs-analytics/src/
vocab_check "no clap:: in cs-portfolio-math"            "clap::\|use clap"            cs-portfolio-math/src/
vocab_check "no polars:: in cs-portfolio-math"          "polars::\|use polars"        cs-portfolio-math/src/
vocab_check "no clap:: in cs-domain"                    "clap::\|use clap"            cs-domain/src/
vocab_check "no polars:: in cs-domain"                  "polars::\|use polars"        cs-domain/src/
vocab_check "no clap:: in cs-data"                      "clap::\|use clap"            cs-data/src/
vocab_check "no clap:: in cs-data-finq"                 "clap::\|use clap"            cs-data-finq/src/
vocab_check "no clap:: in cs-data-ib"                   "clap::\|use clap"            cs-data-ib/src/
vocab_check "no clap:: in cs-data-earnings"             "clap::\|use clap"            cs-data-earnings/src/
vocab_check "no clap:: in cs-app"                       "clap::\|use clap"            cs-app/src/
vocab_check "no clap:: in cs-pricing"                   "clap::\|use clap"            cs-pricing/src/
vocab_check "no polars:: in cs-pricing"                 "polars::\|use polars"        cs-pricing/src/
vocab_check "no clap:: in cs-strategy"                  "clap::\|use clap"            cs-strategy/src/
vocab_check "no polars:: in cs-strategy"                "polars::\|use polars"        cs-strategy/src/
vocab_check "no clap:: in cs-position"                  "clap::\|use clap"            cs-position/src/
vocab_check "no polars:: in cs-position"                "polars::\|use polars"        cs-position/src/
vocab_check "no clap:: in cs-studies"                   "clap::\|use clap"            cs-studies/src/
vocab_check "no polars:: in cs-studies"                 "polars::\|use polars"        cs-studies/src/
vocab_check "no clap:: in cs-backtest"                  "clap::\|use clap"            cs-backtest/src/
vocab_check "no polars:: in cs-backtest"                "polars::\|use polars"        cs-backtest/src/
vocab_check "no cs_pricing re-export in cs-backtest"    "pub use cs_pricing"          cs-backtest/src/
vocab_check "no pricing/hedge/config leakage in cs-strategy" "PricingModel\|FillPolicy\|HedgeConfig\|MarginConfig\|BacktestConfig" cs-strategy/src/
vocab_check "no portfolio:: in cs-strategy"               "investment::\|portfolio::"         cs-strategy/src/
vocab_check "no root pub use portfolio in cs-domain"    "pub use.*investment\|pub use.*portfolio" cs-domain/src/lib.rs

strip_comments_check() {
  local label=$1 pattern=$2 path=$3
  local hits
  hits=$(python3 - "$pattern" "$path" <<'PY'
import pathlib, re, sys
pat = re.compile(sys.argv[1])
target = pathlib.Path(sys.argv[2])
files = [target] if target.is_file() else sorted(target.rglob("*.rs"))
found = []
for f in files:
    for lineno, line in enumerate(f.read_text(encoding="utf-8").splitlines(), 1):
        code = line.split("//", 1)[0]
        if pat.search(code):
            found.append(f"{f}:{lineno}: {line.strip()}")
print("\n".join(found))
PY
)
  if [ -n "$hits" ]; then
    echo "  FAIL [$label]: pattern '$pattern' found in $path"
    printf '%s\n' "$hits" | sed 's/^/    /'
    vocab_fail=1
    overall_fail=1
  else
    pass "$label"
  fi
}

strip_comments_check "no StructuredMatrixRow definition in cs-cli" '\bstruct\s+StructuredMatrixRow\b' cs-cli/src/
strip_comments_check "no read_matrix_snapshots definition in cs-cli" '\bfn\s+read_matrix_snapshots\b' cs-cli/src/
strip_comments_check "no polars:: in cs-cli" 'polars::|use polars' cs-cli/src/

for entry in cs-domain/src/*; do
  base="$(basename "$entry")"
  if [ "$base" = "portfolio" ] || [ "$base" = "lib.rs" ]; then
    continue
  fi
  strip_comments_check "no portfolio import in $entry" '(use\b.*\b(investment|portfolio)\b|\b(investment|portfolio)::)' "$entry"
done

strip_comments_check "no portfolio module in cs-analytics" '(use\b.*\b(investment|portfolio)\b|\b(investment|portfolio)::|\bmod\s+(investment|portfolio)\b)' cs-analytics/src

layer_check() {
  local label=$1 pattern=$2 file=$3
  if grep -n "$pattern" "$file" >/dev/null 2>&1; then
    echo "  FAIL [$label]: pattern '$pattern' found in $file"
    grep -n "$pattern" "$file" | sed 's/^/    /'
    vocab_fail=1
    overall_fail=1
  else
    pass "$label"
  fi
}

layer_check "portfolio::common acyclic"      "pure_signal\|risk_target\|allocation" cs-domain/src/portfolio/common.rs
layer_check "portfolio::pure_signal acyclic" "risk_target\|allocation"              cs-domain/src/portfolio/pure_signal.rs
layer_check "portfolio::risk_target acyclic" "allocation"                           cs-domain/src/portfolio/risk_target.rs

strip_comments_check "no DataSourceConfig in cs-domain"       '\bDataSourceConfig\b' cs-domain/src/
strip_comments_check "no DataSourceConfig in cs-backtest"     '\bDataSourceConfig\b' cs-backtest/src/
strip_comments_check "no EarningsSourceConfig in cs-domain"   '\bEarningsSourceConfig\b' cs-domain/src/
strip_comments_check "no EarningsSourceConfig in cs-backtest" '\bEarningsSourceConfig\b' cs-backtest/src/
strip_comments_check "no EarningsProvider in cs-domain"       '\bEarningsProvider\b' cs-domain/src/
strip_comments_check "no EarningsProvider in cs-backtest"     '\bEarningsProvider\b' cs-backtest/src/
strip_comments_check "no BacktestUseCaseEnum in cs-cli"   '\bBacktestUseCaseEnum\b' cs-cli/src/
strip_comments_check "no BacktestUseCaseEnum in cs-app"   '\bBacktestUseCaseEnum\b' cs-app/src/
strip_comments_check "no vendor repo types in cs-cli"     '\b(FinqOptionsRepository|FinqEquityRepository|IbOptionsRepository|IbEquityRepository|EarningsReaderAdapter)\b' cs-cli/src/
strip_comments_check "no vendor repo types in cs-python"  '\b(FinqOptionsRepository|FinqEquityRepository|IbOptionsRepository|IbEquityRepository|EarningsReaderAdapter)\b' cs-python/src/

strip_comments_check "no CampaignUseCase in cs-backtest"          '\bCampaignUseCase\b'          cs-backtest/src/
strip_comments_check "no CampaignUseCase in cs-app"               '\bCampaignUseCase\b'          cs-app/src/
strip_comments_check "no CampaignUseCase in cs-cli"               '\bCampaignUseCase\b'          cs-cli/src/
strip_comments_check "no SessionExecutor in cs-backtest"          '\bSessionExecutor\b'          cs-backtest/src/
strip_comments_check "no SessionExecutor in cs-app"               '\bSessionExecutor\b'          cs-app/src/
strip_comments_check "no SessionExecutor in cs-cli"               '\bSessionExecutor\b'          cs-cli/src/
strip_comments_check "no DefaultTradeFactory in cs-backtest"      '\bDefaultTradeFactory\b'      cs-backtest/src/
strip_comments_check "no DefaultTradeFactory in cs-app"           '\bDefaultTradeFactory\b'      cs-app/src/
strip_comments_check "no DefaultTradeFactory in cs-cli"           '\bDefaultTradeFactory\b'      cs-cli/src/
strip_comments_check "no TradeExecutor in cs-backtest"            '\bTradeExecutor\b'            cs-backtest/src/
strip_comments_check "no TradeExecutor in cs-app"                 '\bTradeExecutor\b'            cs-app/src/
strip_comments_check "no TradeExecutor in cs-cli"                 '\bTradeExecutor\b'            cs-cli/src/
strip_comments_check "no execute_trade_lifecycle in cs-backtest"  '\bexecute_trade_lifecycle\b'  cs-backtest/src/
strip_comments_check "no execute_trade_lifecycle in cs-app"       '\bexecute_trade_lifecycle\b'  cs-app/src/
strip_comments_check "no execute_trade_lifecycle in cs-cli"       '\bexecute_trade_lifecycle\b'  cs-cli/src/
strip_comments_check "no pub trait TradeFactory in cs-domain"     '\bpub\s+trait\s+TradeFactory\b'     cs-domain/src/
strip_comments_check "no pub trait RollableTrade in cs-domain"    '\bpub\s+trait\s+RollableTrade\b'    cs-domain/src/
strip_comments_check "no pub enum OptionStrategy in cs-domain"    '\bpub\s+enum\s+OptionStrategy\b'    cs-domain/src/
strip_comments_check "no pub struct TradingCampaign in cs-domain" '\bpub\s+struct\s+TradingCampaign\b' cs-domain/src/
strip_comments_check "no pub enum PeriodPolicy in cs-domain"      '\bpub\s+enum\s+PeriodPolicy\b'      cs-domain/src/
strip_comments_check "no pub enum RollPolicy in cs-domain"        '\bpub\s+enum\s+RollPolicy\b'        cs-domain/src/
strip_comments_check "no pub enum ExpirationPolicy in cs-domain"  '\bpub\s+enum\s+ExpirationPolicy\b'  cs-domain/src/

strip_comments_check "no legacy trade structs in cs-domain" '\bpub\s+struct\s+(CalendarSpread|LongStraddle|ShortStraddle|CalendarStraddle|IronButterfly|LongIronButterfly|Strangle|Butterfly|Condor|IronCondor|TradeOpportunity)\b' cs-domain/src/
strip_comments_check "no legacy Result structs in cs-domain"   '\b(CalendarSpreadResult|IronButterflyResult|StraddleResult|CalendarStraddleResult|StrangleResult|ButterflyResult|CondorResult|IronCondorResult)\b' cs-domain/src/
strip_comments_check "no legacy Result structs in cs-position" '\b(CalendarSpreadResult|IronButterflyResult|StraddleResult|CalendarStraddleResult|StrangleResult|ButterflyResult|CondorResult|IronCondorResult)\b' cs-position/src/
strip_comments_check "no legacy Result structs in cs-backtest" '\b(CalendarSpreadResult|IronButterflyResult|StraddleResult|CalendarStraddleResult|StrangleResult|ButterflyResult|CondorResult|IronCondorResult)\b' cs-backtest/src/
strip_comments_check "no legacy Result structs in cs-cli"      '\b(CalendarSpreadResult|IronButterflyResult|StraddleResult|CalendarStraddleResult|StrangleResult|ButterflyResult|CondorResult|IronCondorResult)\b' cs-cli/src/
strip_comments_check "no retired pricer traits or newtypes in cs-pricing"  '\b(TradePricer|ToTradingContext|SpreadPricing|StranglePricer|ButterflyPricer|CondorPricer|IronCondorPricer|ShortStraddlePricer|CalendarSpreadPricer|IronButterflyCompositePricer|LongIronButterflyCompositePricer|CalendarStraddleCompositePricer|StructuredTradePricer)\b' cs-pricing/src/
strip_comments_check "no retired pricer traits or newtypes in cs-position" '\b(TradePricer|ToTradingContext|SpreadPricing|StranglePricer|ButterflyPricer|CondorPricer|IronCondorPricer|ShortStraddlePricer|CalendarSpreadPricer|IronButterflyCompositePricer|LongIronButterflyCompositePricer|CalendarStraddleCompositePricer|StructuredTradePricer)\b' cs-position/src/
strip_comments_check "no retired pricer traits or newtypes in cs-backtest" '\b(TradePricer|ToTradingContext|SpreadPricing|StranglePricer|ButterflyPricer|CondorPricer|IronCondorPricer|ShortStraddlePricer|CalendarSpreadPricer|IronButterflyCompositePricer|LongIronButterflyCompositePricer|CalendarStraddleCompositePricer|StructuredTradePricer)\b' cs-backtest/src/
strip_comments_check "no SymmetricMultiLegSelector in cs-strategy" '\bSymmetricMultiLegSelector\b' cs-strategy/src/
strip_comments_check "no HasBprTimeline or HasDailyMarks in cs-position" '\b(HasBprTimeline|HasDailyMarks)\b' cs-position/src/
strip_comments_check "no HasBprTimeline or HasDailyMarks in cs-cli"      '\b(HasBprTimeline|HasDailyMarks)\b' cs-cli/src/

# StrategySpec is not listed: cs_domain::portfolio::StrategySpec reclaimed the name.
strip_comments_check "no retired run-contract types in cs-backtest" '\b(RunInput|RunOutput|RunSummary|StrategyFamily|RunBacktestCommand|BacktestPeriod|ExecutionSpec|FilterSet|RiskConfig)\b' cs-backtest/src/
strip_comments_check "no retired run-contract types in cs-app" '\b(RunInput|RunOutput|RunSummary|StrategyFamily|RunBacktestCommand|BacktestPeriod|ExecutionSpec|FilterSet|RiskConfig|command_to_config|create_backtest_from_config)\b' cs-app/src/
strip_comments_check "no retired run-contract types or command mapper in cs-cli" '\b(RunInput|RunOutput|RunSummary|StrategyFamily|RunBacktestCommand|BacktestPeriod|ExecutionSpec|FilterSet|RiskConfig|command_to_config|map_config_to_command|create_backtest_from_config)\b' cs-cli/src/
strip_comments_check "no retired run-contract types in cs-python" '\b(RunInput|RunOutput|RunSummary|StrategyFamily|RunBacktestCommand|command_to_config|create_backtest_from_config)\b' cs-python/src/
strip_comments_check "no data_dir field on BacktestConfig" '\bpub\s+data_dir\b' cs-backtest/src/config/mod.rs

# one-definition S01: retired second definitions stay retired
strip_comments_check "no retired multi-leg or strategy types in cs-domain" '\b(MultiLegStrategyType|MultiLegStrategyConfig|CenterConfig|SymmetricWingConfig|DistanceSpec|TradeStructure|FailedTrade)\b' cs-domain/src/
strip_comments_check "no domain SpreadType in cs-domain"            '\bSpreadType\b'   cs-domain/src/
strip_comments_check "no TradeTiming trait in cs-domain"            '\bTradeTiming\b'  cs-domain/src/
strip_comments_check "no HedgeState in cs-domain"                   '\bHedgeState\b'   cs-domain/src/
strip_comments_check "no second surface builder on SpreadPricer"    '\bbuild_iv_surface\b'  cs-pricing/src/spread_pricer.rs
strip_comments_check "no unused PricingError variants"              '\b(NoData|MissingColumn|Polars)\b' cs-pricing/src/spread_pricer.rs
strip_comments_check "no spread P&L attribution in cs-analytics"    '\b(calculate_spread_pnl_attribution|calculate_pnl_attribution|PnLAttribution)\b' cs-analytics/src/

# one-definition S02: one home per pricing constant, no substituted values.
# Like strip_comments_check, but production code only: test files and #[cfg(test)] items are skipped.
# shortcut: counts braces line by line; use a real parser if a multi-line string in a test ever unbalances them.
prod_code_check() {
  local label=$1 pattern=$2
  shift 2
  local hits
  if ! hits=$(python3 - "$pattern" "$@" <<'PY'
import os, pathlib, re, sys
hits = []
pat = re.compile(sys.argv[1])
# "!path" excludes that file, or everything under that directory
allowed = [a[1:].rstrip("/") for a in sys.argv[2:] if a.startswith("!")]
targets = [a for a in sys.argv[2:] if not a.startswith("!")] or sorted(map(str, pathlib.Path(".").glob("cs-*/src")))
literal = re.compile(r'"(?:\\.|[^"\\])*"' + r"|'(?:\\.|[^'\\])'")
for target in map(pathlib.Path, targets):
    if not target.exists():
        sys.exit(f"missing guard target {target}")
    for f in [target] if target.is_file() else sorted(target.rglob("*.rs")):
        if any(str(f) == a or str(f).startswith(a + "/") for a in allowed) or f.name in ("tests.rs", "testing.rs", "test_fixtures.rs") or f.name.endswith("_tests.rs") or "tests" in f.parts:
            continue
        skipping, opened, depth = False, False, 0
        for lineno, line in enumerate(f.read_text(encoding="utf-8").splitlines(), 1):
            code = line.split("//", 1)[0]
            if not skipping and "#[cfg(test)]" in code:
                skipping, opened, depth = True, False, 0
                code = code.split("#[cfg(test)]", 1)[1]
            if skipping:
                bare = literal.sub("", code)
                depth += bare.count("{") - bare.count("}")
                opened = opened or "{" in bare
                if (opened and depth <= 0) or (not opened and bare.rstrip().endswith((";", ","))):
                    skipping = False
            elif pat.search(code):
                hits.append(f"{f}:{lineno}: {line.strip()}")
if len(hits) > int(os.environ.get("PROD_MAX", 0)):
    print("\n".join(hits))
PY
); then
    fail "$label (guard could not run)"
  elif [ -n "$hits" ]; then
    fail "[$label]: pattern '$pattern'"
    printf '%s\n' "$hits" | sed 's/^/    /'
  else
    pass "$label"
  fi
}

prod_code_check "no BacktestResult::total_pnl_with_hedge alias" 'pub fn total_pnl_with_hedge\b' cs-backtest/src/engine/backtest_use_case/
prod_code_check "no simulate_with_hedging wrapper" '\bsimulate_with_hedging\b' cs-position/src cs-backtest/src
prod_code_check "no execute_priced_trade wrapper" '\bexecute_priced_trade\b' cs-backtest/src
prod_code_check "no BacktestResult accounting helper duplicates" 'pub fn (capital_weighted_return|total_capital_deployed|return_on_capital|return_basis_coverage)\b' cs-backtest/src/engine/backtest_use_case/
PROD_MAX=2 prod_code_check "no duplicate compute_atm_ivs call in GenerateIvTimeSeriesUseCase" 'compute_atm_ivs\(' cs-studies/src/atm_iv_use_case.rs
prod_code_check "no inline Avg P&L division in entry points" 'Decimal::from\(result\.successful_trades\(\)\)' cs-cli/src cs-python/src
prod_code_check "one DEFAULT_RISK_FREE_RATE"   'const\s+DEFAULT_RISK_FREE_RATE\b' '!cs-analytics/src/black_scholes.rs'
prod_code_check "no literal risk-free rate"    'risk_free_rate\s*[:=]\s*0\.05\b'
prod_code_check "no positional rate literal"   ',\s*0\.05\b|^\s*0\.05\s*,?\s*$' cs-position/src/hedging/engine.rs cs-position/src/attribution/mod.rs
prod_code_check "one market close definition"  'MarketTime::new\(\s*16\s*,\s*0\s*\)'
prod_code_check "one solver IV bounds"         'min_iv\s*:\s*0\.0001\b' '!cs-analytics/src/black_scholes.rs'
prod_code_check "one surface IV bounds"        'min_iv\s*:\s*0\.01\b|0\.01\s*\.\.=?\s*5\.0' '!cs-pricing/src/iv_validation.rs'
prod_code_check "no substituted surface/strike values" 'unwrap_or\(\s*(0\.0|0\.5|1\.0)\s*\)' cs-analytics/src/iv_surface.rs cs-analytics/src/delta_surface.rs cs-analytics/src/iv_model.rs cs-pricing/src/spread_pricer.rs cs-position/src/hedging/delta_providers/common.rs cs-data-ib/src/ib_options_repo.rs
prod_code_check "no infallible Strike to f64"  'impl\s+From<Strike>\s+for\s+f64' cs-domain/src
prod_code_check "no Result<_, String> in cs-backtest portfolio and evaluation" 'Result<.*,\s*String>' cs-backtest/src/portfolio cs-backtest/src/evaluation
# CONSTRAINTS.md: the count of production `.unwrap()` lines only goes down
prod_code_check "no unwrap() in production code" '\.unwrap\(\)'
# CONSTRAINTS.md: falling caps for silent-zero fallbacks and stringly errors (R6)
PROD_MAX=6  prod_code_check "production unwrap_or(0.0) count <= 6"     'unwrap_or\(\s*0\.0\s*\)'
PROD_MAX=72 prod_code_check "production Result<_, String> count <= 72" 'Result<.*,\s*String>'
# R4: runtime env and home-dir reads belong only in cs-app and cs-cli
# shortcut: a text match, so `use std::env::var; var(..)` slips through; use clippy disallowed-methods if it happens
prod_code_check "no env::var or home_dir outside cs-app and cs-cli" \
  '\b(env::var(_os)?|env::vars(_os)?|home_dir)\b' '!cs-app/src' '!cs-cli/src'
prod_code_check "no demo_fixtures_dir in cs-data" '\bdemo_fixtures_dir\b' cs-data/src
prod_code_check "no substituted values in the ATM IV writers" 'unwrap_or\(\s*0\.0\s*\)' cs-data/src/artifacts/atm_iv.rs
# layers-hold S04: one run facade, thin CLI
prod_code_check "no Default impl on Demo repositories" 'impl\s+Default\s+for\s+Demo(Options|Equity|Earnings)Repository' cs-data/src/demo_repos.rs
prod_code_check "no literal 15-minute bar age in cs-cli" 'Duration::minutes\(\s*15\s*\)' cs-cli/src
prod_code_check "no Calendar Spread Backtest branding in cs-cli" 'Calendar Spread Backtest' cs-cli/src
prod_code_check "no MatrixArgs::to_backtest_args" '\bfn\s+to_backtest_args\b' cs-cli/src
prod_code_check "no infer_signal_name in cs-cli" '\bfn\s+infer_signal_name\b' cs-cli/src
prod_code_check "no pub mod in cs-cli lib.rs" '^\s*pub\s+mod\b' cs-cli/src/lib.rs

# one-definition S03 stage 1: one bar-to-point path, one leg-pricing entry point
PROD_MAX=1 prod_code_check "one IV solve in the surface builder"  'bs_implied_volatility\(' cs-pricing/src/iv_surface_builder.rs
PROD_MAX=1 prod_code_check "one IVPoint in the surface builder"   'IVPoint\s*\{'         cs-pricing/src/iv_surface_builder.rs
prod_code_check "one SpreadPricer leg entry point" '\bprice_leg_with_same_day\b' cs-pricing/src
# one-definition S03 stage 2: one time-to-close rule, total variance across expiries (D2)
prod_code_check "no sqrt-time or clamped-day term interpolation" '\.num_days\(\)\.max\(1\)|sqrt_time' cs-analytics/src/iv_surface.rs cs-analytics/src/iv_model.rs
prod_code_check "no whole-day time to expiry" '\.num_days\(\)\s+as\s+f64\s*/\s*YEAR_DAYS|as_of\.date_naive\(\)\)\.num_days\(\)' cs-analytics/src/iv_surface.rs cs-analytics/src/iv_model.rs cs-analytics/src/delta_surface.rs
prod_code_check "no nearest-expiry snap" '\binterpolate_nearest_expiry\b' cs-analytics/src/iv_model.rs
# one-definition S04: one structure identity, vehicle table, strangle margin and entry static-arb owner
strip_comments_check "no TradeType in cs-domain" '\bTradeType\b' cs-domain/src/
prod_code_check "no TradeType across workspace" '\bTradeType\b'
PROD_MAX=1 prod_code_check "one canonical vehicle table" '"straddle-long"' cs-strategy/src/vehicle.rs
prod_code_check "no inline short-strangle margin formula" '\((c_margin|call_naked)\s*\+\s*\*?(pp|put_prem)' cs-position/src/settlement/structured_trade_impl.rs cs-domain/src/accounting/bpr/mod.rs
prod_code_check "one entry static-arb owner" 'unclamped_(min|max)_terminal_pnl_per_share' cs-position/src/sizing/unit_risk.rs

# one-definition S05: per-structure entry floors, TradingPeriodSpec is the only timing owner
strip_comments_check "no TimingStrategy in cs-strategy" '\bTimingStrategy\b' cs-strategy/src/
prod_code_check "no TimingStrategy across workspace" '\bTimingStrategy\b'
strip_comments_check "no legacy domain timing structs in cs-domain" '\b(EarningsTradeTiming|StraddleTradeTiming|PostEarningsStraddleTiming)\b' cs-domain/src/
prod_code_check "no spread-specific ExecutionConfig presets" 'ExecutionConfig::for_(straddle|calendar_spread|iron_butterfly|calendar_straddle)\b'
prod_code_check "no SpreadType dispatch in entry checks" '\bMinEntryCostExt\b|\.for_spread\(' cs-backtest/src/config/
prod_code_check "no dead min_credit field on ExecutionConfig" '\bmin_credit\b' cs-position/src/settlement/

# one-definition S06: attribution uses the run's PricingModel
prod_code_check "no hard-coded StickyMoneyness in attribution" 'PricingModel::StickyMoneyness' cs-position/src/attribution

# layers-hold S01: domain ports carry no storage-library errors, logging or unconditional test doubles
strip_comments_check "no RepositoryError::Polars in cs-domain" '\bPolars\(' cs-domain/src/repositories.rs
strip_comments_check "no RepositoryError::Io in cs-domain"     '\bIo\(' cs-domain/src/repositories.rs
strip_comments_check "no tracing in cs-domain"                 '\btracing::|use tracing\b' cs-domain/src/
if grep -B1 '^pub mod testing;' cs-domain/src/lib.rs | grep -q 'feature = "test-support"'; then
  pass "cs-domain::testing is feature-gated"
else
  fail "cs-domain::testing is feature-gated"
fi
# prod_code_check skips test_fixtures.rs by name, so it must stay test-only
if grep -B1 '^pub(crate) mod test_fixtures;' cs-domain/src/entities.rs | grep -q 'cfg(test)'; then
  pass "cs-domain::entities::test_fixtures is test-only"
else
  fail "cs-domain::entities::test_fixtures is test-only"
fi
prod_code_check "no dropped malformed earnings events" 'normalize_earnings_event\(.*\)\.ok\(\)' cs-data-earnings/src

# layers-hold S03: one contract multiplier, reporting maths lives below the CLI, typed maths errors
prod_code_check "one CONTRACT_MULTIPLIER" 'const\s+CONTRACT_MULTIPLIER\b' '!cs-domain/src/lib.rs'
prod_code_check "no inline statistical/financial maths in cs-cli and cs-python" \
  '(?<!\.)\b(per_trade_sharpe|sample_std|sample_variance|annualized_sharpe|compute_win_rate|compute_sharpe|compute_avg_pnl)\s*\(|\.sqrt\(\)|\.pow[if]\(|/\s*\(?\s*\w+\.len\(\)\s+as\s+f64' \
  cs-cli/src cs-python/src
prod_code_check "no hard-coded ReturnBasis::CapitalRequired in matrix command" 'ReturnBasis::CapitalRequired' cs-cli/src/commands/matrix.rs
prod_code_check "no Result<_, String> in cs-portfolio-math" 'Result<.*,\s*String>' cs-portfolio-math/src
prod_code_check "no Result<_, String> in cs-analytics stress_loss" 'Result<.*,\s*String>' cs-analytics/src/stress_loss.rs

# layers-hold S05: no serde placeholders or glob facade, two pinned YEAR_DAYS, thin cs-python
prod_code_check "no _marker placeholder in cs-domain hedging" '\b_marker\b' cs-domain/src/hedging
strip_comments_check "no glob re-exports in cs-domain" 'pub\s+use\s+.*::\*' cs-domain/src/
prod_code_check "pinned YEAR_DAYS definitions" 'const\s+YEAR_DAYS\b' '!cs-domain/src/datetime.rs' '!cs-analytics/src/math_utils.rs'
prod_code_check "no inline earnings path in cs-python" 'trading_project/nasdaq_earnings' cs-python/src
prod_code_check "no direct UseCaseFactory in cs-python" 'UseCaseFactory::create_backtest' cs-python/src
prod_code_check "no inline CostStressSpec::new in cs-python" 'CostStressSpec::new' cs-python/src

# nothing-stale S01: removed dead types and vestigial wrappers stay removed
strip_comments_check "no ClonableCostCalculator in cs-domain" '\bpub\s+trait\s+ClonableCostCalculator\b' cs-domain/src/
strip_comments_check "no IronButterflyConfig in cs-domain"    '\bpub\s+struct\s+IronButterflyConfig\b'    cs-domain/src/
strip_comments_check "no MarketSnapshot alias in cs-strategy" '\bpub\s+type\s+MarketSnapshot\b'  cs-strategy/src/
strip_comments_check "no OptionsStrategy trait in cs-strategy" '\bpub\s+trait\s+OptionsStrategy\b' cs-strategy/src/

helper_files=$(find cs-*/src -type f \( -name '*_helpers.rs' -o -name 'helpers.rs' \) 2>/dev/null || true)
if [ -n "$helper_files" ]; then
  echo "  FAIL [no *helpers*.rs modules]:"
  printf '%s\n' "$helper_files" | sed 's/^/    /'
  overall_fail=1
else
  pass "no *helpers*.rs modules"
fi

# nothing-stale S03: no domain god files
if god_files=$(python3 - 2>&1 <<'PY'
import pathlib, sys
src = pathlib.Path("cs-domain/src")
bad = [f"{src / old} exists again" for old in ("value_objects.rs", "entities/structured_trade.rs") if (src / old).exists()]
for folder, limit in (("hedging", 600), ("value_objects", 600), ("entities/structured_trade", 600), ("entities", 750)):
    if not (src / folder).is_dir():
        bad.append(f"{src / folder}: directory missing")
        continue
    for path in sorted((src / folder).rglob("*.rs")):
        lines = len(path.read_text().splitlines())
        if lines > limit:
            bad.append(f"{path}: {lines} lines (limit {limit})")
print("\n".join(dict.fromkeys(bad)))
sys.exit(1 if bad else 0)
PY
); then
  pass "no domain god files"
else
  echo "  FAIL [no domain god files]:"
  printf '%s\n' "$god_files" | sed 's/^/    /'
  overall_fail=1
fi

for crate in cs-domain cs-analytics cs-portfolio-math cs-pricing cs-strategy cs-position cs-backtest cs-studies; do
  if grep -q "polars" "$crate/Cargo.toml" 2>/dev/null; then
    fail "no polars in $crate/Cargo.toml"
  else
    pass "no polars in $crate/Cargo.toml"
  fi
done

# sizing-and-allocation S05: one checked Decimal conversion, one ledger helper each.
prod_code_check "no Decimal::try_from unwrap_or in cs-backtest portfolio and evaluation" 'Decimal::try_from\(.*\)\.unwrap_or' cs-backtest/src/portfolio cs-backtest/src/evaluation
prod_code_check "one decimal_from_f64 conversion owner in cs-backtest portfolio and evaluation" 'Decimal::try_from\(' '!cs-backtest/src/portfolio/error.rs' cs-backtest/src/portfolio cs-backtest/src/evaluation
PROD_MAX=1 prod_code_check "one can_use_marks definition in cs-backtest" '\b(fn|let)\s+can_use_marks\b' cs-backtest/src
PROD_MAX=1 prod_code_check "one scale_trade_pnl definition in cs-backtest" '\b(fn|let)\s+scale_trade_pnl\b' cs-backtest/src
for retired in cs-backtest/src/investment cs-domain/src/investment cs-investment-math; do
  if [ -e "$retired" ]; then
    fail "retired path $retired has returned"
  fi
done

# ─────────────────────────────────────────────────────────────────────────────
# 4. Warning budget — fail if any crate fails to build or exceeds its baseline
# ─────────────────────────────────────────────────────────────────────────────
section "4. Warning budget"

if ! command -v python3 &>/dev/null; then
  fail "python3 not available for warning budget check"
elif python3 scripts/check_warning_budget.py; then
  : # output already printed by the script
else
  overall_fail=1
fi

# ─────────────────────────────────────────────────────────────────────────────
# 5. Notebook hygiene — zero .ipynb files allowed (use percent-format .py)
# ─────────────────────────────────────────────────────────────────────────────
section "5. Notebook hygiene"

ipynb_files=$(
  { git ls-files '*.ipynb'; git ls-files --others --exclude-standard -- '*.ipynb'; } | sort -u
)
if [ -n "$ipynb_files" ]; then
  echo "  FAIL [.ipynb files banned; convert to # %% .py scripts]:"
  printf '%s\n' "$ipynb_files" | sed 's/^/    /'
  overall_fail=1
else
  pass "no .ipynb files in repository"
fi

# Every Python file git knows about (or is about to) must parse. An empty list fails.
py_files=()
while IFS= read -r file; do
  if [ -f "$file" ]; then py_files+=("$file"); fi
done < <(git ls-files --cached --others --exclude-standard -- 'notebooks/*.py' 'research/*.py')
if [ "${#py_files[@]}" -gt 0 ] && python3 -m py_compile "${py_files[@]}"; then
  pass "notebooks/ and research/ Python compiles (${#py_files[@]} files)"
else
  fail "notebooks/ and research/ Python compiles"
fi

# grep exits 1 for "no match"; 0 (found) and 2 (cannot read) both fail.
env_rc=0
grep -rn --include='*.py' '_load_env_file' notebooks | sed 's/^/    /' || env_rc=${PIPESTATUS[0]}
if [ "$env_rc" -eq 1 ]; then
  pass "no import-time .env loader in notebooks/"
else
  fail "no import-time .env loader in notebooks/"
fi

# ─────────────────────────────────────────────────────────────────────────────
# 6. Backtest engine structure
# ─────────────────────────────────────────────────────────────────────────────
section "6. Backtest engine structure"

# grep exits 1 for "no match"; 0 (found) and 2 (cannot read a path) both fail
absent() {
  local label=$1 pattern=$2 rc=0
  shift 2
  grep -rnE "$pattern" "$@" | sed 's/^/    /' || rc=${PIPESTATUS[0]}
  if [ "$rc" -eq 1 ]; then pass "$label"; else fail "$label"; fi
}
absent "no join_all/try_join_all in engine/batch.rs" '(try_)?join_all' \
  cs-backtest/src/engine/batch.rs
absent "no OptionsDataRepository in the hedging or backtest engine" 'OptionsDataRepository' \
  cs-position/src/hedging/engine.rs cs-backtest/src/engine

god_fail=0
for module in backtest_use_case runner matrix portfolio_execution; do
  dir="cs-backtest/src/engine/$module"
  if [ -e "$dir.rs" ]; then echo "    $dir.rs is back"; god_fail=1; fi
  if [ ! -f "$dir/mod.rs" ]; then echo "    $dir/mod.rs is missing"; god_fail=1; continue; fi
  while IFS= read -r file; do
    lines=$(wc -l < "$file")
    if [ "$lines" -gt 600 ]; then echo "    $file: $((lines)) lines"; god_fail=1; fi
  done < <(find "$dir" -name '*.rs')
done
if [ "$god_fail" -eq 0 ]; then
  pass "no engine god files (<= 600 lines per file)"
else
  fail "no engine god files (<= 600 lines per file)"
fi

# ─────────────────────────────────────────────────────────────────────────────
echo
if [ "$overall_fail" -eq 0 ]; then
  echo "=== All architecture checks passed ==="
else
  echo "=== FAILED: architecture checks did not pass ==="
fi

exit "$overall_fail"
