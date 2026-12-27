#!/usr/bin/env python3
"""Unit tests for scripts/check_dependencies.py."""

import unittest

import check_dependencies


def fake_metadata(
    packages: list[dict],
    workspace_members: list[str],
    resolve_nodes: list[dict] | None = None,
) -> dict:
    return {
        "packages": packages,
        "workspace_members": workspace_members,
        "resolve": {"nodes": resolve_nodes or []},
    }


def fake_package(pkg_id: str, name: str, dependencies: list[dict]) -> dict:
    return {
        "id": pkg_id,
        "name": name,
        "dependencies": dependencies,
    }


def fake_dep(name: str, *, kind: str | None = None, optional: bool = False) -> dict:
    return {
        "name": name,
        "kind": kind,
        "optional": optional,
    }


def fake_node(pkg_id: str, dep_ids: list[str]) -> dict:
    return {
        "id": pkg_id,
        "deps": [{"pkg": dep_id} for dep_id in dep_ids],
    }


def clean_14_crate_metadata() -> dict:
    packages = []
    members = []
    nodes = []
    for name, deps in check_dependencies.ALLOWED_INTERNAL_DEPS.items():
        pkg_id = f"{name}-id"
        members.append(pkg_id)
        packages.append(
            fake_package(pkg_id, name, [fake_dep(d) for d in sorted(deps)])
        )
        nodes.append(fake_node(pkg_id, [f"{d}-id" for d in sorted(deps)]))
    return fake_metadata(packages=packages, workspace_members=members, resolve_nodes=nodes)


class CheckInternalDependenciesTests(unittest.TestCase):
    def test_clean_14_crate_workspace_passes(self) -> None:
        metadata = clean_14_crate_metadata()
        self.assertEqual(check_dependencies.check_internal_dependencies(metadata), [])

    def test_unlisted_workspace_crate_fails_closed(self) -> None:
        metadata = clean_14_crate_metadata()
        metadata["packages"].append(fake_package("cs-mystery-id", "cs-mystery", []))
        metadata["workspace_members"].append("cs-mystery-id")
        violations = check_dependencies.check_internal_dependencies(metadata)
        self.assertTrue(
            any("unlisted workspace crate 'cs-mystery'" in v for v in violations),
            violations,
        )

    def test_stale_allow_list_entry_fails_closed(self) -> None:
        metadata = clean_14_crate_metadata()
        metadata["packages"] = [
            p for p in metadata["packages"] if p["name"] != "cs-studies"
        ]
        metadata["workspace_members"] = [
            m for m in metadata["workspace_members"] if m != "cs-studies-id"
        ]
        metadata["resolve"]["nodes"] = [
            n for n in metadata["resolve"]["nodes"] if n["id"] != "cs-studies-id"
        ]
        violations = check_dependencies.check_internal_dependencies(metadata)
        self.assertTrue(
            any("stale ALLOWED_INTERNAL_DEPS entry 'cs-studies'" in v for v in violations),
            violations,
        )

    def test_disallowed_direct_internal_dep_fails_all_kinds(self) -> None:
        metadata = clean_14_crate_metadata()
        for pkg in metadata["packages"]:
            if pkg["name"] == "cs-domain":
                pkg["dependencies"].extend(
                    [
                        fake_dep("cs-analytics"),
                        fake_dep("cs-cli", kind="dev"),
                        fake_dep("cs-data", optional=True),
                        fake_dep("cs-pricing", kind="build"),
                    ]
                )
        violations = check_dependencies.check_internal_dependencies(metadata)
        joined = "\n".join(violations)
        self.assertEqual(len(violations), 4, violations)
        self.assertIn("cs-analytics", joined)
        self.assertIn("cs-cli (dev)", joined)
        self.assertIn("cs-data (optional)", joined)
        self.assertIn("cs-pricing (build)", joined)

    def test_disallowed_transitive_internal_dep_fails(self) -> None:
        metadata = clean_14_crate_metadata()
        # Inject a transitive path cs-domain -> external-bridge -> cs-cli in resolve graph.
        metadata["packages"].append(
            fake_package("ext-bridge-id", "ext-bridge", [fake_dep("cs-cli")])
        )
        for node in metadata["resolve"]["nodes"]:
            if node["id"] == "cs-domain-id":
                node["deps"].append({"pkg": "ext-bridge-id"})
        metadata["resolve"]["nodes"].append(fake_node("ext-bridge-id", ["cs-cli-id"]))
        violations = check_dependencies.check_internal_dependencies(metadata)
        self.assertTrue(
            any(
                "cs-domain has disallowed transitive internal dep cs-cli" in v
                for v in violations
            ),
            violations,
        )


