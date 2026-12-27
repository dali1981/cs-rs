#!/usr/bin/env python3
"""
Dependency direction check for cs-rs workspace.

Uses `cargo metadata` to inspect the actual dependency graph and assert that
no workspace crate depends (directly or transitively) on a crate that is
"above" it in the architecture.

Architecture layer order (lower → higher, dependencies flow downward only):
  cs-domain, cs-analytics (pure foundations)
  → cs-data (shared/demo/file adapters), cs-data-finq, cs-data-ib, cs-data-earnings (per-vendor adapters),
    cs-pricing, cs-strategy (pure strategy axis)
  → cs-position (hedging, settlement, BPR, attribution)
  → cs-backtest (simulation runner), cs-studies (empirical pipelines)
  → cs-app (shared composition root and vendor wiring)
  → cs-cli (CLI entrypoint), cs-python (PyO3 FFI)

Exit code: 0 = all assertions passed, 1 = at least one violation found.
"""

import json
import subprocess
import sys
from collections import defaultdict

# ── Configuration ─────────────────────────────────────────────────────────────

# Hard failures: these paths must never exist.
FORBIDDEN: list[tuple[str, str]] = [
    ("cs-domain",        "cs-analytics"),  # DAL-92: domain must not depend on analytics
    ("cs-domain",        "cs-data"),
    ("cs-domain",        "cs-data-finq"),
    ("cs-domain",        "cs-data-ib"),
    ("cs-domain",        "cs-data-earnings"),
    ("cs-domain",        "cs-pricing"),
    ("cs-domain",        "cs-strategy"),
    ("cs-domain",        "cs-position"),
    ("cs-domain",        "cs-studies"),
    ("cs-domain",        "cs-backtest"),
    ("cs-domain",        "cs-app"),
    ("cs-domain",        "cs-cli"),
    ("cs-domain",        "cs-python"),
    ("cs-analytics",     "cs-data"),
    ("cs-analytics",     "cs-data-finq"),
    ("cs-analytics",     "cs-data-ib"),
    ("cs-analytics",     "cs-data-earnings"),
    ("cs-analytics",     "cs-pricing"),
    ("cs-analytics",     "cs-strategy"),
    ("cs-analytics",     "cs-position"),
    ("cs-analytics",     "cs-studies"),
    ("cs-analytics",     "cs-backtest"),
    ("cs-analytics",     "cs-app"),
    ("cs-analytics",     "cs-cli"),
    ("cs-analytics",     "cs-python"),
    ("cs-data",          "cs-analytics"),
    ("cs-data",          "cs-data-finq"),
    ("cs-data",          "cs-data-ib"),
    ("cs-data",          "cs-data-earnings"),
    ("cs-data",          "cs-pricing"),
    ("cs-data",          "cs-strategy"),
    ("cs-data",          "cs-position"),
    ("cs-data",          "cs-studies"),
    ("cs-data",          "cs-backtest"),
    ("cs-data",          "cs-app"),
    ("cs-data",          "cs-cli"),
    ("cs-data",          "cs-python"),
    ("cs-data-finq",     "cs-analytics"),
    ("cs-data-finq",     "cs-data-ib"),
    ("cs-data-finq",     "cs-data-earnings"),
    ("cs-data-finq",     "cs-pricing"),
    ("cs-data-finq",     "cs-strategy"),
    ("cs-data-finq",     "cs-position"),
    ("cs-data-finq",     "cs-studies"),
    ("cs-data-finq",     "cs-backtest"),
    ("cs-data-finq",     "cs-app"),
    ("cs-data-finq",     "cs-cli"),
    ("cs-data-finq",     "cs-python"),
    ("cs-data-ib",       "cs-analytics"),
    ("cs-data-ib",       "cs-data"),
    ("cs-data-ib",       "cs-data-finq"),
    ("cs-data-ib",       "cs-data-earnings"),
    ("cs-data-ib",       "cs-pricing"),
    ("cs-data-ib",       "cs-strategy"),
    ("cs-data-ib",       "cs-position"),
    ("cs-data-ib",       "cs-studies"),
    ("cs-data-ib",       "cs-backtest"),
    ("cs-data-ib",       "cs-app"),
    ("cs-data-ib",       "cs-cli"),
    ("cs-data-ib",       "cs-python"),
    ("cs-data-earnings", "cs-analytics"),
    ("cs-data-earnings", "cs-data"),
    ("cs-data-earnings", "cs-data-finq"),
    ("cs-data-earnings", "cs-data-ib"),
    ("cs-data-earnings", "cs-pricing"),
    ("cs-data-earnings", "cs-strategy"),
    ("cs-data-earnings", "cs-position"),
    ("cs-data-earnings", "cs-studies"),
    ("cs-data-earnings", "cs-backtest"),
    ("cs-data-earnings", "cs-app"),
    ("cs-data-earnings", "cs-cli"),
    ("cs-data-earnings", "cs-python"),
    ("cs-pricing",       "cs-data"),
    ("cs-pricing",       "cs-data-finq"),
    ("cs-pricing",       "cs-data-ib"),
    ("cs-pricing",       "cs-data-earnings"),
    ("cs-pricing",       "cs-strategy"),
    ("cs-pricing",       "cs-position"),
    ("cs-pricing",       "cs-studies"),
    ("cs-pricing",       "cs-backtest"),
    ("cs-pricing",       "cs-app"),
    ("cs-pricing",       "cs-cli"),
    ("cs-pricing",       "cs-python"),
    ("cs-strategy",      "cs-data"),
    ("cs-strategy",      "cs-data-finq"),
    ("cs-strategy",      "cs-data-ib"),
    ("cs-strategy",      "cs-data-earnings"),
    ("cs-strategy",      "cs-pricing"),
    ("cs-strategy",      "cs-position"),
    ("cs-strategy",      "cs-studies"),
    ("cs-strategy",      "cs-backtest"),
    ("cs-strategy",      "cs-app"),
    ("cs-strategy",      "cs-cli"),
    ("cs-strategy",      "cs-python"),
    ("cs-position",      "cs-data"),
    ("cs-position",      "cs-data-finq"),
    ("cs-position",      "cs-data-ib"),
    ("cs-position",      "cs-data-earnings"),
    ("cs-position",      "cs-strategy"),
    ("cs-position",      "cs-studies"),
    ("cs-position",      "cs-backtest"),
    ("cs-position",      "cs-app"),
    ("cs-position",      "cs-cli"),
    ("cs-position",      "cs-python"),
    ("cs-studies",       "cs-data"),
    ("cs-studies",       "cs-data-finq"),
    ("cs-studies",       "cs-data-ib"),
    ("cs-studies",       "cs-data-earnings"),
    ("cs-studies",       "cs-strategy"),
    ("cs-studies",       "cs-position"),
    ("cs-studies",       "cs-backtest"),
    ("cs-studies",       "cs-app"),
    ("cs-studies",       "cs-cli"),
    ("cs-studies",       "cs-python"),
    ("cs-backtest",      "cs-data"),
    ("cs-backtest",      "cs-data-finq"),
    ("cs-backtest",      "cs-data-ib"),
    ("cs-backtest",      "cs-data-earnings"),
    ("cs-backtest",      "cs-studies"),
    ("cs-backtest",      "cs-app"),
    ("cs-backtest",      "cs-cli"),
    ("cs-backtest",      "cs-python"),
    ("cs-app",           "cs-cli"),
    ("cs-app",           "cs-python"),
    ("cs-cli",           "cs-python"),
    ("cs-python",        "cs-cli"),
]

