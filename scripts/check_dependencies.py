#!/usr/bin/env python3
"""
Dependency direction check for cs-rs workspace.

Uses `cargo metadata` to inspect the actual dependency graph and assert that
no workspace crate depends (directly or transitively) on a crate that is
"above" it in the architecture.

Architecture layer order (lower → higher, dependencies flow downward only):
  cs-domain, cs-analytics (pure foundations)
  → cs-data, cs-pricing, cs-strategy (pure strategy axis)
  → cs-position (hedging, settlement, BPR, attribution)
  → cs-backtest (simulation runner), cs-studies (empirical pipelines)
  → cs-cli (composition root), cs-python (PyO3 FFI)

Exit code: 0 = all assertions passed, 1 = at least one violation found.
"""

import json
import subprocess
import sys
from collections import defaultdict

# ── Configuration ─────────────────────────────────────────────────────────────

# Hard failures: these paths must never exist.
FORBIDDEN: list[tuple[str, str]] = [
    ("cs-domain",    "cs-analytics"),  # DAL-92: domain must not depend on analytics
    ("cs-domain",    "cs-data"),
    ("cs-domain",    "cs-pricing"),
    ("cs-domain",    "cs-strategy"),
    ("cs-domain",    "cs-position"),
    ("cs-domain",    "cs-studies"),
    ("cs-domain",    "cs-backtest"),
    ("cs-domain",    "cs-cli"),
    ("cs-domain",    "cs-python"),
    ("cs-analytics", "cs-data"),
    ("cs-analytics", "cs-pricing"),
    ("cs-analytics", "cs-strategy"),
    ("cs-analytics", "cs-position"),
    ("cs-analytics", "cs-studies"),
    ("cs-analytics", "cs-backtest"),
    ("cs-analytics", "cs-cli"),
    ("cs-analytics", "cs-python"),
    ("cs-data",      "cs-analytics"),
    ("cs-data",      "cs-pricing"),
    ("cs-data",      "cs-strategy"),
    ("cs-data",      "cs-position"),
    ("cs-data",      "cs-studies"),
    ("cs-data",      "cs-backtest"),
    ("cs-data",      "cs-cli"),
    ("cs-data",      "cs-python"),
    ("cs-pricing",   "cs-data"),
    ("cs-pricing",   "cs-strategy"),
    ("cs-pricing",   "cs-position"),
    ("cs-pricing",   "cs-studies"),
    ("cs-pricing",   "cs-backtest"),
    ("cs-pricing",   "cs-cli"),
    ("cs-pricing",   "cs-python"),
    ("cs-strategy",  "cs-data"),
    ("cs-strategy",  "cs-pricing"),
    ("cs-strategy",  "cs-position"),
    ("cs-strategy",  "cs-studies"),
    ("cs-strategy",  "cs-backtest"),
    ("cs-strategy",  "cs-cli"),
    ("cs-strategy",  "cs-python"),
    ("cs-position",  "cs-data"),
    ("cs-position",  "cs-strategy"),
    ("cs-position",  "cs-studies"),
    ("cs-position",  "cs-backtest"),
    ("cs-position",  "cs-cli"),
    ("cs-position",  "cs-python"),
    ("cs-studies",   "cs-data"),
    ("cs-studies",   "cs-strategy"),
    ("cs-studies",   "cs-position"),
    ("cs-studies",   "cs-backtest"),
    ("cs-studies",   "cs-cli"),
    ("cs-studies",   "cs-python"),
    ("cs-backtest",  "cs-data"),
    ("cs-backtest",  "cs-studies"),
    ("cs-backtest",  "cs-cli"),
    ("cs-backtest",  "cs-python"),
    ("cs-python",    "cs-cli"),
]

# Known concerns: log but do not fail (to be resolved in future issues).
KNOWN_CONCERNS: list[tuple[str, str]] = []

# Vendor libraries that may only be directly depended on by adapter crates (R1, ADR-0013).
# Among finq-* crates, only finq-sdk may be depended on directly (R2).
ADAPTER_CRATES: frozenset[str] = frozenset({"cs-data"})
ALLOWED_FINQ_CRATE: str = "finq-sdk"
VENDOR_PREFIXES: tuple[str, ...] = ("finq-",)
VENDOR_CRATES: frozenset[str] = frozenset({"earnings-rs", "ib-data-collector"})

# ── Helpers ───────────────────────────────────────────────────────────────────

def cargo_metadata() -> dict:
    result = subprocess.run(
        ["cargo", "metadata", "--format-version=1"],
        capture_output=True, text=True, check=True
    )
    return json.loads(result.stdout)


