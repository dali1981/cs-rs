#!/usr/bin/env bash
# The checks CONSTRAINTS.md names, by cost. Usage: scripts/check.sh fast|task|full|guard
#   fast  seconds, in the edit loop: dependency direction, public API, cargo check of changed crates
#   task  under 2 minutes, before handing work back: fast + check_arch.sh + tests of changed crates + guard
#   full  CI equivalent: fmt, cargo machete, dep tests, api-purity tests, check_arch.sh, workspace tests + ignored ceiling,
#         experimental-cli tests, demo_smoke, library examples, cs-domain clippy, guard
#   guard fail if the diff weakens the bar: new #[ignore]/#[allow], stubs, a raised warning baseline
set -euo pipefail
cd "$(dirname "$0")/.."

ALL_CRATES=(
  cs-analytics cs-portfolio-math cs-domain cs-data cs-data-finq cs-data-ib cs-data-earnings
  cs-pricing cs-strategy cs-position cs-studies cs-backtest cs-app cs-cli cs-python
)
IGNORED_TEST_CEILING=15
LOCKED_ARGS=()
if [ "${CARGO_LOCKED:-0}" = "1" ]; then
  LOCKED_ARGS=(--locked)
fi

is_python_lt_314() {
  local py="$1"
  [ -x "$py" ] || return 1
  "$py" -c 'import sys; raise SystemExit(0 if sys.version_info < (3, 14) else 1)' >/dev/null 2>&1
}

detect_pyo3_python() {
  if [ -n "${PYO3_PYTHON:-}" ]; then
    if is_python_lt_314 "$PYO3_PYTHON"; then
      printf '%s\n' "$PYO3_PYTHON"
      return 0
    fi
    echo "check.sh: PYO3_PYTHON=$PYO3_PYTHON is missing, not executable, or >= 3.14 (PyO3 0.22 requires < 3.14)" >&2
    return 1
  fi

  local cand resolved
  for cand in python3.13 python3.12 python3.11 python3; do
    if resolved="$(command -v "$cand" 2>/dev/null)" && is_python_lt_314 "$resolved"; then
      printf '%s\n' "$resolved"
      return 0
    fi
  done
  for resolved in /opt/homebrew/bin/python3.13 /opt/homebrew/bin/python3.12 /usr/local/bin/python3.13; do
    if is_python_lt_314 "$resolved"; then
      printf '%s\n' "$resolved"
      return 0
    fi
  done

  echo "check.sh: no Python < 3.14 interpreter found for PYO3_PYTHON (PyO3 0.22 rejects Python >= 3.14); set PYO3_PYTHON explicitly" >&2
  return 1
}

resolve_base() {
  if [ -n "${CHECK_BASE:-}" ]; then
    if git rev-parse --verify "${CHECK_BASE}^{commit}" >/dev/null 2>&1; then
      printf '%s\n' "$CHECK_BASE"
      return 0
    fi
    echo "check.sh: CHECK_BASE='${CHECK_BASE}' does not resolve to a commit" >&2
    return 1
  fi

  local cand
  for cand in origin/main main; do
    if git rev-parse --verify "${cand}^{commit}" >/dev/null 2>&1; then
      printf '%s\n' "$cand"
      return 0
    fi
  done

  echo "check.sh: could not resolve base ref (tried origin/main, main); set CHECK_BASE explicitly" >&2
  return 1
}

PYO3_PYTHON="$(detect_pyo3_python)"
export PYO3_PYTHON
BASE="$(resolve_base)"

changed_crates() {
  local changed
  changed=$(
    {
      git diff --name-only HEAD
      git diff --name-only "$BASE"...HEAD
      git ls-files --others --exclude-standard
    } | sort -u
  )
  if printf '%s\n' "$changed" | grep -Eq '^(Cargo\.toml|Cargo\.lock|fixtures/|configs/)'; then
    printf '%s\n' "${ALL_CRATES[@]}"
    return 0
  fi
  printf '%s\n' "$changed" |
    cut -d/ -f1 |
    grep -E '^cs-(analytics|portfolio-math|domain|data|data-finq|data-ib|data-earnings|pricing|strategy|position|studies|backtest|app|cli|python)$' |
    sort -u || true
}

