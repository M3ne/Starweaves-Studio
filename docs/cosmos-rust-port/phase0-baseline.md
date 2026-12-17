# Phase 0 baseline

## Repository baseline

The starting repository contains the migration plan only. It did not contain a
Cargo workspace, COSMOS source files, or a Ruby runtime.

The pinned compatibility source is COSMOS 4.5.2:

- Repository: `https://github.com/Ballaerospace/cosmos`
- Tag: `v4.5.2`
- Commit: `22e4176bf34d700ea5103c049a1e7d699d2af6d5`

The `demo/config` and `install/config` trees from that revision are copied
under `corpus/fixtures/cosmos-4.5.2`. The manifest records their source and
status.

## Rust workspace

The workspace contains the initial domain crate boundaries from the target
architecture:

- `cosmos-config`
- `cosmos-model`
- `cosmos-codec`
- `cosmos-transport`
- `cosmos-server`
- `cosmos-replay`
- `cosmos-api`
- `cosmos-procedures`
- `cosmos-desktop`

The crates are compile-only boundaries at this stage. No behavior is
implemented.

## Baseline commands

The pinned Rust toolchain is 1.90.0. CI runs the same commands on Ubuntu and
Windows:

- `cargo fmt --all -- --check`
- `cargo check --workspace --all-targets`
- `cargo test --workspace --all-targets`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `python scripts/validate-corpus.py`

## Acceptance corpus status

The manifest validates the two project fixtures and defines the required
golden artifact categories. The following categories remain pending because
the local environment does not have Ruby 2.4-era dependencies:

- command bytes
- decoded telemetry
- limits transitions
- packet logs
- replay sequences
- server API responses
- configuration diagnostics

The differential harness accepts Ruby and Rust commands and compares exit
codes, stdout, and stderr. No differential cases are configured yet.

## Platform target

The proposed initial Windows target is Windows 10 21H2 (build 19044). Linux
and macOS minimum targets remain pending. Windows is the first CI platform;
Linux and macOS are subsequent gates.

## Phase 0 exit gate

Phase 0 is not complete until the pending golden artifacts are produced from
the Ruby 2.4-era implementation, the differential cases are configured, and
the corpus run identifies exact contract differences. The current repository
now has a reproducible workspace, fixture manifest, CI baseline, and
differential harness scaffold.
