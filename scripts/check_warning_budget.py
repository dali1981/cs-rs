#!/usr/bin/env python3
"""Warning budget gate.

Fails when `cargo check` fails for a crate, or when a crate has more compiler
warnings than scripts/warning_baseline.json allows. Warnings are counted from
cargo's JSON messages for that package alone, so a dependency's warnings and
rustc's "N warnings emitted" summary are not counted.

Usage:
    python3 scripts/check_warning_budget.py           # check
    python3 scripts/check_warning_budget.py --update  # rewrite the baseline
"""

import json
import subprocess
import sys
from pathlib import Path

BASELINE = Path(__file__).with_name("warning_baseline.json")


def package_names() -> dict[str, str]:
    """Map cargo package ids to package names for the workspace members."""
    result = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version=1"],
        capture_output=True,
        text=True,
        check=True,
    )
    return {p["id"]: p["name"] for p in json.loads(result.stdout)["packages"]}


def count_warnings(crate: str, names: dict[str, str]) -> int | None:
    """Warnings in `crate` itself, or None when it does not build."""
    result = subprocess.run(
        ["cargo", "check", "-p", crate, "--message-format=json"],
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        sys.stderr.write(result.stderr)
        return None
    count = 0
    for line in result.stdout.splitlines():
        msg = json.loads(line)
        if msg.get("reason") != "compiler-message" or names.get(msg["package_id"]) != crate:
            continue
        diagnostic = msg["message"]
        # The per-crate summary ("3 warnings emitted") is a warning with no span.
        if diagnostic["level"] == "warning" and diagnostic["spans"]:
            count += 1
    return count


def main() -> int:
    update = "--update" in sys.argv[1:]
    baseline = json.loads(BASELINE.read_text())
    crates = [k for k in baseline if not k.startswith("_")]
    try:
        names = package_names()
    except subprocess.CalledProcessError as e:
        sys.stderr.write(e.stderr)
        print("  FAIL workspace: cargo metadata failed")
        return 1

    failed = False
    counts = {}
    for crate in crates:
        count = count_warnings(crate, names)
        if count is None:
            print(f"  FAIL {crate}: cargo check failed")
            failed = True
            continue
        counts[crate] = count
        limit = baseline[crate]
        status = "OK  " if count <= limit else "FAIL"
        print(f"  {status} {crate}: {count} warning(s) (baseline {limit})")
        failed |= count > limit

    if update:
        if len(counts) != len(crates):
            print("not updating: a crate failed to build")
            return 1
        BASELINE.write_text(json.dumps({**baseline, **counts}, indent=2) + "\n")
        print(f"updated {BASELINE}")
        return 0
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