fmt_check() {
  cargo fmt --all -- --check
}

# R11: no unused dependency; a missing tool fails the gate
machete_check() {
  if ! command -v cargo-machete >/dev/null 2>&1; then
    echo "check.sh: cargo-machete is not installed (cargo install --locked cargo-machete@0.9.1)" >&2
    return 1
  fi
  cargo machete
}

experimental_cli_tests_unconditional() {
  cargo test "${LOCKED_ARGS[@]}" -q -p cs-cli --features experimental-cli
}

experimental_cli_tests() {
  case " $(changed_crates | tr '\n' ' ') " in
    *" cs-cli "*) experimental_cli_tests_unconditional ;;
  esac
}

clippy_domain_unconditional() {
  cargo clippy "${LOCKED_ARGS[@]}" -q -p cs-domain -- -D warnings
}

# cs-domain was brought to zero clippy warnings (task F10); a new one fails the check
clippy_domain() {
  case " $(changed_crates | tr '\n' ' ') " in
    *" cs-domain "*) clippy_domain_unconditional ;;
  esac
}

# G4: demo backtest must match fixtures/demo_golden.txt
demo_golden() {
  cargo test "${LOCKED_ARGS[@]}" -q --no-default-features -p cs-cli --test demo_smoke
}

# S06: the library examples are hermetic, so they are run, not only compiled
library_examples() {
  cargo run "${LOCKED_ARGS[@]}" -q -p cs-pricing --example price_and_greeks >/dev/null
  cargo run "${LOCKED_ARGS[@]}" -q --no-default-features -p cs-app --example run_backtest >/dev/null
  cargo run "${LOCKED_ARGS[@]}" -q --no-default-features -p cs-app --example run_matrix_and_evaluate >/dev/null
  echo "library_examples: ok"
}

library_examples_if_changed() {
  case " $(changed_crates | tr '\n' ' ') " in
    *" cs-pricing "* | *" cs-app "*) library_examples ;;
  esac
}

workspace_tests_with_ignored_ceiling() {
  local log_file status=0 py_status=0
  log_file="$(mktemp)"

  set +e
  cargo test "${LOCKED_ARGS[@]}" --workspace --no-fail-fast 2>&1 | tee "$log_file"
  status=${PIPESTATUS[0]}
  set -e
  if [ "$status" -ne 0 ]; then
    rm -f "$log_file"
    return "$status"
  fi

  set +e
  python3 - "$log_file" "$IGNORED_TEST_CEILING" <<'PY'
import pathlib, re, sys

log_path = pathlib.Path(sys.argv[1])
ceiling = int(sys.argv[2])
pat = re.compile(r"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;")
suites = 0
passed = failed = ignored = 0
for line in log_path.read_text(encoding="utf-8", errors="replace").splitlines():
    m = pat.search(line)
    if m:
        suites += 1
        passed += int(m.group(1))
        failed += int(m.group(2))
        ignored += int(m.group(3))

if suites == 0:
    print("check.sh: failed to parse any 'test result:' lines from cargo test --workspace", file=sys.stderr)
    raise SystemExit(1)

print(f"workspace test totals: {suites} suites, {passed} passed, {failed} failed, {ignored} ignored (ceiling {ceiling})")
if failed > 0:
    raise SystemExit(1)
if ignored > ceiling:
    print(f"check.sh: ignored test count {ignored} exceeds ceiling {ceiling}", file=sys.stderr)
    raise SystemExit(1)
PY
  py_status=$?
  set -e
  rm -f "$log_file"
  return "$py_status"
}

fast() {
  fmt_check
  python3 scripts/test_check_dependencies.py
  python3 scripts/check_dependencies.py
  bash scripts/check_public_api.sh
  for c in $(changed_crates); do cargo check "${LOCKED_ARGS[@]}" -q -p "$c"; done
}

task() {
  fast
  bash scripts/check_arch.sh # dependency direction, public API, vocabulary, warning budget, no .ipynb
  for c in $(changed_crates); do
    [ "$c" = cs-python ] || cargo test "${LOCKED_ARGS[@]}" -q -p "$c" --no-fail-fast
  done
  experimental_cli_tests
  demo_golden
  library_examples_if_changed
  clippy_domain
  guard
}

