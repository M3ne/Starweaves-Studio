# Phase 2 - Codec and live transport

## 0. Create the Phase 2 plan

- [x] Replace the checklist with the Phase 2 codec and live transport work
  packages.
- [x] Add the Phase 2 target and current-status document.
- [x] Link the Phase 2 document from the documentation index.

## 1. Establish the implementation boundary

- [x] Review the Phase 1 packet model and the public fields that Phase 2 codec
  code will consume.
- [x] Inventory COSMOS fixed, length, terminated, CRC, override, ignore,
  TCP/IP, UDP, serial, and stream behavior required by the Phase 0 corpus.
- [x] Inventory conversion, processor, limits, counter, and packet-time behavior
  used by the demo and install fixtures.
- [x] Record which Ruby runtime behaviors can be reproduced directly in Rust,
  which require a compatibility bridge, and which are intentionally unsupported.
- [x] Define the public Phase 2 API shapes for packet values, encoded packets,
  decoded packets, interface state, protocol state, and diagnostics.
- [x] Add crate dependencies only where a concrete implementation or test
  requires them; keep `cosmos-codec` independent of desktop and server concerns.

## 2. Implement bit and byte codec primitives

- [x] Add source-free bit-buffer helpers for exact length, offset, overflow,
  truncation, and remaining-bit checks.
- [x] Implement packet byte-order handling for `BIG_ENDIAN` and `LITTLE_ENDIAN`.
- [x] Implement item byte-order overrides independently of packet byte order.
- [x] Implement unsigned integer, signed integer, 32-bit float, 64-bit float,
  fixed string, block, array, and derived item encoding or decoding as required
  by the model.
- [ ] Validate command parameters before writing, including required fields,
  minimum and maximum constraints, states, overflow rules, and item widths.
- [ ] Implement default-value, state, and symbolic parameter resolution without
  mutating the source packet model.
- [x] Preserve source-located errors for invalid parameter values and layout
  failures instead of silently truncating or padding.
- [x] Add focused unit tests for boundary values, mixed byte orders, arrays,
  little-endian floats, signed integers, and invalid buffer lengths.

## 3. Implement command and telemetry packet operations

- [x] Build command buffers from `PacketDefinition` and item definitions.
- [x] Return complete command metadata and the exact encoded buffer expected by
  `corpus/golden/command_bytes.jsonl`.
- [x] Decode telemetry buffers into typed item values and raw packet metadata.
- [x] Apply item and packet offsets, array lengths, fixed strings, block fields,
  and duplicate-item replacement semantics.
- [x] Preserve packet counts, received counts, receive time, and packet time
  fields with the model data available in Phase 2.
- [x] Produce source-located diagnostics for unsupported layouts or runtime
  values instead of partial decoded packets.
- [x] Add Rust golden tests for the command and decoded-telemetry corpus cases.
- [x] Compare exact Ruby-generated command buffers and normalized decoded values
  for the demo fixture; document any proven floating-point or intentional
  compatibility differences.

## 4. Port conversion behavior

- [x] Implement polynomial read and write conversion evaluation using the model's
  coefficients.
- [x] Implement segmented read and write conversion evaluation for supported
  segment forms.
- [x] Implement built-in named conversions represented by the Phase 1 model,
  including only behavior that can be reproduced deterministically in Rust.
- [x] Implement generic and custom named conversion execution boundaries
  explicitly; do not execute arbitrary Ruby strings or fabricate class state.
- [x] Apply conversion overrides consistently to command writes and telemetry
  reads.
- [x] Reuse existing model locations and source statements when conversion
  execution fails.
- [x] Add boundary and malformed-conversion tests, including coefficients,
  segment gaps, overflow, and non-finite values.
- [x] Compare supported conversion results against Ruby golden/model fixtures.

## 5. Port packet processors, limits, and counters

- [x] Implement read and write processor dispatch for supported built-in
  processor names and arguments.
- [x] Implement packet counters and item counters from the model and runtime
  packet state.
- [x] Implement limits evaluation for blue, green, yellow, red, persistence,
  disabled sets, and enabled/disabled state.
- [x] Implement limits groups and limits response dispatch only for behavior that
  can be represented in Rust without executing custom Ruby classes.
- [x] Preserve limits state transitions, stale state, and current item values
  for telemetry consumers.
