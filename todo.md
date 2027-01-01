# Phase 3 - Server, packet logs, replay, and JSON API

## 0. Create the Phase 3 plan

- [x] Replace the checklist with the Phase 3 server, packet-log, replay, and
  JSON API work packages.
- [x] Add `docs/cosmos-rust-port/phase3-server-logs-replay.md` with the target,
  current status, supported behavior, intentional differences, and verification
  commands.
- [x] Link the Phase 3 document from the documentation index.

## 1. Establish the server implementation boundary

- [x] Inventory the demo and install server configuration needed to start,
  route, stop, restart, and shut down the Rust server.
- [x] Inventory the existing command/telemetry API names, parameters, result
  shapes, event types, and error behavior represented by the Phase 0 corpus.
- [x] Inventory packet-log formats, binary metadata, record offsets, filenames,
  hashes, timestamps, configuration names, and host fields.
- [x] Inventory replay controls, seek behavior, timing modes, packet ordering,
  start/stop conditions, and expected end-of-file behavior.
- [x] Define public Rust API shapes for server state, interface state, routers,
  command and telemetry subscriptions, limits events, packet logs, replay state,
  and diagnostics.
- [x] Keep `cosmos-server`, `cosmos-replay`, and `cosmos-api` independent of
  desktop, UI, and procedure execution concerns.

## 2. Implement server state and orchestration

- [x] Implement a server coordinator with explicit starting, running, stopping,
  restarting, disconnected, failed, and stopped states.
- [x] Compose the Phase 1 project model, Phase 2 codec, and Phase 2 transport
  interfaces into typed runtime state.
- [x] Implement command routing from typed command requests through interface
  output and router targets.
- [x] Implement telemetry routing from interface input through decoding,
  conversions, counters, limits, stale state, and typed subscriptions.
- [x] Implement interface lifecycle ownership and propagate source-located
  interface, framing, timeout, reconnect, and shutdown diagnostics.
- [x] Implement background server tasks with bounded channels and defined
  backpressure, cancellation, disconnect, and restart behavior.
- [x] Preserve packet counts and received timestamps while avoiding duplicate
  packet delivery or lost subscriptions.
- [x] Add lifecycle tests for partial reads, send failures, interface
  reconnects, task cancellation, queue saturation, restart, and graceful
  shutdown.

## 3. Implement packet logs

- [x] Implement packet-log metadata and record types in `cosmos-replay`.
- [x] Implement the binary packet-log writer needed by the corpus fixture,
  including fixed timestamps and configuration/hostname metadata.
- [x] Implement packet-log rotation, filenames, append mode, close behavior,
  and path/error handling required by server configuration.
- [x] Implement packet-log readers with exact record offsets, packet boundaries,
  target/packet names, raw buffers, receive times, and ordered iteration.
- [x] Preserve packet log size and hash compatibility for representative
  fixture-backed records or document exact intentional differences.
- [x] Add source-located diagnostics for invalid paths, malformed records,
  unsupported log types, truncation, checksum/hash mismatch, and I/O failures.
- [x] Add unit and integration tests for empty, partial, duplicate, appended,
  and corrupted log files.

## 4. Implement replay

- [ ] Implement replay loading for packet-log and replay-sequence inputs.
- [ ] Implement replay position, seek, start, pause, resume, stop, speed, and
  end-of-file controls.
- [ ] Implement packet timing modes without wall-clock drift or duplicate
  delivery, including the fixed offsets in the replay golden fixture.
- [ ] Route replay packets through the same typed telemetry and limits state
  paths used for live interfaces.
- [ ] Implement replay command packet handling only where the corpus or server
  configuration requires it; keep UI controls outside this phase.
- [ ] Preserve packet ordering and received timestamps during replay.
- [ ] Add tests for seeking, pause/resume, end-of-file, malformed offsets,
  timestamp changes, queue saturation, and cancellation.

## 5. Implement limits events and router state

- [ ] Implement typed limits transitions and limits-event publication.
- [ ] Implement packet counters and item counters from server runtime state.
- [ ] Implement router state for command and telemetry routing, including
  duplicate delivery rules and disabled routes.
- [ ] Implement stale packet and stale item transitions after bounded inactivity.
- [ ] Add bounded limits, packet, and event queues with documented drop or
  backpressure behavior.
- [ ] Add tests comparing limits transitions and counters with the existing
  `limits_transitions.jsonl` corpus.

## 6. Implement the typed and JSON compatibility APIs

- [ ] Define the typed in-process API in `cosmos-api` for project, target,
  command, telemetry, interface, limits, log, replay, and server operations.
- [ ] Implement the JSON API request/response adapter with the names and shapes
  represented in `server_api_responses.jsonl`.
- [ ] Preserve existing target, command, and telemetry list and parameter
  response shapes.
- [ ] Implement JSON API error shapes, unknown names, malformed parameters,
  disconnected interfaces, and unsupported operations without success-shaped
  fallbacks.
- [ ] Implement typed server events and a JSON/event transport boundary for
  existing clients.
- [ ] Add request validation and source-located diagnostics where project
  model locations are available.
- [ ] Add focused positive and negative tests for command lists, parameter
  lists, telemetry lists and packets, and server lifecycle operations.

## 7. Add server, log, replay, and API acceptance coverage

- [ ] Add Rust corpus adapters that load the Phase 1 project model and execute
  Phase 3 server operations.
- [ ] Verify packet logs against `corpus/golden/packet_logs.jsonl`, including
  metadata, offsets, raw packets, timestamps, size, and hash.
- [ ] Verify replay sequences against `corpus/golden/replay_sequences.jsonl`,
  including offsets and packet ordering.
- [ ] Verify selected server API responses against
  `corpus/golden/server_api_responses.jsonl`.
- [ ] Compare Rust behavior with the pinned Ruby server and replay behavior
  where available through the existing differential harness.
- [ ] Add negative tests for malformed logs, invalid replay offsets,
  disconnected interfaces, queue cancellation, restart races, and invalid API
  requests.
- [ ] Reproduce baseline references with `phase0/run.ps1` after golden fixtures
  or expected server data change.

## 8. Document and close the Phase 3 gate

- [ ] Add `docs/cosmos-rust-port/phase3-server-logs-replay.md` with target,
  current status, modules, API behavior, supported packet-log/replay behavior,
  intentional differences, and verification commands.
- [ ] Link Phase 3 status from the documentation index.
- [ ] Update the roadmap status for Phase 3 after the exit gate passes.
- [ ] Update `corpus/README.md` for new Rust acceptance coverage or changed
  corpus semantics.
- [ ] Run formatting, workspace tests, Clippy, corpus validation, and Python
  validation:

  ```powershell
  cargo fmt --all -- --check
  cargo test --workspace --all-targets
  cargo clippy --workspace --all-targets -- -D warnings
  python scripts/validate-corpus.py
  python -m unittest discover -s scripts -p "test_*.py"
  ```

- [ ] Confirm the existing Rust JSON API clients receive compatible responses
  or document exact intentional differences.
- [ ] Confirm packet logs are readable and reproduce corpus metadata and packet
  records.
- [ ] Confirm replay position, timing, and packet ordering match the corpus.
- [ ] Confirm graceful shutdown and restart leave no interfaces or tasks
  running.
- [ ] Record unsupported server features and Ruby custom behavior as explicit
  future work, not a Phase 3 success fallback.

**Phase 3 exit:** Existing clients can use the Rust JSON API; replay and packet
logs match the compatibility corpus. Server, log, and replay behavior must have
source-located diagnostics and bounded, cancellation-safe task ownership.