full() {
  fmt_check
  machete_check
  python3 scripts/test_check_dependencies.py
  cargo test "${LOCKED_ARGS[@]}" --manifest-path tools/api-purity/Cargo.toml
  bash scripts/check_arch.sh
  workspace_tests_with_ignored_ceiling
  experimental_cli_tests_unconditional
  demo_golden
  library_examples
  clippy_domain_unconditional
  guard
}

guard() {
  local pattern='#\[ignore|#!?\[allow\(|todo!\(|unimplemented!\('
  local added bad untracked_bad="" f

  added=$({ git diff HEAD -- '*.rs'; git diff "$BASE"...HEAD -- '*.rs'; } | grep -E '^\+[^+]' || true)
  bad=$(printf '%s\n' "$added" | grep -nE "$pattern" || true)
  if [ -n "$bad" ]; then
    echo "guard: the diff adds a suppression or stub in *.rs (add it to the CONSTRAINTS.md exceptions table first):"
    printf '%s\n' "$bad"
    return 1
  fi

  while IFS= read -r -d '' f; do
    if grep -nE "$pattern" "$f" >/dev/null 2>&1; then
      untracked_bad+="$(grep -nE "$pattern" "$f" | sed "s|^|${f}:|")"$'\n'
    fi
  done < <(git ls-files -z --others --exclude-standard -- '*.rs')
  if [ -n "$untracked_bad" ]; then
    echo "guard: untracked *.rs file contains a suppression or stub (add it to the CONSTRAINTS.md exceptions table first):"
    printf '%s' "$untracked_bad"
    return 1
  fi

  python3 - "$BASE" <<'PY'
import json, pathlib, subprocess, sys

base = sys.argv[1]
rel = "scripts/warning_baseline.json"
current_path = pathlib.Path(rel)
if not current_path.is_file():
    print(f"guard: missing {rel}", file=sys.stderr)
    raise SystemExit(1)

current = json.loads(current_path.read_text(encoding="utf-8"))
cur_crates = {k: v for k, v in current.items() if not k.startswith("_")}

def load_ref(ref: str) -> dict[str, int]:
    res = subprocess.run(["git", "show", f"{ref}:{rel}"], capture_output=True, text=True)
    if res.returncode != 0:
        print(f"guard: failed to read {rel} from {ref}: {res.stderr.strip()}", file=sys.stderr)
        raise SystemExit(1)
    data = json.loads(res.stdout)
    return {k: v for k, v in data.items() if not k.startswith("_")}

meta = subprocess.run(
    ["cargo", "metadata", "--no-deps", "--format-version=1"], capture_output=True, text=True
)
if meta.returncode != 0:
    print(f"guard: cargo metadata failed: {meta.stderr.strip()}", file=sys.stderr)
    raise SystemExit(1)
members = {p["name"] for p in json.loads(meta.stdout)["packages"]}
# the api-purity tool is a workspace of its own, so every member here needs a budget
if set(cur_crates) != members:
    print(
        f"guard: {rel} keys differ from the workspace members: "
        f"missing {sorted(members - set(cur_crates))}, stale {sorted(set(cur_crates) - members)}",
        file=sys.stderr,
    )
    raise SystemExit(1)
for k, val in cur_crates.items():
    if not isinstance(val, int) or isinstance(val, bool):
        print(f"guard: {rel} entry '{k}' is not an integer: {val!r}", file=sys.stderr)
        raise SystemExit(1)

# a new or renamed crate has no earlier budget, so it starts at 0
for ref in (base, "HEAD"):
    old_crates = load_ref(ref)
    for k, val in cur_crates.items():
        prev = old_crates.get(k, 0)
        if val > prev:
            print(f"guard: {rel} raised '{k}' from {prev} (at {ref}) to {val}", file=sys.stderr)
            raise SystemExit(1)
PY
  echo "guard: ok"
}

case "${1:-task}" in
  fast) fast ;; task) task ;; full) full ;; guard) guard ;;
  *) echo "usage: $0 fast|task|full|guard" >&2; exit 2 ;;
esac