class CheckExternalDependenciesTests(unittest.TestCase):
    def test_clap_allowed_only_in_cs_cli(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package("cs-cli-id", "cs-cli", [fake_dep("clap"), fake_dep("clap_derive")]),
                fake_package("cs-domain-id", "cs-domain", [fake_dep("clap")]),
                fake_package("cs-app-id", "cs-app", [fake_dep("clap_derive", kind="dev")]),
                fake_package("cs-data-id", "cs-data", [fake_dep("clap", optional=True)]),
            ],
            workspace_members=["cs-cli-id", "cs-domain-id", "cs-app-id", "cs-data-id"],
        )
        violations = check_dependencies.check_external_dependencies(metadata)
        self.assertEqual(len(violations), 3, violations)
        joined = "\n".join(violations)
        self.assertNotIn("cs-cli must not", joined)
        self.assertIn("cs-domain", joined)
        self.assertIn("cs-app", joined)
        self.assertIn("cs-data", joined)

    def test_polars_forbidden_in_pure_adapter_and_python_crates(self) -> None:
        forbidden = [
            "cs-domain",
            "cs-analytics",
            "cs-pricing",
            "cs-strategy",
            "cs-position",
            "cs-studies",
            "cs-backtest",
            "cs-data-ib",
            "cs-data-earnings",
            "cs-python",
        ]
        packages = [
            fake_package(f"{name}-id", name, [fake_dep("polars")]) for name in forbidden
        ]
        members = [f"{name}-id" for name in forbidden]
        violations = check_dependencies.check_external_dependencies(
            fake_metadata(packages=packages, workspace_members=members)
        )
        self.assertEqual(len(violations), len(forbidden), violations)
        for name in forbidden:
            self.assertTrue(any(v.startswith(f"{name} ") for v in violations), violations)

    def test_polars_allowed_in_data_finq_cli_and_cs_app_dev_only(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package("cs-data-id", "cs-data", [fake_dep("polars")]),
                fake_package("cs-data-finq-id", "cs-data-finq", [fake_dep("polars-core")]),
                fake_package("cs-cli-id", "cs-cli", [fake_dep("polars")]),
                fake_package("cs-app-id", "cs-app", [fake_dep("polars", kind="dev")]),
            ],
            workspace_members=["cs-data-id", "cs-data-finq-id", "cs-cli-id", "cs-app-id"],
        )
        self.assertEqual(check_dependencies.check_external_dependencies(metadata), [])

        # Normal and build deps on polars in cs-app must fail.
        bad_app = fake_metadata(
            packages=[
                fake_package(
                    "cs-app-id",
                    "cs-app",
                    [fake_dep("polars"), fake_dep("polars-lazy", kind="build")],
                ),
            ],
            workspace_members=["cs-app-id"],
        )
        violations = check_dependencies.check_external_dependencies(bad_app)
        self.assertEqual(len(violations), 2, violations)
        joined = "\n".join(violations)
        self.assertIn("[dev-dependencies]", joined)
        self.assertIn("polars-lazy (build)", joined)


