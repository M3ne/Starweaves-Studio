#!/usr/bin/env python3

import argparse
import json
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "corpus" / "manifest.json"


def parse_args():
    parser = argparse.ArgumentParser(
        description="Compare a Ruby baseline command with a Rust candidate command."
    )
    parser.add_argument("--ruby-command", required=True)
    parser.add_argument("--rust-command", required=True)
    parser.add_argument("--case", help="Differential case id from the manifest")
    return parser.parse_args()


def run(command):
    try:
        return subprocess.run(
            command,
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
    for case in cases:
        ruby = run(args.ruby_command)
        rust = run(args.rust_command)
        if (
            ruby.returncode != rust.returncode
            or ruby.stdout != rust.stdout
            or ruby.stderr != rust.stderr
        ):
            failures += 1
            print(f"CONTRACT DIFFERENCE: {case['id']}")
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
    print(f"Compared {len(cases)} differential case(s).")


if __name__ == "__main__":
    main()
