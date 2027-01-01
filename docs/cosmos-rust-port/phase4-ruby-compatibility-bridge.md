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

**Gate status:** In progress. Phase 3 is documented as complete for its
fixture-backed server, packet-log, replay, and JSON API subset. Phase 4 now has
typed procedure/IPC contracts, a Rust process supervisor, and host-side
procedure/limits-response dispatch, but no Ruby peer service:

- `cosmos-procedures` defines source-located procedure/domain types, a separate
  versioned IPC schema, and an opt-in `RubyCompatSupervisor`.
- The supervisor validates an explicit runtime executable, trusted bridge
  entrypoint, project root, library/read/write roots, and filtered environment.
  It probes the configured Ruby major/minor version before starting the service.
- The supervisor owns the direct child process, framed stdin/stdout, bounded
  reader/writer queues, bounded stderr tail, startup handshake, session-policy
  setup, timeouts, graceful shutdown, and restart entrypoint.
- `ProcedureBridge` now maps typed procedure definitions, arguments, controls,
  responses, callbacks, and ordered lifecycle/output events across the IPC
  boundary. It validates procedure paths against the canonical project root.
- The protocol-v2 extension route accepts only the explicitly registered
  `example_limits_response.rb` class, and only when its library is included in
  the bridge's project library allowlist. It carries the original definition,
  transition context, result, and error boundary.
- Host callback dispatch is limited to typed interaction, command, telemetry,
  and wait/check operations. Capability providers return typed outcomes, and
  callback results are checked against the requested operation.
- No Ruby service script currently implements the other side of the handshake,
  session-policy enforcement, procedure execution, or limits-response
  invocation. End-to-end startup/shutdown, procedures, limits responses, and
  control semantics therefore remain unverified.
- `cosmos-desktop` is also only a crate boundary. No desktop integration is
  required to implement this phase.
- The Phase 2 codec preserves selected custom conversion and processor
  declarations and returns explicit bridge-required errors for unsupported
  custom behavior. Those classes are not accepted by this work package.
- The checked-in demo configuration includes five Ruby procedure files and six
  Ruby extension/library files. The install fixture declares a procedures path
  but contains no procedure source files.
- The corpus has no procedure execution golden records or bridge protocol
  fixtures. Existing model snapshots compare declarations, not Ruby procedure
  or extension runtime behavior.
- The repository includes a pinned COSMOS 4.5.2 baseline workflow for corpus
  generation; this is not itself a Ruby compatibility service.

The first-pass inventory below defines candidate acceptance inputs. Procedure
reference outputs still need to be captured with a procedure-capable pinned
baseline. A separate direct invocation of the accepted limits-response fixture
has confirmed its method-level command mapping in the pinned environment; the
existing `phase0/run.ps1` only regenerates the currently defined corpus and does
not run project procedures.

## First-pass inventory and classification

The inventory is from `corpus/fixtures/cosmos-4.5.2/demo`, a copied project
configuration tree rather than a full COSMOS source checkout. It is evidence
for this fixture, not a complete inventory of arbitrary user projects.

| Fixture behavior | Evidence | Classification and initial boundary |
| --- | --- | --- |
| Procedure command/telemetry checks | `INST/procedures/checks.rb` and `disconnect.rb` call command variants, telemetry checks, waits, tolerance checks, and packet checks. | **Bridge-backed.** Accept a small, explicit smoke subset of procedure APIs first; do not claim every helper in these files is supported. |
| Procedure helpers | `INST/procedures/utilities/collect.rb` and `utilities/clear.rb` call `tlm`, `cmd`, and `wait_check`; top-level `collect.rb` loads them. | **Bridge-backed.** These provide deterministic command/telemetry acceptance cases against a controlled target. |
| Interactive procedure calls | Top-level `INST/procedures/collect.rb` calls `ask`, `ask_string`, `message_box`, and `prompt`. | **Bridge callback contract; UI presentation deferred.** Exercise responses with a deterministic test callback provider. Actual dialogs and prompt UI belong to the workbench phase. |
| Custom limits response | `INST/lib/example_limits_response.rb` sends `COLLECT` for `RED_HIGH` and `CLEAR` for `RED_LOW`. | **Accepted limited route.** Only this exact class can be explicitly registered; Rust owns limits transitions and command validation, while the Ruby call can request typed command callbacks. |
| Custom simulated target | `INST/lib/sim_inst.rb` updates telemetry for `COLLECT`/`CLEAR`, reads project data files, and owns a background panel thread. | **Bridge candidate, outside the initial procedure gate.** Its file/thread behavior is broader than the deterministic collect/clear contract; no parity claim until separately inventoried and tested. |
| Custom network interfaces | `EXAMPLE/lib/example_interface.rb` subclasses a TCP client interface; `TEMPLATED/lib/templated_interface.rb` starts a polling thread and sends commands. | **Bridge candidates, outside the initial procedure gate.** Network, thread, reconnect, and shutdown behavior need separate acceptance cases. |
| Limits-groups background task | `SYSTEM/lib/limits_groups.rb` evaluates telemetry and runs `Proc` callbacks that enable/disable a limits group. | **Bridge candidate, outside the initial procedure gate.** Treat as a server extension, not a procedure callback; require explicit lifecycle and ordering tests before support. |
| Data viewer component | `INST/lib/inst_dump_component.rb` subclasses a GUI data-viewer component and buffers formatted packet text. | **Unsupported in Phase 4.** This is a desktop/UI extension and belongs to later workbench migration. |
| Built-in codec/runtime behavior | Fixture references include named time/processor conversions and statistics/watermark processors; the Phase 2 Rust implementation already covers the accepted built-in subset. | **Rust-native where Phase 2 documents support.** Do not route these through Ruby merely because the legacy declaration names a Ruby class. |
| Generic Ruby conversion bodies | Table Manager fixture definitions contain generic write-conversion blocks. | **Bridge candidate only if a concrete runtime acceptance case requires execution.** The model currently preserves source; it does not execute arbitrary bodies. |

