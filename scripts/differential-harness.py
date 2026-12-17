#!/usr/bin/env python3

import argparse
import json
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "corpus" / "manifest.json"


def parse_args():
    parser = argparse.ArgumentParser(
        description="Compare case-specific Ruby baseline and Rust candidate commands."
    )
    parser.add_argument(
        "--ruby-command",
        required=True,
        help="Shell command template containing {case} and {fixture} placeholders",
    )
    parser.add_argument(
        "--rust-command",
        required=True,
        help="Shell command template containing {case} and {fixture} placeholders",
    )
    parser.add_argument("--case", help="Differential case id from the manifest")
    return parser.parse_args()


def render_command(command, case_id, fixture):
    if "{case}" not in command or "{fixture}" not in command:
        raise ValueError("command template must contain {case} and {fixture}")
    return command.replace("{case}", case_id).replace("{fixture}", fixture)


def run(command, case_id, fixture):
    try:
        return subprocess.run(
            render_command(command, case_id, fixture),
            cwd=ROOT,
            shell=True,
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as error:
        print(f"ERROR: cannot run command: {error}")
        raise SystemExit(1)


def main():
    args = parse_args()
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    cases = manifest.get("differential_cases", [])

    if args.case:
        cases = [case for case in cases if case.get("id") == args.case]
        if not cases:
            print(f"ERROR: differential case not found: {args.case}")
            raise SystemExit(1)

    if not cases:
        print("No differential cases are configured; harness is ready.")
        return

    failures = 0
    comparisons = 0
    for case in cases:
        fixtures = case.get("fixtures")
        if not isinstance(fixtures, list) or not fixtures:
            print(f"ERROR: differential case {case.get('id', '<unnamed>')} has no fixtures")
            raise SystemExit(2)
        for fixture in fixtures:
            comparisons += 1
            try:
                ruby = run(args.ruby_command, case["id"], fixture)
                rust = run(args.rust_command, case["id"], fixture)
            except ValueError as error:
                print(f"ERROR: {error}")
                raise SystemExit(2)
            if (
                ruby.returncode != rust.returncode
                or ruby.stdout != rust.stdout
                or ruby.stderr != rust.stderr
            ):
                failures += 1
                print(f"CONTRACT DIFFERENCE: {case['id']} ({fixture})")
                print(f"Ruby exit: {ruby.returncode}; Rust exit: {rust.returncode}")
                print("Ruby stdout:")
                print(ruby.stdout, end="")
                print("Rust stdout:")
                print(rust.stdout, end="")
                print("Ruby stderr:")
                print(ruby.stderr, end="")
                print("Rust stderr:")
                print(rust.stderr, end="")

    if failures:
        raise SystemExit(1)
    print(f"Compared {comparisons} differential case/fixture run(s).")


if __name__ == "__main__":
    main()
