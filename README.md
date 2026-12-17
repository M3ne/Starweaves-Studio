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
- Docker Desktop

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

The manifest defines one differential case for each artifact category. The
harness compares the Ruby and Rust commands supplied on the command line and
reports the exact exit-code, stdout, or stderr difference.

### Generate the Phase 0 acceptance corpus

Docker Desktop provides the pinned Ruby 2.5 environment for the COSMOS 4.5.2
baseline:

```powershell
powershell -ExecutionPolicy Bypass -File .\phase0\run.ps1
```

The script builds the legacy Ruby image, generates the golden artifacts from
`demo/config` and `install/config`, creates the source inventory, and validates
the corpus manifest. See [Phase 0 baseline generation](phase0/README.md) for
details. The `-ExecutionPolicy Bypass` option applies only to this process and
does not change the system-wide PowerShell policy.

### Read the migration documentation

- [Migration plan](docs/cosmos-rust-port/README.md)
- [Phase 0 baseline](docs/cosmos-rust-port/phase0-baseline.md)
- [Phase 0 baseline generation](phase0/README.md)
- [Compatibility corpus](corpus/README.md)
