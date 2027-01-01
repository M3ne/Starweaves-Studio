# Phase 4: Ruby compatibility bridge

## Goal

Allow representative existing project procedures to run during migration
without requiring an immediate rewrite. Rust owns the procedure contract and
the compatibility process lifecycle; an explicitly enabled Ruby process
executes only the accepted legacy behavior through a versioned IPC boundary.

The bridge is temporary migration infrastructure. It must not become a hidden
runtime dependency of the Rust server or core domain crates, and it does not
replace a future Rust-native procedure runtime.

## Current status

**Gate status:** Not started. Phase 3 is documented as complete for its
fixture-backed server, packet-log, replay, and JSON API subset. Phase 4 has no
procedure runner or Ruby bridge implementation yet:

- `cosmos-procedures` contains only its crate-level module comment; it has no
  procedure model, runner, IPC, or tests.
- `cosmos-desktop` is also only a crate boundary. No desktop integration is
  required to implement this phase.
- The Phase 2 codec preserves selected custom conversion and processor
  declarations and returns explicit bridge-required errors for unsupported
  custom behavior. No bridge currently handles those calls.
- The Phase 1/2 fixtures and corpus provide configuration/model coverage, but
  no Phase 4 procedure execution cases or bridge protocol fixtures.
- The repository includes a pinned COSMOS 4.5.2 baseline workflow for corpus
  generation; this is not itself a Ruby compatibility service.

Consequently, representative procedures, their callback expectations, and
project-specific library requirements still need to be inventoried before
implementation scope can be claimed.

## Scope and boundaries

Phase 4 covers:

- An opt-in Ruby compatibility process for accepted existing project
  procedures.
- A versioned, typed Rust-to-bridge IPC contract for procedure execution and
  callbacks.
- Rust-owned process lifecycle, diagnostics, and capability/path allowlists.
- Specific Ruby extension points (custom conversions, processors, limits
  responses, or interface implementations) only when inventory and acceptance
  cases establish a need for them.
- Documentation of unsupported Ruby behavior and the temporary runtime
  requirements.

Phase 4 does not cover:

- Replacing Qt tools or implementing the Tauri/React workbench.
- Arbitrary Ruby execution inside Rust core crates.
- Automatic translation of Ruby procedures into Rust.
- A claim that process allowlists provide a complete operating-system sandbox.
- Removal of Ruby from all release builds; that is a later migration gate.
- Dynamic XTCE work tracked separately from this phase.

## Target architecture

`cosmos-procedures` should expose Rust-owned procedure definitions, run
identifiers, lifecycle state, callback/event types, and diagnostics. A bridge
adapter should translate those types to a versioned IPC protocol. A Rust-owned
process supervisor should launch the Ruby service only after explicit project
opt-in, validate its runtime and configured permissions, bound its I/O, and
surface startup, protocol, timeout, cancellation, and exit failures.

The process contract should define:

- Protocol version negotiation and compatibility behavior.
- Request/response correlation and stable procedure run identifiers.
- Procedure start and accepted controls such as continue, pause, resume, and
  stop.
- Callback/event ordering, output, completion, and error/backtrace reporting.
- Message-size and queue bounds, timeouts, cancellation, and shutdown.
- Project-root and library capabilities granted to the process.

The host must not expose arbitrary shell commands or unrestricted filesystem
access through callbacks. Bridge enablement and the approved capability set
must be explicit. The bridge is an isolated process boundary, not by itself a
security sandbox; platform enforcement beyond the documented allowlists needs
its own design and verification.

Custom conversions, processors, limits responses, and Ruby interface classes
are Phase 2 bridge candidates, not an automatic commitment to support every
class. The inventory and representative acceptance cases determine which
adapters belong in this phase. Core Rust crates keep typed boundaries and
return explicit errors for unsupported behavior.

## Implementation sequence

1. Inventory procedures, callbacks, project libraries, Ruby extension points,
   and runtime requirements from available project evidence.
2. Select representative acceptance cases and record expected outputs,
   callback order, side effects, and error behavior against the pinned Ruby
   reference where it is runnable.
3. Define the supported/unsupported feature matrix, opt-in configuration,
   process permissions, and versioned IPC before building the runner.
4. Implement procedure types and diagnostics in `cosmos-procedures`, then
   implement the bridge adapter and Rust-owned process lifecycle.
5. Add procedure dispatch and callbacks; add only the extension adapters
   required by the accepted cases.
6. Verify disabled and enabled modes, process and protocol failures, access
   restrictions, and Ruby/Rust behavior; update this document with measured
   support and intentional differences.

## Required acceptance coverage

At minimum, tests should prove:

- Bridge-disabled operation does not attempt to launch or implicitly require
  Ruby.
- Explicit opt-in with a missing executable, unsupported runtime version, or
  invalid configuration produces a clear diagnostic.
- Version mismatch, malformed or oversized IPC messages, timeout, cancellation,
  nonzero exit, crash, and restart are handled without hanging or reporting
  false success.
- A representative procedure can start, emit callbacks/output, complete, and
  report a failure with useful source and Ruby exception context.
- Accepted controls and callback ordering match the documented contract.
- Denied libraries, capabilities, and paths are rejected; approved operations
  are limited to the configured project scope.
- Project files are not changed unless an accepted operation explicitly
  requires and authorizes a write.
- Selected extension calls preserve declared arguments and return explicit
  errors for unsupported classes.
- The Ruby reference and Rust-facing results match for accepted fixture-backed
  behavior, or each difference is documented and accepted.

## Compatibility and operational risks

| Risk | Planned control |
| --- | --- |
| Ruby procedures can perform arbitrary side effects | Explicit opt-in, documented capabilities, approved project paths, and no arbitrary frontend process API |
| Project libraries rely on undocumented runtime state | Inventory and representative acceptance cases before enabling a class/library |
| IPC hangs or floods the host | Bounded messages/queues, timeouts, cancellation, and owned shutdown |
| Ruby version or dependency differs by project | Validate the configured runtime and report the required version/dependencies |
| Bridge behavior leaks into core Rust | Keep serialization/process adapters at the boundary and typed errors in core APIs |
| Bridge is mistaken for a permanent runtime | Track it as temporary, document release dependency, and keep removal criteria explicit |
| Allowlisting is mistaken for OS-level isolation | State the boundary clearly and separately verify any platform sandbox controls |

## Verification

Run from the repository root:

```powershell
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
python scripts/validate-corpus.py
python -m unittest discover -s scripts -p "test_*.py"
```

Use the pinned baseline workflow for Ruby reference generation when an
acceptance case needs it:

```powershell
powershell -ExecutionPolicy Bypass -File .\phase0\run.ps1
```

The Phase 0 workflow generates reference corpus artifacts; it must not be
described as launching or validating the future bridge service.

## Phase 4 exit

The gate closes when representative existing project procedures run through an
explicitly enabled, versioned Ruby bridge; callbacks, controls, and failures
cross a typed contract; process lifecycle and capabilities are bounded and
tested; bridge-disabled projects do not implicitly depend on Ruby; and
unsupported features and intentional differences are documented. Passing this
gate does not mean the final release is free of a Ruby runtime dependency.
