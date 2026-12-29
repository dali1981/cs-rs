#!/usr/bin/env python3
"""
Dependency direction and structural external-dependency check for cs-rs.

Uses `cargo metadata` to inspect the actual workspace dependency graph and enforce:
  1. Explicit 15-crate internal allow-list (direct AND transitive internal edges,
     failing closed on any unlisted workspace member or stale allow-list entry — zero SKIP).
  2. Structural external bans (`clap` allowed only in `cs-cli`; `polars` forbidden
     in pure/adapter/FFI crates and normal/build deps of `cs-app`).
  3. ADR-0013 per-vendor ownership (`finq-sdk` → `cs-data-finq`,
     `ib-data-collector` → `cs-data-ib`, `earnings-rs` → `cs-data-earnings`;
     no non-SDK `finq-*` direct dependencies).
  4. `cs-app`-only direct wiring of per-vendor adapter crates.

Exit code: 0 = all assertions passed, 1 = at least one violation found.
"""

import json
import subprocess
import sys
from collections import defaultdict

# ── Configuration ─────────────────────────────────────────────────────────────

# Explicit direct internal dependency allow-list for the 15 workspace crates.
# Transitive allowed edges are derived automatically as the closure of this map.
ALLOWED_INTERNAL_DEPS: dict[str, frozenset[str]] = {
    "cs-domain": frozenset(),
    "cs-analytics": frozenset(),
    "cs-investment-math": frozenset(),
    "cs-data": frozenset({"cs-domain"}),
    "cs-data-finq": frozenset({"cs-domain", "cs-data"}),
    "cs-data-ib": frozenset({"cs-domain"}),
    "cs-data-earnings": frozenset({"cs-domain"}),
    "cs-pricing": frozenset({"cs-domain", "cs-analytics"}),
    "cs-strategy": frozenset({"cs-domain", "cs-analytics"}),
    "cs-position": frozenset({"cs-domain", "cs-analytics", "cs-pricing"}),
    "cs-studies": frozenset({"cs-domain", "cs-analytics", "cs-pricing"}),
    "cs-backtest": frozenset(
        {
            "cs-domain",
            "cs-analytics",
            "cs-investment-math",
            "cs-pricing",
            "cs-strategy",
            "cs-position",
        }
    ),
    "cs-app": frozenset(
        {
            "cs-domain",
            "cs-backtest",
            "cs-studies",
            "cs-strategy",
            "cs-data",
            "cs-data-finq",
            "cs-data-ib",
            "cs-data-earnings",
        }
    ),
    "cs-cli": frozenset(
        {
            "cs-analytics",
            "cs-domain",
            "cs-pricing",
            "cs-strategy",
            "cs-position",
            "cs-studies",
            "cs-backtest",
            "cs-app",
        }
    ),
    "cs-python": frozenset(
        {"cs-analytics", "cs-investment-math", "cs-domain", "cs-backtest", "cs-app"}
    ),
}

# Structural external dependency bans checked on direct manifest dependencies
# (so transitive vendor dependencies like ib-data-collector->clap or
# earnings-rs->polars do not trigger false positives).
# Each entry maps banned package prefix/name rule -> allowed crates (or
# dev-only crates).
FORBIDDEN_EXTERNAL_DEPS: dict[str, dict[str, object]] = {
    "clap": {
        "match": lambda name: name == "clap" or name.startswith("clap_"),
        "allowed": frozenset({"cs-cli"}),
        "dev_only": frozenset(),
    },
    "polars": {
        "match": lambda name: name == "polars" or name.startswith("polars-"),
        "allowed": frozenset({"cs-data", "cs-data-finq"}),
        "dev_only": frozenset({"cs-app"}),
    },
}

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
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(result.stdout)


def build_dep_graph(metadata: dict) -> dict[str, set[str]]:
    """Return mapping: package_id -> {set of direct dependency package_ids}."""
    resolve = {n["id"]: n for n in metadata.get("resolve", {}).get("nodes", [])}
    graph: dict[str, set[str]] = defaultdict(set)
    for node_id, node in resolve.items():
        for dep in node.get("deps", []):
            graph[node_id].add(dep["pkg"])
    return graph


def name_to_id(metadata: dict) -> dict[str, str]:
    """Return workspace package name -> package id."""
    workspace_ids = set(metadata["workspace_members"])
    return {
        p["name"]: p["id"]
        for p in metadata["packages"]
        if p["id"] in workspace_ids
    }


def transitive_deps(start_id: str, graph: dict[str, set[str]]) -> set[str]:
    """BFS collecting all transitive dependency ids from start_id."""
    visited: set[str] = set()
    queue = [start_id]
    while queue:
        current = queue.pop()
        for dep in graph.get(current, set()):
            if dep not in visited:
                visited.add(dep)
                queue.append(dep)
    return visited


