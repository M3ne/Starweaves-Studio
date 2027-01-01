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

**Gate status:** Closed for the fixture-backed server, packet-log, replay, and
JSON API subset. Implementation and acceptance coverage are present in
`cosmos-server`, `cosmos-replay`, and `cosmos-api`. Arbitrary Ruby server
extensions, procedure execution, Tauri/React desktop integration, Qt, and the
Phase 4 compatibility bridge remain outside this gate.
- `cosmos-server` now provides `ServerCoordinator`, explicit server states,
  typed interface ownership, command routing, telemetry runtime update, router
  state, bounded server events, stale packet state, limits and processor
  evaluation hooks, polling, restart, cancellation, and graceful shutdown.
  Focused crate tests cover queue overflow, lifecycle transitions, missing
  project/model failures, routing, stale state, interface send overflow,
  receive polling, restart, and shutdown.
- `cosmos-replay` now provides COSMOS4 packet-log metadata and record types,
  create/append/close writers, cycle-size enforcement, a binary reader,
  exact record offsets, SHA-256 and size summaries, and source-located
  malformed/truncated/I/O diagnostics. Five packet-log tests cover the pinned
  764-byte golden fixture, header/record layout, append behavior, truncation,
  corrupt headers, cycle limits, and received-time validation.
- Replay now provides typed ready/running/paused/stopped/end-of-file/failed
  state, recorded/immediate/fixed-speed timing, offset and index seeking,
  bounded packet delivery, start/pause/resume/stop/cancel commands, and
  end-of-file behavior. Replay packets preserve their record, offset, index,
  received timestamp, and calculated delivery delay. Focused tests cover the
  pinned `[128, 340]` replay offsets and packet order, pause/resume, seek,
  invalid offsets/indices/speed, queue overflow, cancellation, and EOF.
- `cosmos-server` accepts replay packets through `poll_replay`: telemetry logs
  route through `process_telemetry` and the normal runtime/counter/limits path;
  command logs route raw buffers through configured interface routes.
- `cosmos-server` now publishes typed `LimitsTransition` events when item limits
  change, tracks packet and item counters, marks packet/item runtime stale,
  exposes enabled and duplicate-delivery router state, and applies backpressure
  to a bounded event queue. Server tests cover replay counters, stale items,
  limits/runtime events, router disabling/deduplication, and queue overflow.
- `cosmos-api` now provides typed target, command, telemetry, parameter, item,
  packet, server state, and lifecycle operations. The JSON adapter dispatches
  the Phase 0 names and preserves Ruby-compatible positional array shapes for
  command/telemetry lists, parameters, item lists, and packet rows. Unknown
  methods, missing arguments, invalid hex buffers, unknown targets/packets,
  and unattached server state return explicit API diagnostics. Six API tests
  cover typed lists, golden telemetry decoding, JSON dispatch, lifecycle,
  unknown targets/packets, and source-located errors.
- Phase 3 acceptance integration tests in `cosmos-api/tests/phase3_acceptance.rs`
  compare packet-log metadata, size, SHA-256, record offsets/buffers/timestamps,
  replay sequence offsets/order, server API list/parameter/item shapes, and
  lifecycle behavior against the pinned corpus.

## Established implementation boundary

### Project and server configuration

The demo fixture defines listen/connect hosts and ports for the CTS API,
preidentified packet stream, command router, replay API, and DART endpoints.
It also defines log and output paths and default packet-log writer/reader
class names. The command/telemetry server configuration declares interfaces,
target-specific interface loading, a system interface, routers, routing
memberships, protocol selection, packet-log writer settings, and logging modes.
The Rust server boundary is to consume resolved project/model configuration and
start or stop typed interface/router objects; it must not execute Ruby
configuration classes or arbitrary server extension code.

The install fixture uses the same server/configuration data model with its own
target set and project paths. Server startup and replay behavior must therefore
be data-driven and must not hard-code demo target names or paths.

### API shape inventory

The Phase 0 server API golden data establishes the initial compatibility subset:

- `get_target_list`;
- `get_cmd_list`;
- `get_tlm_list`;
- `get_cmd_param_list`;
- `get_tlm_item_list`; and
- `get_tlm_packet`.

`cosmos-api` will expose these operations through a typed Rust API and a JSON
adapter preserving the listed operation names, parameters, array shapes, state
values, limits states, units, and null fields represented by the golden record.
Additional API names are in scope only when fixture-backed or explicitly
accepted by a differential case.

### Packet-log and replay inventory

The ready packet-log golden record establishes the following fields:

- fixture and configuration name;
- log type;
- hostname;
- binary filename;
- byte size and SHA-256;
- target/packet identity;
- raw packet buffers;
- receive timestamps; and
- ordered packet sequence.

The replay golden record establishes sequence offsets, raw packet buffers,
packet receive timestamps, and two ordered packets. Replay delivery must
preserve those offsets and packet order while applying only an explicitly
selected timing policy.

### Existing Rust type boundaries

`cosmos-codec` already provides `PacketIdentity`, `PacketValueSet`,
`PacketRuntimeMetadata`, `PacketRuntimeState`, `EncodedPacket`,
`DecodedPacket`, and limits/item/processor runtime state. The server will compose
these types rather than creating parallel wire or telemetry representations.

`cosmos-transport` already provides connection state, interface configuration,
interface lifecycle/queue behavior, interface and router traits, transport
commands/events, protocol state, and bounded queues. The server will own
interfaces and routers behind these boundaries; it must not make the transport
crate depend on server or JSON API types.

### Dependency boundary

No implementation dependencies are added during boundary establishment.
Concrete server dependencies will be added only after a design or test requires
them. The dependency direction remains:

- `cosmos-server` depends inward on `cosmos-model`, `cosmos-codec`, and
  `cosmos-transport`;
- `cosmos-replay` depends on shared packet/runtime types and file I/O only;
- `cosmos-api` adapts typed server/replay operations and project data without
  owning server tasks or transport implementations;
- `cosmos-desktop`, UI, and procedure crates remain outside Phase 3 internals.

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

## Phase 3 exit

The closure criteria are verified:

- packet-log metadata and records match the pinned fixture, including the
  764-byte size and SHA-256;
- replay sequence offsets and packet order match `[128, 340]`;
- selected target, command, telemetry, parameter, item, and packet JSON shapes
  match the Phase 0 server API golden;
- server lifecycle, limits, counters, stale state, routing, cancellation,
  restart, shutdown, and queue backpressure are covered by Rust tests;
- source-located errors cover malformed logs, replay offsets, API requests,
  interface state, queue saturation, and unsupported operations; and
- formatting, workspace tests, Clippy, corpus validation, and Python validation
  pass.

The original gate excludes arbitrary Ruby procedure/server extension execution,
the Ruby compatibility bridge, Tauri/React desktop integration, Qt, and
dynamic XTCE layouts. These remain explicit future work rather than omitted
Phase 3 success claims.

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