This leaves the bridge's first procedure milestone centered on the `INST`
procedure files and typed command/telemetry/check callbacks. It does not imply
support for every project library, desktop callback, or Ruby extension in the
fixture.

## Proposed acceptance inputs

These are observable expectations derived from the checked-in procedure and
target definitions; they are not yet Ruby-generated goldens:

1. **Collect utility:** Start with `INST HEALTH_STATUS COLLECTS == n`. Run
   `utilities/collect.rb` with `NORMAL`, duration `1`, and no clear. Expect one
   `INST COLLECT` command, successful `wait_check`, count `n + 1`, and telemetry
   values `COLLECT_TYPE == NORMAL` and `DURATION == 1`.
2. **Clear utility:** Start with a positive collect count. Run
   `utilities/clear.rb`. Expect one `INST CLEAR`, successful wait, and final
   count `0`.
3. **Callback sequence:** Run top-level `collect.rb` with a scripted callback
   provider returning a numeric `ask` result, a string `ask_string` result,
   one of the permitted `message_box` choices, and successful `prompt`
   acknowledgements. Expect the callback requests in source order, one NORMAL
   and one SPECIAL collect, the requested final clear, and final count `0`.
   This checks the IPC callback contract only; it does not claim a UI exists.
4. **Failure propagation:** Use a test-only procedure that emits output and
   then raises a known exception. Expect the output event before a failed run
   result with the procedure path/line and Ruby exception context; do not
   report completion or success.
5. **Accepted limits-response adapter:** Drive the example item to `RED_HIGH`
   and `RED_LOW` and verify the corresponding command requests (`COLLECT`
   NORMAL/5 and `CLEAR`) through the typed server boundary. Other limits states
   are no-ops. Directly invoking the checked-in Ruby method under the pinned
   COSMOS 4.5.2 image produced `cmd("INST", "COLLECT", {"TYPE":"NORMAL",
   "DURATION":5})` for `RED_HIGH`, `cmd_no_hazardous_check("INST", "CLEAR")`
   for `RED_LOW`, and no command for `YELLOW_HIGH`. The command methods were
   replaced with a recording sink, so this verifies the fixture method's
   behavior, not the Ruby peer, IPC, or typed server boundary.

Run procedure cases 1–4 against the pinned COSMOS 4.5.2 procedure runner when a
procedure-capable baseline is available. The current Phase 0 corpus does not
contain their results, so source-derived expectations must not be presented as
Ruby differential verification. Case 5 has only the limited method-level
reference result described above; its bridge-backed behavior remains unverified.

## Proposed opt-in and process policy

There is no bridge configuration in the repository today. The proposed
contract is a Rust-host-owned per-project bridge policy, not a new keyword in
legacy `system.txt` or `target.txt`:

- `enabled` defaults to `false`; neither project discovery nor environment
  variables implicitly enable Ruby.
- Opt-in names an explicit Ruby executable/runtime and the pinned
  COSMOS-compatible dependency environment. Ruby 2.5 is the baseline
  compatibility target documented for the corpus; exact executable and bundle
  requirements must be validated before launch. Do not silently use whichever
  `ruby` happens to be on `PATH`.
