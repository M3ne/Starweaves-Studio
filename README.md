# Starweaves-Studio
Embedded telemetry and system testing, woven together.

## COSMOS refactoring plan

The [COSMOS to Rust and VSCode-style UI port plan](docs/cosmos-rust-port/README.md)
documents the staged refactoring of the Ruby/Qt COSMOS 4.5.2 project into a
Rust-first desktop application using Tauri and a VSCode-like workbench.

## How to use

The repository currently provides the Phase 0 Rust workspace, CI baseline,
and compatibility corpus. It does not yet contain a runnable desktop
application or ported COSMOS behavior.

### Prerequisites

- Rust 1.90.0, with the `rustfmt` and `clippy` components
- Python 3.12 or newer
- Git

The repository's `rust-toolchain.toml` selects Rust 1.90.0 automatically.

### Clone and enter the repository

```powershell
git clone https://github.com/M3ne/Starweaves-Studio.git
cd Starweaves-Studio
```

### Validate the compatibility corpus

```powershell
python scripts/validate-corpus.py
```

This checks the corpus manifest and confirms that the pinned COSMOS 4.5.2
`demo/config` and `install/config` project fixtures are present.

### Build and test the Rust workspace

```powershell
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

At this stage, the workspace crates are compile-only boundaries. These
commands establish the baseline before behavior is ported.

### Run differential checks

The differential harness compares the exit code, standard output, and standard
error from Ruby and Rust commands:

```powershell
python scripts/differential-harness.py --help
```

To compare an explicit Ruby baseline and Rust candidate:

```powershell
python scripts/differential-harness.py `
  --ruby-command "<ruby baseline command>" `
  --rust-command "<rust candidate command>"
```

No differential cases are configured yet. The harness reports that it is ready
until cases are added to `corpus/manifest.json`.

### Read the migration documentation

- [Migration plan](docs/cosmos-rust-port/README.md)
- [Phase 0 baseline](docs/cosmos-rust-port/phase0-baseline.md)
- [Compatibility corpus](corpus/README.md)