- [x] Add focused tests for thresholds, persistence, thresholds outside the
  Rust numeric range, groups, and state transitions.
- [x] Add Rust golden tests that reproduce
  `corpus/golden/limits_transitions.jsonl`.
- [x] Document unsupported custom processor, limits-response, and Ruby-class
  behavior as explicit compatibility gaps.

## 6. Implement transport and protocol abstractions

- [x] Add transport traits for TCP/IP, UDP, serial, and in-memory/stream
  interfaces with typed lifecycle and I/O operations.
- [x] Define connection states, start, stop, reconnect, send, receive, timeout,
  and shutdown behavior.
- [x] Implement fixed-length and length-based protocol framing.
- [x] Implement terminated protocol framing and line or delimiter edge cases.
- [x] Implement CRC and checksum framing for the supported fixture subset.
- [x] Implement override and ignore protocol behavior needed by the demo
  interfaces.
- [x] Compose protocol wrappers in a deterministic order and retain protocol
  state across partial reads and writes.
- [x] Preserve packet boundaries and avoid silent truncation, dropped bytes, or
  blocking cleanup.
- [x] Add unit and integration tests using in-memory transports before adding
  OS-specific TCP, UDP, or serial backends.
- [ ] Add source-located interface and protocol diagnostics where configuration
  can provide a source location.

## 7. Implement live interface lifecycle

- [ ] Define interface, router, and stream traits behind the
  `cosmos-transport` crate.
- [ ] Implement start, connect, read, write, disconnect, reconnect, stop, and
  graceful-shutdown transitions.
- [ ] Add bounded receive/send queues and cancellation-safe task shutdown.
- [ ] Add timeout and error-policy configuration with no success-shaped
  fallback on invalid state.
- [ ] Ensure telemetry input and command output are routed through typed packet
  objects rather than raw UI or server-specific structures.
- [ ] Add lifecycle tests for partial data, timeouts, reconnects, disconnects,
  and cancellation.
- [ ] Keep server orchestration and API routing out of this phase unless a
  transport test needs a minimal local harness.

## 8. Add acceptance and differential coverage

- [ ] Add corpus adapters or test helpers that load the Phase 1 project model
  and execute Phase 2 codec operations.
- [ ] Verify command bytes, decoded telemetry, limits transitions, and supported
  conversion cases against Ruby golden files.
- [ ] Add negative tests for malformed packets, unsupported layouts, invalid
  values, I/O failures, protocol residue, and queue cancellation.
- [ ] Use the existing differential harness for selected Ruby/Rust command
  templates and fixtures.
- [ ] Keep packet-log and replay acceptance deferred to the Phase 3 exit gate
  unless implementation work can be clearly isolated and already required by
  Phase 2 tests.
- [ ] Reproduce baseline references with `phase0/run.ps1` after golden fixtures
  or expected model data change.

## 9. Document and close the Phase 2 gate

- [x] Add `docs/cosmos-rust-port/phase2-codec-live-transport.md` with target,
  current status, supported behavior, intentional differences, and verification
  commands.
- [x] Link Phase 2 status from the documentation index.
- [ ] Update `corpus/README.md` only for new Rust acceptance coverage or changed
  corpus semantics.
- [ ] Update the roadmap status for Phase 2 after the exit gate passes.
- [ ] Run formatting, workspace tests, Clippy, corpus validation, and Python
  validation:

  ```powershell
  cargo fmt --all -- --check
  cargo test --workspace --all-targets
  cargo clippy --workspace --all-targets -- -D warnings
  python scripts/validate-corpus.py
  python -m unittest discover -s scripts -p "test_*.py"
  ```

- [ ] Confirm command bytes and decoded telemetry pass the corpus with no
  unexplained differences.
- [ ] Confirm limits transitions pass the corpus or are explicitly documented
  with exact intentional differences.
- [ ] Confirm live transport tests cover TCP, UDP, serial, stream, and protocol
  lifecycle behavior represented by the scope.
- [ ] Record remaining unsupported XTCE runtime layouts and Ruby custom class
  behavior as explicit future work, not a Phase 2 success fallback.

**Phase 2 exit:** Command and telemetry wire behavior, supported conversions,
limits/counters, and live transport lifecycle match the Phase 0 compatibility
corpus or have documented, source-located, deliberate differences. Packet logs,
replay, server APIs, and desktop UI remain outside this phase.