- The host resolves the project root and explicit library allowlist. Paths
  passed through host callbacks must canonicalize under approved roots;
  symlink/reparse-point escapes are rejected. The initial acceptance cases
  need no writes, so their write-root set is empty.
- Legacy COSMOS access declarations such as the demo target's
  `ALLOW_ACCESS ALL` are not bridge process permissions and must not widen the
  Rust-host policy.
- Launch as the invoking user without elevation, with an explicit working
  directory and a minimal environment. Do not forward credentials or arbitrary
  inherited environment variables.
- Bridge RPC exposes typed operations only; it must not provide a generic
  shell/process command. Unsupported capabilities and paths produce explicit
  denials.

These checks constrain Rust-mediated operations, not arbitrary Ruby code:
running a Ruby procedure under the same OS account does not prevent that code
from directly using Ruby file or process APIs. Treat project code as trusted
only after explicit opt-in and warning. Do not claim safe execution of
untrusted Ruby, or a full filesystem/process sandbox, until a separately
verified platform enforcement boundary is designed.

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

### Typed procedure model

The crate now separates `model` types from `ipc` wire types. The domain model
uses `cosmos_config::SourceLocation` for procedure definitions and diagnostics,
and defines run IDs, lifecycle states, controls, output, callbacks, callback
outcomes, and events without depending on Ruby, subprocesses, desktop types, or
Serde. The IPC module has its own DTOs and stable serialized tags; future
adapters must explicitly map between the two rather than serializing domain
types as an implicit Ruby contract.

The callback vocabulary covers the initial acceptance surface: typed input,
message box choices, prompt acknowledgement, command requests with explicit
range/hazard checks, telemetry reads, and wait/check expressions with an
optional timeout. A callback expression is data, not a shell command; a host
adapter must validate and dispatch it through a defined procedure/check API.

### Procedure dispatch and host capabilities

`cosmos-procedures::runner::ProcedureBridge` is the Rust-facing dispatcher.
Callers supply a typed `ProcedureDefinition` and named `ProcedureArgument`
values; the bridge validates source and procedure files under the canonical
project root and translates them into the version 2 `StartProcedure` request.
It generates stable run IDs, correlates start/control responses, validates
per-run event sequences and state transitions, and returns callback requests
and output/state/terminal events in the order received from the service.

`ProcedureCapabilityProvider` receives only the typed callback enum: input,
message box, prompt, command, telemetry, or wait/check. Its default behavior
returns an explicit unsupported-operation diagnostic. Returned values are
validated against the callback kind (including message-box choices and
numeric/string input constraints) before the response is sent. No arbitrary
shell, process, or generic filesystem callback is exposed; project file
operations are unsupported until a specific typed capability is designed and
accepted. The process-level `SessionPolicy` remains an additional service
policy input, not an OS sandbox.

Controls are sent as typed `Continue`, `Pause`, `Resume`, and `Stop` requests.
The host rejects pause/resume/continue requests that do not match its observed
run state; the peer must still implement cooperative safe points, manual-pause
semantics, and idempotent stop. Those effects cannot be confirmed until a Ruby
peer exists. Service failure events map their source location, error code,
message, and Ruby backtrace into `ProcedureDiagnostic`; failures are never
translated into successful completion.

### Limits-response adapter

The only extension class accepted by this work package is the fixture's
`example_limits_response.rb`. The allowlist key is the exact string from the
`LIMITS_RESPONSE` declaration (the filename in this fixture), not a globally
selectable Ruby constant. A host must register that key and source library
before bridge startup; the source file must also be in
`BridgeConfig.allowed_libraries`. The request carries the declaration string,
original arguments, declaration source location, and a typed context
containing target/packet/item, previous/current limits states, and value.

The host adapter should call `invoke_limits_response` for a changed transition
to `RED_HIGH` or `RED_LOW`. Other states and unchanged states are no-ops,
matching the fixture implementation. The Ruby method can request its `COLLECT`
or `CLEAR` operation only through the typed command callback and its existing
range/hazard-check flags. Its return value is preserved as a typed result;
Ruby exceptions and backtraces remain explicit response errors. The method is
bridge-ready, but no current server/app call site invokes it automatically:
`cosmos-server` remains bridge-agnostic, and the Ruby peer is still absent.
Custom conversions, processors, and interface classes remain unsupported
unless separately accepted and allowlisted.

### IPC contract version 2

The typed Rust wire schema is in `cosmos-procedures::ipc`. Transport framing is
implemented by `cosmos-procedures::process`:

