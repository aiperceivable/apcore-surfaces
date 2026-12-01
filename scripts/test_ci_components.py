"""Regression tests for Surface CI routing."""

import runpy
import unittest
from pathlib import Path

select_components = runpy.run_path(str(Path(__file__).with_name("ci-components.py")))["select_components"]
LANGUAGES = ("python", "rust", "typescript")
ALL_COMPONENTS = ["toolkit", "mcp", "a2a", "cli"]


class ComponentSelectionTests(unittest.TestCase):
    def test_implementation_changes_stay_in_their_language(self) -> None:
        for language in LANGUAGES:
            with self.subTest(language=language):
                self.assertEqual(select_components(language, [f"mcp/{language}/src/file"]), ["mcp"])
                self.assertEqual(select_components(language, [f"toolkit/{language}/src/file"]), ALL_COMPONENTS)
                self.assertEqual(select_components(language, ["mcp/docs/index.md"]), [])

    def test_component_fixtures_run_all_its_languages(self) -> None:
        for language in LANGUAGES:
            with self.subTest(language=language):
                self.assertEqual(select_components(language, ["a2a/conformance/fixtures/case.json"]), ["a2a"])
                self.assertEqual(select_components(language, ["toolkit/conformance/fixtures/case.json"]), ["toolkit"])

    def test_shared_workspace_inputs_select_all_components_of_their_language(self) -> None:
        for language, lock in zip(LANGUAGES, ("uv.lock", "Cargo.lock", "pnpm-lock.yaml"), strict=True):
            with self.subTest(language=language):
                self.assertEqual(select_components(language, [lock]), ALL_COMPONENTS)

    def test_selects_the_mcp_python_management_example(self) -> None:
        self.assertEqual(select_components("python", ["mcp/examples/management-reference/example.py"]), ["mcp"])

    def test_docs_are_routed_to_the_affected_sites(self) -> None:
        self.assertEqual(select_components("docs", ["mcp/docs/index.md", "cli/apcore-cli-logo.svg"]), ["mcp", "cli"])
        self.assertEqual(select_components("docs", ["scripts/build-docs.sh"]), ALL_COMPONENTS)
        self.assertEqual(select_components("docs", ["mcp/python/src/file.py"]), [])

    def test_manual_runs_missing_diffs_and_selector_changes_select_every_component(self) -> None:
        for scope in (*LANGUAGES, "docs"):
            with self.subTest(scope=scope):
                self.assertEqual(select_components(scope, None), ALL_COMPONENTS)
                self.assertEqual(select_components(scope, ["scripts/ci-components.py"]), ALL_COMPONENTS)