def allowed_transitive_deps(
    crate: str, allowed: dict[str, frozenset[str]]
) -> set[str]:
    """Compute transitive closure of allowed internal deps for `crate`."""
    visited: set[str] = set()
    stack = list(allowed.get(crate, ()))
    while stack:
        current = stack.pop()
        if current in visited:
            continue
        visited.add(current)
        stack.extend(allowed.get(current, ()))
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


# ── Checks ────────────────────────────────────────────────────────────────────


def check_internal_dependencies(
    metadata: dict,
    allowed: dict[str, frozenset[str]] = ALLOWED_INTERNAL_DEPS,
) -> list[str]:
    """
    Fail closed on:
    - unlisted workspace crates missing from `allowed`
    - stale `allowed` entries absent from the workspace (zero SKIP)
    - disallowed direct internal deps (normal, dev, build, or optional)
    - disallowed transitive internal deps in `resolve.nodes`
    """
    n2id = name_to_id(metadata)
    id2name = {pkg_id: name for name, pkg_id in n2id.items()}
    workspace_names = set(n2id.keys())
    allowed_names = set(allowed.keys())
    violations: list[str] = []

    for unlisted in sorted(workspace_names - allowed_names):
        violations.append(
            f"unlisted workspace crate '{unlisted}' is missing from ALLOWED_INTERNAL_DEPS"
        )
    for stale in sorted(allowed_names - workspace_names):
        violations.append(
            f"stale ALLOWED_INTERNAL_DEPS entry '{stale}' is not a workspace member"
        )

    workspace_ids = set(n2id.values())
    for pkg in metadata["packages"]:
        if pkg["id"] not in workspace_ids:
            continue
        pkg_name = pkg["name"]
        if pkg_name not in allowed:
            continue
        direct_allowed = allowed[pkg_name]
        for dep in pkg.get("dependencies", []):
            dep_name = dep["name"]
            if dep_name not in workspace_names:
                continue
            if dep_name not in direct_allowed:
                label = format_dep_label(dep)
                violations.append(
                    f"{pkg_name} has disallowed direct internal dep {dep_name}{label}"
                )

    graph = build_dep_graph(metadata)
    for pkg_name in sorted(workspace_names & allowed_names):
        pkg_id = n2id[pkg_name]
        trans_allowed = allowed_transitive_deps(pkg_name, allowed)
        for dep_id in sorted(transitive_deps(pkg_id, graph)):
            if dep_id not in id2name:
                continue
            dep_name = id2name[dep_id]
            if dep_name not in trans_allowed:
                violations.append(
                    f"{pkg_name} has disallowed transitive internal dep {dep_name}"
                )

    return violations


def check_external_dependencies(metadata: dict) -> list[str]:
    """
    Enforce structural bans on direct external dependencies (`clap`, `polars`)
    across workspace crates (normal, dev, build, and optional).
    """
    workspace_ids = set(metadata["workspace_members"])
    violations: list[str] = []
    for pkg in metadata["packages"]:
        if pkg["id"] not in workspace_ids:
            continue
        pkg_name = pkg["name"]
        for dep in pkg.get("dependencies", []):
            dep_name = dep["name"]
            dep_kind = dep.get("kind")
            for ban_name, rule in FORBIDDEN_EXTERNAL_DEPS.items():
                matcher = rule["match"]
                if not matcher(dep_name):  # type: ignore[operator]
                    continue
                allowed_crates: frozenset[str] = rule["allowed"]  # type: ignore[assignment]
                dev_only_crates: frozenset[str] = rule["dev_only"]  # type: ignore[assignment]
                if pkg_name in allowed_crates:
                    continue
                if pkg_name in dev_only_crates and dep_kind == "dev":
                    continue
                label = format_dep_label(dep)
                if pkg_name in dev_only_crates:
                    violations.append(
                        f"{pkg_name} must depend on {ban_name} only in [dev-dependencies], "
                        f"not {dep_name}{label}"
                    )
                else:
                    violations.append(
                        f"{pkg_name} must not depend directly on forbidden external crate "
                        f"{dep_name}{label} (rule: {ban_name})"
                    )
    return violations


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

    failures = 0
    passes = 0

    internal_violations = check_internal_dependencies(metadata)
    for msg in internal_violations:
        print(f"  FAIL [internal allow-list]: {msg}")
        failures += 1
    if not internal_violations:
        print(
            f"  OK   [internal allow-list]: all {len(ALLOWED_INTERNAL_DEPS)} workspace crates "
            "match direct and transitive allow-list (zero SKIP)"
        )
        passes += 1

    external_violations = check_external_dependencies(metadata)
    for msg in external_violations:
        print(f"  FAIL [external bans]: {msg}")
        failures += 1
    if not external_violations:
        print("  OK   [external bans]: clap confined to cs-cli; polars confined to allowed crates")
        passes += 1

    vendor_violations = check_vendor_dependencies(metadata)
    for msg in vendor_violations:
        print(f"  FAIL [vendor boundary]: {msg}")
        failures += 1
    if not vendor_violations:
        print(
            "  OK   [vendor boundary]: each vendor dep confined to its adapter crate (finq-sdk alone)"
        )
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