def build_dep_graph(metadata: dict) -> dict[str, set[str]]:
    """
    Returns a mapping: package_id → {set of direct dependency package_ids}.
    """
    resolve = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    graph: dict[str, set[str]] = defaultdict(set)
    for node_id, node in resolve.items():
        for dep in node["deps"]:
            graph[node_id].add(dep["pkg"])
    return graph


def name_to_id(metadata: dict) -> dict[str, str]:
    """Returns workspace package name → package id."""
    return {
        p["name"]: p["id"]
        for p in metadata["packages"]
        if p["id"] in metadata["workspace_members"]
    }


def transitive_deps(start_id: str, graph: dict[str, set[str]]) -> set[str]:
    """BFS to collect all transitive dependency ids from start_id."""
    visited: set[str] = set()
    queue = [start_id]
    while queue:
        current = queue.pop()
        for dep in graph.get(current, set()):
            if dep not in visited:
                visited.add(dep)
                queue.append(dep)
    return visited


def is_vendor_crate(name: str) -> bool:
    """Return True if `name` is a vendor crate restricted to adapter crates."""
    return name in VENDOR_CRATES or any(name.startswith(p) for p in VENDOR_PREFIXES)


def format_dep_label(dep: dict) -> str:
    parts: list[str] = []
    kind = dep.get("kind")
    if kind:
        parts.append(kind)
    if dep.get("optional"):
        parts.append("optional")
    return f" ({', '.join(parts)})" if parts else ""


def check_vendor_dependencies(metadata: dict) -> list[str]:
    """
    Return violation messages for:
    - R1: any non-adapter workspace crate with a direct dependency (normal, dev,
      build, or optional) on a vendor crate.
    - R2: any adapter workspace crate with a direct dependency on a finq-* crate
      other than finq-sdk.
    """
    workspace_ids = set(metadata["workspace_members"])
    violations: list[str] = []
    for pkg in metadata["packages"]:
        if pkg["id"] not in workspace_ids:
            continue
        pkg_name = pkg["name"]
        for dep in pkg.get("dependencies", []):
            dep_name = dep["name"]
            if not is_vendor_crate(dep_name):
                continue
            label = format_dep_label(dep)
            if pkg_name not in ADAPTER_CRATES:
                violations.append(
                    f"{pkg_name} must not depend directly on vendor crate {dep_name}{label}"
                )
            elif dep_name.startswith("finq-") and dep_name != ALLOWED_FINQ_CRATE:
                violations.append(
                    f"{pkg_name} must depend on finq only through {ALLOWED_FINQ_CRATE}, not {dep_name}{label}"
                )
    return violations


# ── Main ──────────────────────────────────────────────────────────────────────

def main() -> int:
    print("=== Dependency direction check ===\n")

    try:
        metadata = cargo_metadata()
    except subprocess.CalledProcessError as e:
        print(f"ERROR: cargo metadata failed:\n{e.stderr}")
        return 1

    n2id = name_to_id(metadata)
    graph = build_dep_graph(metadata)

    # Only check workspace packages that exist.
    workspace_names = set(n2id.keys())

    failures = 0
    passes = 0

    for (source_name, forbidden_name) in FORBIDDEN:
        if source_name not in workspace_names or forbidden_name not in workspace_names:
            print(f"  SKIP [{source_name} → {forbidden_name}]: one or both not in workspace")
            continue

        source_id = n2id[source_name]
        forbidden_id = n2id[forbidden_name]
        all_deps = transitive_deps(source_id, graph)

        if forbidden_id in all_deps:
            print(f"  FAIL [{source_name} must not depend on {forbidden_name}]: "
                  f"dependency path exists")
            failures += 1
        else:
            print(f"  OK   [{source_name} → {forbidden_name}]: no path found")
            passes += 1

    for (source_name, concern_name) in KNOWN_CONCERNS:
        if source_name not in workspace_names or concern_name not in workspace_names:
            continue
        source_id = n2id[source_name]
        concern_id = n2id[concern_name]
        all_deps = transitive_deps(source_id, graph)
        status = "present" if concern_id in all_deps else "absent"
        print(f"  NOTE [known concern: {source_name} → {concern_name}]: {status}")

    vendor_violations = check_vendor_dependencies(metadata)
    for msg in vendor_violations:
        print(f"  FAIL [vendor boundary]: {msg}")
        failures += 1
    if not vendor_violations:
        print("  OK   [vendor boundary]: vendor deps confined to adapter crates and finq-sdk alone")
        passes += 1

    print(f"\n=== Results: {passes} passed, {failures} failed ===")
    return 0 if failures == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
