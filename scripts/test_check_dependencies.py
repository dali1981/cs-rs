#!/usr/bin/env python3
"""Unit tests for the vendor-boundary check in scripts/check_dependencies.py."""

import unittest

import check_dependencies


def fake_metadata(packages: list[dict], workspace_members: list[str]) -> dict:
    return {
        "packages": packages,
        "workspace_members": workspace_members,
        "resolve": {"nodes": []},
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

    def test_adapter_crate_cs_data_is_allowed(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package(
                    "cs-data-id",
                    "cs-data",
                    [
                        fake_dep("finq-sdk", optional=True),
                        fake_dep("earnings-rs", optional=True),
                        fake_dep("ib-data-collector"),
                    ],
                ),
            ],
            workspace_members=["cs-data-id"],
        )
        self.assertEqual(check_dependencies.check_vendor_dependencies(metadata), [])

    def test_adapter_crate_non_sdk_finq_dependencies_fail(self) -> None:
        metadata = fake_metadata(
            packages=[
                fake_package(
                    "cs-data-id",
                    "cs-data",
                    [
                        fake_dep("finq-core"),
                        fake_dep("finq-flatfiles", optional=True),
                        fake_dep("finq-rest", kind="dev"),
                        fake_dep("finq-websocket", kind="build"),
                    ],
                ),
            ],
            workspace_members=["cs-data-id"],
        )
        violations = check_dependencies.check_vendor_dependencies(metadata)
        self.assertEqual(len(violations), 4)
        joined = "\n".join(violations)
        for dep in ("finq-core", "finq-flatfiles", "finq-rest", "finq-websocket"):
            self.assertIn(dep, joined)
        self.assertIn("cs-data", joined)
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


if __name__ == "__main__":
    unittest.main()
