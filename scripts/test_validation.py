import importlib.util
import json
import re
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).with_name("validate-corpus.py")
SPEC = importlib.util.spec_from_file_location("validate_corpus", SCRIPT)
VALIDATOR = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(VALIDATOR)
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


if __name__ == "__main__":
    unittest.main()