# Known concerns: log but do not fail (to be resolved in future issues).
KNOWN_CONCERNS: list[tuple[str, str]] = []

# Each vendor library may only be directly depended on by its dedicated adapter crate (R1, R4, ADR-0013).
# Among finq-* crates, only finq-sdk may be depended on directly (R2).
VENDOR_ADAPTER_OWNERS: dict[str, str] = {
    "finq-sdk": "cs-data-finq",
    "ib-data-collector": "cs-data-ib",
    "earnings-rs": "cs-data-earnings",
}
ALLOWED_FINQ_CRATE: str = "finq-sdk"
FINQ_ADAPTER_CRATE: str = "cs-data-finq"
VENDOR_PREFIXES: tuple[str, ...] = ("finq-",)
VENDOR_CRATES: frozenset[str] = frozenset({"earnings-rs", "ib-data-collector"})

# Only the shared composition root may depend directly on per-vendor adapter crates (R4, ADR-0013).
VENDOR_ADAPTER_CRATES: frozenset[str] = frozenset(VENDOR_ADAPTER_OWNERS.values())
WIRING_CRATES: frozenset[str] = frozenset({"cs-app"})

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
    - R1/R4: each vendor library may only be directly depended on (normal, dev,
      build, or optional) by its dedicated adapter crate.
    - R2: `cs-data-finq` may depend on finq only through `finq-sdk`.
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
            if dep_name.startswith("finq-") and dep_name != ALLOWED_FINQ_CRATE:
                if pkg_name == FINQ_ADAPTER_CRATE:
                    violations.append(
                        f"{pkg_name} must depend on finq only through {ALLOWED_FINQ_CRATE}, not {dep_name}{label}"
                    )
                else:
                    violations.append(
                        f"{pkg_name} must not depend directly on vendor crate {dep_name}{label}"
                    )
                continue
            owner = VENDOR_ADAPTER_OWNERS.get(dep_name)
            if pkg_name != owner:
                violations.append(
                    f"{pkg_name} must not depend directly on vendor crate {dep_name}{label} "
                    f"(allowed only in {owner})"
                )
    return violations


def check_vendor_adapter_wiring(metadata: dict) -> list[str]:
    """
    Return violation messages when any workspace crate outside `WIRING_CRATES`
    declares a direct dependency (normal, dev, build, or optional) on a
    per-vendor adapter crate.
    """
    workspace_ids = set(metadata["workspace_members"])
    violations: list[str] = []
    for pkg in metadata["packages"]:
        if pkg["id"] not in workspace_ids:
            continue
        pkg_name = pkg["name"]
        if pkg_name in WIRING_CRATES:
            continue
        for dep in pkg.get("dependencies", []):
            dep_name = dep["name"]
            if dep_name not in VENDOR_ADAPTER_CRATES:
                continue
            label = format_dep_label(dep)
            violations.append(
                f"{pkg_name} must not depend directly on vendor adapter crate {dep_name}{label} "
                f"(allowed only in {', '.join(sorted(WIRING_CRATES))})"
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
        print("  OK   [vendor boundary]: each vendor dep confined to its adapter crate (finq-sdk alone)")
        passes += 1

    wiring_violations = check_vendor_adapter_wiring(metadata)
    for msg in wiring_violations:
        print(f"  FAIL [adapter wiring]: {msg}")
        failures += 1
    if not wiring_violations:
        print("  OK   [adapter wiring]: per-vendor adapter crates confined to cs-app")
        passes += 1

    print(f"\n=== Results: {passes} passed, {failures} failed ===")
    return 0 if failures == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
