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
