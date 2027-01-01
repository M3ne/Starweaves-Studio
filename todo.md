# Phase 4 - Ruby compatibility bridge

## 0. Create the Phase 4 plan

- [x] Replace the checklist with Phase 4 compatibility-bridge work packages.
- [x] Add `docs/cosmos-rust-port/phase4-ruby-compatibility-bridge.md` with the
  target, current status, boundaries, work sequence, and exit gate.
- [x] Link the Phase 4 document from the documentation index.

## 1. Establish the compatibility boundary and acceptance inputs

- [x] Inventory the demo fixture's five procedures and six Ruby extension or
  library files; note that the install fixture has no procedure source.
- [x] Classify procedure execution, interactive callbacks, custom limits
  responses, simulator/interface classes, server extensions, UI components,
  built-in processors/conversions, and generic Ruby conversion bodies.
- [x] Define representative collect, clear, callback-sequence, and exception
  acceptance inputs with observable expected results.
- [ ] Capture Ruby reference results for those cases when a
  procedure-capable pinned baseline is available. The current Phase 0 runner
  does not execute project procedures, so source-derived expectations are not
  differential verification. A separate direct invocation of the accepted
  limits-response fixture verified its command mapping in the pinned Ruby
  environment; procedure and peer-backed results remain open.
- [x] Define the proposed Rust-host opt-in policy, Ruby 2.5 compatibility
  target, executable/dependency validation, process environment, approved
  roots, and explicit limitations of application-level allowlists.
- [x] Keep Phase 4 procedure execution separate from Tauri/React and Qt tool
  replacement.

## 2. Define typed procedure and bridge contracts

- [x] Add source-located procedure definitions, run identifiers, lifecycle
  states, callback types, output, and diagnostics to `cosmos-procedures`.
- [x] Define the versioned IPC contract for startup/handshake, procedure
  requests, callbacks/events, responses, cancellation, and errors.
- [x] Specify message framing, correlation IDs, version mismatch behavior,
  bounded messages, and compatibility rules; implement bounded transport
  framing and process I/O.
- [x] Keep Rust procedure/server types independent of Ruby serialization,
  subprocess details, and desktop/UI types.

## 3. Implement opt-in bridge process ownership

- [x] Launch the Ruby compatibility process only when a `BridgeConfig` is
  explicitly supplied; disabled configuration does not probe or spawn Ruby.
- [x] Validate the configured executable, runtime version, project root, and
  allowed paths before launch; report missing or denied inputs explicitly.
- [x] Own startup, handshake/readiness, bounded framed I/O, timeout, shutdown,
  exit-status reporting, and restart behavior from Rust.
- [x] Canonicalize allowlisted libraries/read/write roots and pass a
  project-relative `SessionPolicy` to the service; do not treat this policy as
  an OS sandbox or grant arbitrary frontend shell/process access.
- [ ] Enforce the policy in the Ruby service and every host-mediated
  file/capability callback after those handlers exist.
- [x] Return explicit diagnostics for protocol errors, process failures,
  unsupported features, and denied operations.
- [ ] Verify successful and failed handshake, timeout, shutdown, and restart
  behavior end-to-end when the Ruby peer service is implemented.

## 4. Execute representative procedures and callbacks

- [x] Add typed Rust dispatch for selected project procedure definitions and
  arguments; end-to-end execution remains unverified until the Ruby peer exists.
- [x] Deliver correlated responses, callbacks, and lifecycle/output events to
  Rust consumers with stable run IDs and contiguous per-run event sequences.
- [ ] Verify and complete run, continue, pause, resume, and stop behavior in the
  Ruby peer; Rust validates applicable state and sends typed control requests.
- [x] Define callback access through typed command, telemetry, wait/check, and
  interaction operations; do not expose generic shell or filesystem calls.
- [x] Preserve source locations and Ruby backtraces in typed failure
  diagnostics without success-shaped fallbacks.

## 5. Integrate accepted Ruby extension points

- [x] Add an explicit allowlisted route for the inventoried
  `example_limits_response.rb`; do not automatically enable other conversions,
  processors, or interface classes.
- [x] Preserve the limits-response class name, library path, arguments, source
  location, transition context, runtime result, and typed errors across IPC.
- [x] Reject unallowlisted response classes explicitly; keep unsupported named
  conversions, processors, and interface classes from silently using defaults.
- [x] Keep extension IPC and dispatch in `cosmos-procedures`; leave
  `cosmos-codec`, `cosmos-server`, and `cosmos-transport` bridge-agnostic.

## 6. Verify bridge behavior and document compatibility

- [ ] Add protocol and lifecycle tests for opt-in/opt-out, version mismatch,
  malformed messages, bounded output, timeout, cancellation, crash, and restart.
- [ ] Add end-to-end tests for representative procedures, callbacks, extension
  calls, denied libraries, and denied paths.
- [ ] Verify that bridge-disabled projects run without Ruby and that bridge
  failures remain explicit and source-located.
- [ ] Compare accepted behavior with the pinned reference and document exact
  intentional differences and unsupported Ruby features.
- [ ] Confirm bridge behavior does not alter project files or access paths
  outside the approved capability policy.
- [x] Run formatting, workspace tests, Clippy, corpus validation, and Python
  validation:

  ```powershell
  cargo fmt --all -- --check
  cargo test --workspace --all-targets
  cargo clippy --workspace --all-targets -- -D warnings
  python scripts/validate-corpus.py
  python -m unittest discover -s scripts -p "test_*.py"
  ```

- [ ] Record the temporary Ruby runtime dependency and removal criteria; do not
  claim the final no-Ruby release gate has passed.

**Phase 4 exit:** Representative existing project procedures run through an
explicitly enabled, versioned Ruby bridge. Procedure callbacks and failures
cross a typed contract with bounded process ownership, approved capabilities,
and explicit diagnostics. Projects with the bridge disabled do not start or
implicitly require Ruby, and unsupported features are documented.
