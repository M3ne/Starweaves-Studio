#!/usr/bin/env python3

import json
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "corpus" / "manifest.json"


def fail(message):
    print(f"ERROR: {message}")
    raise SystemExit(1)


def require(condition, message):
    if not condition:
        fail(message)


def main():
    try:
        manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        fail(f"cannot read {MANIFEST}: {error}")

    require(manifest.get("schema_version") == 1, "unsupported manifest schema")
    source = manifest.get("source", {})
    require(source.get("repository"), "source repository is missing")
    require(source.get("tag"), "source tag is missing")
    require(source.get("commit"), "source commit is missing")

    fixtures = manifest.get("project_fixtures", [])
    require(fixtures, "project fixtures are missing")
    for fixture in fixtures:
        fixture_id = fixture.get("id", "<unnamed>")
        path = ROOT / "corpus" / fixture.get("path", "")
        require(path.is_dir(), f"fixture {fixture_id} is missing: {path}")
        require(fixture.get("status") == "ready", f"fixture {fixture_id} is not ready")

    artifacts = manifest.get("artifact_categories", [])
    require(artifacts, "artifact categories are missing")
    for artifact in artifacts:
        artifact_id = artifact.get("id", "<unnamed>")
        require(artifact.get("status") in {"pending", "ready"}, f"invalid status for {artifact_id}")
        require(artifact.get("golden_path"), f"golden path is missing for {artifact_id}")

    platforms = manifest.get("platforms", [])
    require(platforms, "platform definitions are missing")
    for platform in platforms:
        require(platform.get("id"), "platform id is missing")
        require(platform.get("minimum"), "platform minimum is missing")

    pending = sum(item.get("status") == "pending" for item in artifacts)
    print(
        f"Validated {len(fixtures)} project fixtures and "
        f"{len(artifacts)} artifact categories ({pending} pending)."
    )


if __name__ == "__main__":
    main()