class CheckVendorDependenciesTests(unittest.TestCase):
    def test_clean_workspace_has_no_violations(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package("cs-domain-id", "cs-domain", [fake_dep("serde")]),
                fake_package("cs-cli-id", "cs-cli", [fake_dep("cs-domain")]),
            ],
            workspace_members=["cs-domain-id", "cs-cli-id"],
        )
        self.assertEqual(check_dependencies.check_vendor_dependencies(metadata), [])

    def test_inner_crate_vendor_dependencies_fail(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package(
                    "cs-domain-id",
                    "cs-domain",
                    [
                        fake_dep("finq-core"),
                        fake_dep("earnings-rs"),
                        fake_dep("ib-data-collector"),
                    ],
                ),
            ],
            workspace_members=["cs-domain-id"],
        )
        violations = check_dependencies.check_vendor_dependencies(metadata)
        self.assertEqual(len(violations), 3)
        joined = "\n".join(violations)
        self.assertIn("cs-domain", joined)
        self.assertIn("finq-core", joined)
        self.assertIn("earnings-rs", joined)
        self.assertIn("ib-data-collector", joined)

    def test_each_vendor_library_is_allowed_only_in_its_own_adapter_crate(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package("cs-data-finq-id", "cs-data-finq", [fake_dep("finq-sdk")]),
                fake_package("cs-data-ib-id", "cs-data-ib", [fake_dep("ib-data-collector")]),
                fake_package("cs-data-earnings-id", "cs-data-earnings", [fake_dep("earnings-rs")]),
            ],
            workspace_members=["cs-data-finq-id", "cs-data-ib-id", "cs-data-earnings-id"],
        )
        self.assertEqual(check_dependencies.check_vendor_dependencies(metadata), [])

    def test_cs_data_and_cross_vendor_dependencies_fail(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package(
                    "cs-data-id",
                    "cs-data",
                    [
                        fake_dep("finq-sdk"),
                        fake_dep("earnings-rs"),
                        fake_dep("ib-data-collector"),
                    ],
                ),
                fake_package(
                    "cs-data-finq-id",
                    "cs-data-finq",
                    [fake_dep("ib-data-collector")],
                ),
                fake_package(
                    "cs-data-ib-id",
                    "cs-data-ib",
                    [fake_dep("finq-sdk")],
                ),
                fake_package(
                    "cs-data-earnings-id",
                    "cs-data-earnings",
                    [fake_dep("finq-sdk")],
                ),
            ],
            workspace_members=[
                "cs-data-id",
                "cs-data-finq-id",
                "cs-data-ib-id",
                "cs-data-earnings-id",
            ],
        )
        violations = check_dependencies.check_vendor_dependencies(metadata)
        self.assertEqual(len(violations), 6)
        joined = "\n".join(violations)
        self.assertIn("cs-data", joined)
        self.assertIn("cs-data-finq", joined)
        self.assertIn("cs-data-ib", joined)
        self.assertIn("cs-data-earnings", joined)

    def test_adapter_crate_non_sdk_finq_dependencies_fail(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package(
                    "cs-data-finq-id",
                    "cs-data-finq",
                    [
                        fake_dep("finq-core"),
                        fake_dep("finq-flatfiles", optional=True),
                        fake_dep("finq-rest", kind="dev"),
                        fake_dep("finq-websocket", kind="build"),
                    ],
                ),
            ],
            workspace_members=["cs-data-finq-id"],
        )
        violations = check_dependencies.check_vendor_dependencies(metadata)
        self.assertEqual(len(violations), 4)
        joined = "\n".join(violations)
        for dep in ("finq-core", "finq-flatfiles", "finq-rest", "finq-websocket"):
            self.assertIn(dep, joined)
        self.assertIn("cs-data-finq", joined)
        self.assertIn("finq-sdk", joined)
        self.assertIn("optional", joined)
        self.assertIn("dev", joined)
        self.assertIn("build", joined)

    def test_dev_and_optional_vendor_dependencies_fail(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package(
                    "cs-backtest-id",
                    "cs-backtest",
                    [
                        fake_dep("finq-sdk", kind="dev"),
                        fake_dep("earnings-rs", optional=True),
                        fake_dep("ib-data-collector", kind="build", optional=True),
                    ],
                ),
            ],
            workspace_members=["cs-backtest-id"],
        )
        violations = check_dependencies.check_vendor_dependencies(metadata)
        self.assertEqual(len(violations), 3)
        joined = "\n".join(violations)
        self.assertIn("finq-sdk", joined)
        self.assertIn("dev", joined)
        self.assertIn("earnings-rs", joined)
        self.assertIn("optional", joined)
        self.assertIn("ib-data-collector", joined)
        self.assertIn("build", joined)

    def test_non_workspace_packages_are_ignored(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package(
                    "external-id",
                    "external-crate",
                    [fake_dep("finq-core")],
                ),
                fake_package(
                    "finq-sdk-id",
                    "finq-sdk",
                    [fake_dep("finq-core"), fake_dep("finq-flatfiles")],
                ),
                fake_package("cs-domain-id", "cs-domain", []),
            ],
            workspace_members=["cs-domain-id"],
        )
        self.assertEqual(check_dependencies.check_vendor_dependencies(metadata), [])


class CheckVendorAdapterWiringTests(unittest.TestCase):
    def test_cs_app_may_depend_on_vendor_adapter_crates(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package(
                    "cs-app-id",
                    "cs-app",
                    [
                        fake_dep("cs-data"),
                        fake_dep("cs-data-finq", optional=True),
                        fake_dep("cs-data-ib", optional=True),
                        fake_dep("cs-data-earnings", optional=True),
                    ],
                ),
            ],
            workspace_members=["cs-app-id"],
        )
        self.assertEqual(check_dependencies.check_vendor_adapter_wiring(metadata), [])

    def test_non_wiring_crates_cannot_depend_on_vendor_adapter_crates(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package("cs-cli-id", "cs-cli", [fake_dep("cs-data-finq")]),
                fake_package("cs-python-id", "cs-python", [fake_dep("cs-data-earnings", optional=True)]),
                fake_package("cs-data-id", "cs-data", [fake_dep("cs-data-ib", kind="dev")]),
                fake_package("cs-domain-id", "cs-domain", [fake_dep("cs-data-finq", kind="build")]),
            ],
            workspace_members=["cs-cli-id", "cs-python-id", "cs-data-id", "cs-domain-id"],
        )
        violations = check_dependencies.check_vendor_adapter_wiring(metadata)
        self.assertEqual(len(violations), 4)
        joined = "\n".join(violations)
        for crate in ("cs-cli", "cs-python", "cs-data", "cs-domain"):
            self.assertIn(crate, joined)
        for adapter in ("cs-data-finq", "cs-data-earnings", "cs-data-ib"):
            self.assertIn(adapter, joined)
        self.assertIn("optional", joined)
        self.assertIn("dev", joined)
        self.assertIn("build", joined)


if __name__ == "__main__":
    unittest.main()
