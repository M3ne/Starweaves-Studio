import importlib.util
import json
import re
import sys
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).with_name("validate-corpus.py")
SPEC = importlib.util.spec_from_file_location("validate_corpus", SCRIPT)
VALIDATOR = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(VALIDATOR)
HARNESS_SCRIPT = Path(__file__).with_name("differential-harness.py")
HARNESS_SPEC = importlib.util.spec_from_file_location("differential_harness", HARNESS_SCRIPT)
HARNESS = importlib.util.module_from_spec(HARNESS_SPEC)
HARNESS_SPEC.loader.exec_module(HARNESS)
ROOT = Path(__file__).resolve().parents[1]


class CorpusValidationTests(unittest.TestCase):
    def test_phase0_corpus_is_consistent(self):
        errors, manifest = VALIDATOR.validate_corpus()
        self.assertEqual(errors, [])
        self.assertEqual(manifest["schema_version"], 1)

    def test_jsonl_rejects_malformed_records_with_line_number(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "broken.jsonl"
            path.write_text('{"valid": true}\nnot-json\n', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, r"broken\.jsonl:2: invalid JSON"):
                VALIDATOR.read_jsonl(path)

    def test_jsonl_requires_object_records(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "scalar.jsonl"
            path.write_text('"not an object"\n', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, r"scalar\.jsonl:1: expected a JSON object"):
                VALIDATOR.read_jsonl(path)

    def test_jsonl_rejects_empty_artifacts(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "empty.jsonl"
            path.write_text("\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "JSONL artifact is empty"):
                VALIDATOR.read_jsonl(path)

    def test_phase1_parser_recognizes_inventoried_keywords(self):
        inventory = json.loads(
            (ROOT / "corpus" / "inventory" / "config_keywords.json").read_text(
                encoding="utf-8"
            )
        )
        config_source = (ROOT / "crates" / "cosmos-config" / "src" / "lib.rs").read_text(
            encoding="utf-8"
        )
        model_source = (ROOT / "crates" / "cosmos-model" / "src" / "lib.rs").read_text(
            encoding="utf-8"
        )

        def function_keywords(name):
            start = config_source.index(f"fn {name}(")
            end = config_source.index("\n}", start) + 2
            return set(re.findall(r'"([A-Z][A-Z0-9_]*)"', config_source[start:end]))

        categories = [
            (
                "system",
                lambda path: path == "lib/cosmos/system/system.rb",
                function_keywords("is_known_system_keyword"),
            ),
            (
                "target",
                lambda path: path == "lib/cosmos/system/target.rb",
                function_keywords("is_known_target_keyword"),
            ),
            (
                "tool",
                lambda path: path.startswith("lib/cosmos/tools/"),
                function_keywords("is_known_tool_keyword"),
            ),
            (
                "packet",
                lambda path: path == "lib/cosmos/packets/packet_config.rb",
                set(re.findall(r'"([A-Z][A-Z0-9_]*)"', model_source)),
            ),
        ]
        for category, matches_source, recognized in categories:
            with self.subTest(category=category):
                inventoried = {
                    item["keyword"]
                    for item in inventory
                    if any(
                        matches_source(source.get("file", ""))
                        for source in item.get("sources", [])
                    )
                }
                self.assertEqual(sorted(inventoried - recognized), [])

    def test_differential_command_is_scoped_to_case_and_fixture(self):
        command = "runner --case {case} --fixture {fixture}"
        self.assertEqual(
            HARNESS.render_command(command, "configuration_diagnostics", "install"),
            "runner --case configuration_diagnostics --fixture install",
        )
        with self.assertRaisesRegex(ValueError, "must contain"):
            HARNESS.render_command("runner --all", "configuration_diagnostics", "install")

    def test_differential_runner_executes_the_selected_case_and_fixture(self):
        command = (
            f'"{sys.executable}" -c "import sys; print(sys.argv[1], sys.argv[2])" '
            "{case} {fixture}"
        )
        result = HARNESS.run(command, "configuration_diagnostics", "install")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), "configuration_diagnostics install")

    def test_differential_cases_select_known_fixtures(self):
        manifest = VALIDATOR.validate_corpus()[1]
        cases = {case["id"]: case["fixtures"] for case in manifest["differential_cases"]}
        self.assertEqual(cases["configuration_diagnostics"], ["demo", "install"])
        self.assertTrue(all(fixtures for fixtures in cases.values()))


if __name__ == "__main__":
    unittest.main()
