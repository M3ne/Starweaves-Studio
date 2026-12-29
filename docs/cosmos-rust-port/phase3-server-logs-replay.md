# Phase 3: server, packet logs, replay, and JSON API

## Goal

Replace the command/telemetry server core in Rust while preserving observable
behavior for existing clients. Phase 3 owns server orchestration and typed
runtime state, bounded background-task ownership, packet logging, replay,
limits-event delivery, and JSON API compatibility.

This phase builds on the supported Phase 1 configuration/model and Phase 2
codec/transport implementations. It does not replace the desktop workbench or
implement procedure execution; those remain Phase 4 and later work.

## Exit gate

Phase 3 closes when:

- existing clients can use the Rust JSON API for the corpus-backed operation set;
- packet logs and replay sequences match the pinned compatibility corpus;
- live and replay packets use the same typed telemetry, limits, counters, and
  server state paths;
- server lifecycle, queue, I/O, and replay failures produce source-located
  diagnostics;
- backpressure and cancellation are bounded and tested; and
- workspace, corpus, and Python validation pass.

## Current status

**Planning status:** Open. The implementation crates are currently placeholders:

- `cosmos-server/src/lib.rs` is a boundary comment for server orchestration.
- `cosmos-replay/src/lib.rs` is a boundary comment for packet-log and replay
  behavior.
- `cosmos-api/src/lib.rs` is a boundary comment for typed local APIs and JSON
  compatibility APIs.
- `cosmos-procedures` remains separate and is not a Phase 3 implementation
  dependency.
- `cosmos-desktop` remains separate and is not required for server gate testing.

Phase 0 already provides ready golden categories for:

- `corpus/golden/packet_logs.jsonl`
- `corpus/golden/replay_sequences.jsonl`
- `corpus/golden/server_api_responses.jsonl`

The Phase 2 Rust implementation provides typed packet, codec, conversion,
limits, interface, protocol, and transport foundations. Phase 3 must compose
those capabilities instead of reimplementing wire behavior or UI-specific state.

## Target modules

### `cosmos-server`

`cosmos-server` owns the command/telemetry runtime:

- project and runtime server state;
- explicit start, stop, restart, and graceful-shutdown transitions;
- one owned task per interface or router;
- command routing and telemetry fan-out;
- limits-event and stale-state delivery;
- packet counters and item counters;
- bounded packet, limits, log, and event queues;
- cancellation and backpressure policies; and
- source-located orchestration diagnostics.

The server should expose typed operations rather than raw UI or HTTP structures.
All live and replay telemetry should pass through typed packet objects.

### `cosmos-replay`

`cosmos-replay` owns persisted packet records and replay state:

- packet-log metadata and record types;
- binary reader/writer behavior;
- log offsets and packet boundaries;
- filename, append, rotation, close, and I/O behavior;
- replay position and seek controls;
- replay timing and packet ordering;
- pause, resume, stop, and end-of-file behavior; and
- replay routing into server/runtime state.

Packet-log and replay behavior should be independent of the desktop host.

### `cosmos-api`

`cosmos-api` owns compatibility boundaries:

- a typed in-process Rust API;
- a JSON request/response adapter for existing clients;
- request and parameter validation;
- stable response names and shapes;
- typed server events;
- compatibility errors and source-located project diagnostics; and
- JSON transport only in this adapter, not in server/domain crates.

The API must preserve request names and response shapes represented by the Phase
0 server corpus. It must not silently substitute success for invalid parameters,
unsupported operations, or disconnected runtime state.

## Packet-log target

The packet-log implementation should represent and preserve the metadata in the
Phase 0 fixture:

- fixture and configuration name;
- hostname;
- log type;
- binary filename;
- record size and SHA-256;
- target and packet names;
- raw packet buffers;
- receive timestamps; and
- ordered record offsets.

The Rust reader/writer should preserve exact packet boundaries. Intentional
differences between the pinned Ruby log format and Rust behavior must identify
the exact metadata or byte field affected.

## Replay target

Replay should load packet logs or replay sequences and publish packets in the
recorded order. Replay controls must be deterministic:

- seek to an exact sequence or byte offset;
- preserve fixed timestamps or apply a selected timing mode;
- pause and resume without duplicate delivery;
- stop and reach end-of-file without blocking task shutdown;
- expose queue/backpressure behavior to the server; and
- route replayed packets through the normal telemetry and limits paths.

Replay state should remain independent of UI controls. UI seek buttons and
speed controls can later call the typed replay API.

## JSON API target

The initial compatibility set should be defined from
`corpus/golden/server_api_responses.jsonl`, including the names exercised by
the corpus:

- target discovery;
- command and telemetry packet lists;
- command parameter lists;
- telemetry item lists;
- telemetry packet values;
- limits and received metadata; and
- server lifecycle or event operations if represented by later corpus additions.

Other COSMOS API names remain in scope only if a fixture or differential case
requires them. Custom Ruby procedure calls and arbitrary server extension
execution are Phase 4 concerns.

## Implementation sequence

1. Define server, replay, log, and API public types and diagnostics.
2. Add packet-log metadata/reader/writer tests against the binary fixture.
3. Implement replay loading, seek, timing, and typed packet delivery.
4. Implement server coordinator state and interface/codec composition.
5. Implement bounded limits, packet, and event queues.
6. Implement typed API operations and the JSON compatibility adapter.
7. Run corpus adapters and differential comparisons.
8. Close the gate only after lifecycle and shutdown tests pass.

## Negative behavior and compatibility gaps

Phase 3 must diagnose rather than silently recover from:

- malformed or truncated packet logs;
- invalid replay offsets or timestamps;
- missing target or packet definitions;
- invalid command or telemetry API parameters;
- disconnected or failed interfaces;
- queue saturation policy violations;
- task cancellation or restart races;
- unsupported log types or server operations; and
- I/O, permission, and path failures.

The phase does not implement:

- arbitrary Ruby procedure execution;
- the opt-in Ruby compatibility process;
- procedure/test runner behavior;
- Tauri or React desktop integration;
- Qt replacement;
- custom Ruby server extension loading; or
- dynamic XTCE layouts deferred from earlier phases.

## Verification

Run from the repository root:

```powershell
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
python scripts/validate-corpus.py
python -m unittest discover -s scripts -p "test_*.py"
```

For corpus regeneration or a Ruby golden refresh, use the pinned baseline:

```powershell
powershell -ExecutionPolicy Bypass -File .\phase0\run.ps1
```

The existing differential harness is the preferred comparison mechanism for
fixture-backed Ruby/Rust behavior. Each server, log, replay, or API adapter
should emit only normalized fields that are part of the approved contract.
