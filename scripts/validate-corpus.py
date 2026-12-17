#!/usr/bin/env python3

import hashlib
import json
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
REQUIRED_FIXTURES = {"demo-config", "install-config"}
REQUIRED_ARTIFACTS = {
    "command_bytes",
    "decoded_telemetry",
    "limits_transitions",
    "packet_logs",
    "replay_sequences",
    "server_api_responses",
    "configuration_diagnostics",
}
REQUIRED_RECORD_FIELDS = {
    "command_bytes": {"packet", "buffer_hex"},
    "decoded_telemetry": {"buffer_hex", "values"},
    "limits_transitions": {"value", "limits_state"},
    "packet_logs": {"file", "size", "sha256", "packets"},
    "replay_sequences": {"sequence"},
    "server_api_responses": {"get_target_list", "get_cmd_list", "get_tlm_list"},
    "configuration_diagnostics": {"fixture", "case", "result"},
}


def read_jsonl(path):
    records = []
    for line_number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not line.strip():
            continue
        try:
            record = json.loads(line)
        except json.JSONDecodeError as error:
            raise ValueError(f"{path}:{line_number}: invalid JSON: {error}") from error
        if not isinstance(record, dict):
            raise ValueError(f"{path}:{line_number}: expected a JSON object")
        records.append(record)
    if not records:
        raise ValueError(f"{path}: JSONL artifact is empty")
    return records


def validate_corpus(root=ROOT):
    root = Path(root)
    corpus = root / "corpus"
    manifest_path = corpus / "manifest.json"
    errors = []

    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        return [f"cannot read {manifest_path}: {error}"], None

    def require(condition, message):
        if not condition:
            errors.append(message)

    require(manifest.get("schema_version") == 1, "unsupported manifest schema")
    source = manifest.get("source", {})
    require(bool(source.get("repository")), "source repository is missing")
    require(bool(source.get("tag")), "source tag is missing")
    require(bool(source.get("commit")), "source commit is missing")

    fixtures = manifest.get("project_fixtures", [])
    require(bool(fixtures), "project fixtures are missing")
    require(
        {fixture.get("id") for fixture in fixtures} == REQUIRED_FIXTURES,
        "project fixtures must include demo-config and install-config",
    )
    for fixture in fixtures:
        fixture_id = fixture.get("id", "<unnamed>")
        path = corpus / fixture.get("path", "")
        require(path.is_dir(), f"fixture {fixture_id} is missing: {path}")
        require(fixture.get("status") == "ready", f"fixture {fixture_id} is not ready")

    artifacts = manifest.get("artifact_categories", [])
    require(bool(artifacts), "artifact categories are missing")
    require(
        {artifact.get("id") for artifact in artifacts} == REQUIRED_ARTIFACTS,
        "manifest does not contain the full Phase 0 artifact set",
    )
    artifact_ids = set()
    packet_log_records = []
    for artifact in artifacts:
        artifact_id = artifact.get("id", "<unnamed>")
        artifact_ids.add(artifact_id)
        require(
            artifact.get("status") in {"pending", "ready"},
            f"invalid status for {artifact_id}",
        )
        golden_path = artifact.get("golden_path")
        require(bool(golden_path), f"golden path is missing for {artifact_id}")
        if not golden_path:
            continue
        path = corpus / golden_path
        if artifact.get("status") != "ready":
            continue
        require(path.is_file(), f"ready golden artifact is missing for {artifact_id}: {golden_path}")
        if not path.is_file():
            continue
        if path.suffix == ".jsonl":
            try:
                records = read_jsonl(path)
                required_fields = REQUIRED_RECORD_FIELDS.get(artifact_id, set())
                for record_number, record in enumerate(records, 1):
                    missing = required_fields - record.keys()
                    require(
                        not missing,
                        f"{artifact_id} record {record_number} is missing fields: "
                        f"{', '.join(sorted(missing))}",
                    )
                if artifact_id == "packet_logs":
                    packet_log_records = records
            except (OSError, ValueError) as error:
                errors.append(str(error))

    packet_log_path = corpus / "golden" / "packet_logs" / "phase0.bin"
    require(packet_log_path.is_file(), "packet log binary fixture is missing")
    for record in packet_log_records:
        relative = record.get("file")
        if not relative:
            continue
        binary_path = corpus / relative
        require(binary_path.is_file(), f"packet log fixture is missing: {relative}")
        if not binary_path.is_file():
            continue
        if "size" in record:
            require(
                binary_path.stat().st_size == record["size"],
                f"packet log size mismatch: {relative}",
            )
        if "sha256" in record:
            digest = hashlib.sha256(binary_path.read_bytes()).hexdigest()
            require(digest == record["sha256"], f"packet log SHA-256 mismatch: {relative}")

    inventory_path = corpus / "inventory" / "config_keywords.json"
    require(inventory_path.is_file(), "configuration keyword inventory is missing")
    if inventory_path.is_file():
        try:
            inventory = json.loads(inventory_path.read_text(encoding="utf-8"))
            require(isinstance(inventory, list), "configuration keyword inventory must be a list")
            if isinstance(inventory, list):
                require(
                    all(isinstance(item, dict) and item.get("keyword") for item in inventory),
                    "configuration keyword inventory contains an invalid entry",
                )
        except (OSError, json.JSONDecodeError) as error:
            errors.append(f"cannot read {inventory_path}: {error}")

    platforms = manifest.get("platforms", [])
    require(bool(platforms), "platform definitions are missing")
    for platform in platforms:
        require(bool(platform.get("id")), "platform id is missing")
        require(bool(platform.get("minimum")), "platform minimum is missing")

    differential_cases = manifest.get("differential_cases", [])
    require(bool(differential_cases), "differential cases are missing")
    case_ids = {case_item.get("id") for case_item in differential_cases}
    require(
        len(case_ids) == len(differential_cases),
        "differential case ids must be unique",
    )
    require(
        case_ids == artifact_ids,
        "differential cases must cover every artifact category",
    )
    fixture_names = {
        fixture.get("path", "").rsplit("/", 1)[-1]
        for fixture in fixtures
    }
    for case_item in differential_cases:
        case_id = case_item.get("id", "<unnamed>")
        selected_fixtures = case_item.get("fixtures")
        require(
            isinstance(selected_fixtures, list) and bool(selected_fixtures),
            f"differential case {case_id} must select at least one fixture",
        )
        if isinstance(selected_fixtures, list):
            require(
                set(selected_fixtures) <= fixture_names,
                f"differential case {case_id} selects an unknown fixture",
            )
    return errors, manifest


def main():
    errors, manifest = validate_corpus()
    if errors:
        for error in errors:
            print(f"ERROR: {error}")
        raise SystemExit(1)

    fixtures = manifest.get("project_fixtures", [])
    artifacts = manifest.get("artifact_categories", [])
    pending = sum(item.get("status") == "pending" for item in artifacts)
    print(
        f"Validated {len(fixtures)} project fixtures and "
        f"{len(artifacts)} artifact categories ({pending} pending)."
    )


if __name__ == "__main__":
    main()
