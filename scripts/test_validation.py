import importlib.util
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).with_name("validate-corpus.py")
SPEC = importlib.util.spec_from_file_location("validate_corpus", SCRIPT)
VALIDATOR = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(VALIDATOR)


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


if __name__ == "__main__":
    unittest.main()