- Each frame is UTF-8 JSON preceded by a four-byte unsigned big-endian byte
  length. The length excludes the prefix and must be between 1 and
  `MAX_FRAME_SIZE_BYTES` (1,048,576) before the receiver allocates or parses
  the body. Empty or oversized frames are rejected.
- The first framed exchange is `HostHello` / `ServiceHello`. The host advertises
  supported protocol versions and a session ID. The service selects the
  highest mutually supported version or sends `HandshakeRejected`; version 2
  is the only version defined now. No request is valid before a
  successful handshake.
- After the handshake, the host sends `ConfigureSession` with project-relative
  library/read/write roots and requires a matching `SessionConfigured`
  response before returning a running supervisor.
- Every later host and service envelope carries the selected protocol version.
  A mismatch terminates the protocol session; the host must not retry using an
  implicit or downgraded version.
- Procedure and diagnostic paths are UTF-8, project-relative paths with `/`
  separators. The host resolves and validates them against approved roots
  before use; absolute paths, traversal, and symlink/reparse-point escapes are
  rejected rather than normalized into an allowed path.
- Host request IDs are unique and monotonically increasing for a session.
  Each request receives exactly one accepted/rejected response with the same
  ID. Run IDs are opaque host-generated strings and remain stable for the run.
- Each service event has a per-run sequence starting at 1 and increasing by
  one. Callback IDs are unique within a run; each callback request receives
  exactly one host callback outcome. Events and callback requests may interleave
  with responses, but sequence order for a run is preserved.
- `StartProcedure` identifies the procedure and arguments. `ControlProcedure`
  carries `Continue`, `Pause`, `Resume`, or `Stop`; a response acknowledges
  acceptance, while subsequent state events report the effective state.
  `Continue` releases a manual pause, `Resume` releases a host-requested
  pause, and `Pause` takes effect at a cooperative procedure safe point.
  `Stop` is cooperative cancellation and is idempotent. `CallbackOutcome`
  represents a value, acknowledgement, cancellation, or explicit failure.
- Procedure output, terminal completion/failure, typed error codes, optional
  source locations, and Ruby backtraces cross the service-to-host event or
  response boundary. Failures are not encoded as successful responses.
- Callback values use tagged scalar/array/object forms. NaN and positive or
  negative infinity use explicit tagged values instead of non-standard JSON
  number tokens.
- `InvokeLimitsResponse` is the only extension request. It carries an exact
  class name, allowlisted library path, declared arguments, source location,
  and typed transition context; `LimitsResponseCompleted` carries its typed
  result. Runtime errors use the normal rejected-response boundary.
- Version 2 rejects unknown fields and unknown enum variants. A change to a
  required shape or enum requires a new protocol version; no unversioned
  additive compatibility is implied. Timeouts are host policy and cannot
  increase the frame-size limit.

The host launches only an explicitly configured executable and entrypoint,
without a shell and with inherited environment cleared. Both paths must be
absolute existing files outside the project root. It validates the runtime
through a timed `--version` probe and requires the `ruby` version marker.
Runtime version must match the configured major/minor pair and the service's
handshake report. `RUBYOPT` and `RUBYLIB` are rejected from the explicit
environment to prevent injecting startup code or load paths.

Stdout is reserved for framed protocol messages. A dedicated reader applies
the frame-size limit before allocating, and its 32-frame queue fails closed
when saturated. A writer thread has a one-frame bounded queue and per-write
timeout. Stderr is drained continuously while retaining only a 64 KiB tail.
`RubyCompatSupervisor::start` returns without probing or spawning when no
explicit `BridgeConfig` is supplied; `restart` and `shutdown` are owned by the
Rust supervisor.

Tests cover disabled startup, project-root and environment validation, Ruby
version parsing, frame bounds, and framing round trips. They do not yet exercise
a real service handshake or process shutdown because the Ruby peer is not
implemented. Runner tests cover value conversion, callback result validation,
request/run correlation, ordered event sequencing, and source-located failure
mapping. They do not prove execution of the checked-in Ruby procedures or
service-side policy enforcement. The supervisor owns the direct child process
only; it does not provide process-tree containment or an OS sandbox.

The Ruby service must enforce the session policy for its own operations; the
Rust supervisor cannot impose that policy on an unimplemented peer.

The host must not expose arbitrary shell commands or unrestricted filesystem
access through callbacks. The process boundary and policy are not by
themselves a security sandbox; platform enforcement beyond the documented
allowlists needs its own design and verification.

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

For the typed procedure model and IPC schema, run
`cargo test -p cosmos-procedures` from the repository root. Full Phase 4
verification uses:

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
