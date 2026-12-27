#!/usr/bin/env bash
# Architecture fitness checks — run locally before pushing.
#
# Runs all architectural invariant checks:
#   1. Dependency direction (cargo metadata — structural, not grep)
#   2. Public API purity (no infra types in domain public signatures)
#   3. Vocabulary protection (deprecated aliases have not reappeared)
#   4. Warning budget (current counts must not exceed baseline)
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
vocab_check "no investment:: in cs-strategy"               "investment::"                cs-strategy/src/
vocab_check "no root pub use investment in cs-domain"       "pub use.*investment"         cs-domain/src/lib.rs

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

for entry in cs-domain/src/*; do
  base="$(basename "$entry")"
  if [ "$base" = "investment" ] || [ "$base" = "lib.rs" ]; then
    continue
  fi
  strip_comments_check "no investment import in $entry" '(use\b.*\binvestment\b|\binvestment::)' "$entry"
done

for entry in cs-analytics/src/*; do
  base="$(basename "$entry")"
  if [ "$base" = "investment" ] || [ "$base" = "lib.rs" ]; then
    continue
  fi
  strip_comments_check "no investment import in $entry" '(use\b.*\binvestment\b|\binvestment::)' "$entry"
done

investment_layer_check() {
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

investment_layer_check "investment::common acyclic"      "pure_signal\|risk_target\|allocation" cs-domain/src/investment/common.rs
investment_layer_check "investment::pure_signal acyclic" "risk_target\|allocation"              cs-domain/src/investment/pure_signal.rs
investment_layer_check "investment::risk_target acyclic" "allocation"                           cs-domain/src/investment/risk_target.rs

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

helper_files=$(find cs-*/src -type f \( -name '*_helpers.rs' -o -name 'helpers.rs' \) 2>/dev/null || true)
if [ -n "$helper_files" ]; then
  echo "  FAIL [no *helpers*.rs modules]:"
  printf '%s\n' "$helper_files" | sed 's/^/    /'
  overall_fail=1
else
  pass "no *helpers*.rs modules"
fi

for crate in cs-domain cs-analytics cs-pricing cs-strategy cs-position cs-backtest cs-studies; do
  if grep -q "polars" "$crate/Cargo.toml" 2>/dev/null; then
    fail "no polars in $crate/Cargo.toml"
  else
    pass "no polars in $crate/Cargo.toml"
  fi
done

# ─────────────────────────────────────────────────────────────────────────────
# 4. Warning budget — fail if any crate exceeds its baseline
# ─────────────────────────────────────────────────────────────────────────────
section "4. Warning budget"

BASELINE_FILE="scripts/warning_baseline.json"
if ! command -v python3 &>/dev/null; then
  echo "  SKIP: python3 not available for warning budget check"
else
  python3 - "$BASELINE_FILE" <<'EOF'
import json, subprocess, sys, re

baseline_file = sys.argv[1]
with open(baseline_file) as f:
    baseline = json.load(f)

crates = {k: v for k, v in baseline.items() if not k.startswith("_")}
budget_fail = 0

for crate, limit in crates.items():
    result = subprocess.run(
        ["cargo", "check", f"-p{crate}"],
        capture_output=True, text=True
    )
    output = result.stdout + result.stderr
    count = sum(1 for line in output.splitlines() if line.strip().startswith("warning:"))
    status = "OK  " if count <= limit else "FAIL"
    print(f"  {status} {crate}: {count} warning(s) (baseline {limit})")
    if count > limit:
        budget_fail = 1

sys.exit(budget_fail)
EOF
  if [ $? -ne 0 ]; then overall_fail=1; fi
fi

# ─────────────────────────────────────────────────────────────────────────────
echo
if [ "$overall_fail" -eq 0 ]; then
  echo "=== All architecture checks passed ==="
else
  echo "=== FAILED: architecture checks did not pass ==="
fi

exit "$overall_fail"
