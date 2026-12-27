#!/usr/bin/env bash
# The checks CONSTRAINTS.md names, by cost. Usage: scripts/check.sh fast|task|full|guard
#   fast  seconds, in the edit loop: dependency direction, public API, cargo check of changed crates
#   task  under 2 minutes, before handing work back: fast + check_arch.sh + tests of changed crates + guard
#   full  CI equivalent: check_arch.sh, whole-workspace tests, formatting
#   guard fail if the diff weakens the bar: new #[ignore]/#[allow], stubs, a raised warning baseline
set -euo pipefail
cd "$(dirname "$0")/.."
export PYO3_PYTHON="${PYO3_PYTHON:-/opt/homebrew/bin/python3.13}" # PyO3 0.22 rejects Python 3.14
BASE="${CHECK_BASE:-refactor/design}"

changed_crates() {
  { git diff --name-only HEAD; git diff --name-only "$BASE"...HEAD; } 2>/dev/null |
    cut -d/ -f1 | grep -E '^cs-(analytics|domain|data|data-finq|data-ib|data-earnings|pricing|strategy|position|studies|backtest|app|cli|python)$' | sort -u || true
}

# cargo fmt --all also walks the sibling ib-data path dependency, whose bin file is missing
fmt_check() { cargo fmt -p cs-analytics -p cs-domain -p cs-data -p cs-data-finq -p cs-data-ib -p cs-data-earnings -p cs-pricing -p cs-strategy -p cs-position -p cs-studies -p cs-backtest -p cs-app -p cs-cli -p cs-python -- --check; }

# the campaign command is behind --features experimental-cli, so the default test run never compiles
# it; its two debug bins do not build, hence --lib --bin cs
experimental_cli_tests() {
  case " $(changed_crates | tr '\n' ' ') " in
    *" cs-cli "*) cargo test -q -p cs-cli --features experimental-cli --lib --bin cs ;;
  esac
}

# cs-domain was brought to zero clippy warnings (task F10); a new one fails the task
clippy_domain() {
  case " $(changed_crates | tr '\n' ' ') " in
    *" cs-domain "*) cargo clippy -q -p cs-domain --offline -- -D warnings ;;
  esac
}

# G4: demo backtest must match fixtures/demo_golden.txt
demo_golden() {
  cargo test -q --no-default-features --features demo -p cs-cli --test demo_smoke
}

fast() {
  fmt_check
  python3 scripts/test_check_dependencies.py
  python3 scripts/check_dependencies.py
  bash scripts/check_public_api.sh
  for c in $(changed_crates); do cargo check -q -p "$c"; done
}

task() {
  fast
  bash scripts/check_arch.sh # dependency direction, public API, vocabulary, warning budget
  for c in $(changed_crates); do
    [ "$c" = cs-python ] || cargo test -q -p "$c" --no-fail-fast
  done
  experimental_cli_tests
  demo_golden
  clippy_domain
  guard
}

full() {
  bash scripts/check_arch.sh
  cargo test --workspace --no-fail-fast
  experimental_cli_tests
  demo_golden
}

guard() {
  local added bad
  added=$({ git diff HEAD; git diff "$BASE"...HEAD; } | grep -E '^\+[^+]' || true)
  bad=$(printf '%s\n' "$added" | grep -nE '#\[ignore|#\[allow\(|todo!\(|unimplemented!\(' || true)
  if [ -n "$bad" ]; then
    echo "guard: the diff adds a suppression or stub (add it to the CONSTRAINTS.md exceptions table first):"
    printf '%s\n' "$bad"
    return 1
  fi
  # a baseline entry whose number went up
  if { git diff HEAD -U0 -- scripts/warning_baseline.json; git diff "$BASE"...HEAD -U0 -- scripts/warning_baseline.json; } |
    python3 -c '
import re, sys
old, new = {}, {}
for l in sys.stdin:
    m = re.match(r"([-+])\s*\"(cs-[a-z-]+)\":\s*(\d+)", l)
    if m: (old if m[1] == "-" else new)[m[2]] = int(m[3])
sys.exit(0 if any(new[k] > old.get(k, 0) for k in new) else 1)'; then
    echo "guard: scripts/warning_baseline.json was raised"
    return 1
  fi
  echo "guard: ok"
}

case "${1:-task}" in
  fast) fast ;; task) task ;; full) full ;; guard) guard ;;
  *) echo "usage: $0 fast|task|full|guard" >&2; exit 2 ;;
esac
