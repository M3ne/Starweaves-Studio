# Target architecture

## High-level design

```text
VSCode-style React workbench
          |
          | typed Tauri commands/events
          v
Rust desktop host (Tauri)
          |
          +-- project/configuration service
          +-- command/telemetry server
          +-- interface and protocol runtime
          +-- replay and packet-log service
          +-- procedure/test runner
          +-- process/workspace service
          |
          v
live targets, simulators, replay files, and project files
```

The frontend does not own domain logic. It renders state and sends typed
requests to the Rust host.

## Rust workspace

Create a workspace in the COSMOS repository with these crates:

| Crate | Responsibility |
| --- | --- |
| `cosmos-config` | Project discovery, system/target/tool parsing, diagnostics |
| `cosmos-model` | Targets, commands, telemetry, limits, conversions |
| `cosmos-codec` | Packet identification, extraction, encoding, validation |
| `cosmos-transport` | TCP, UDP, serial, streams, and protocol traits |
| `cosmos-server` | Command/telemetry server orchestration and state |
| `cosmos-replay` | Packet log readers, replay timing, and seek controls |
| `cosmos-api` | Typed local API, JSON compatibility API, events |
| `cosmos-procedures` | Procedure model, test execution, diagnostics |
| `cosmos-desktop` | Tauri commands, events, process, workspace integration |
| `cosmos-ui` | React/TypeScript workbench source |

Crates should depend inward toward `cosmos-model` and `cosmos-config`. The
desktop host and UI must not be imported by domain crates.

## Configuration model

The Rust parser should preserve the existing text syntax and error semantics.
Use a two-stage parser:

1. Lex and parse text into a syntax tree with source locations.
2. Resolve keywords into typed configuration objects.

The syntax tree enables editor diagnostics, go-to-definition, hover help, and
structured configuration editing. The parser must not silently accept unknown
keywords or malformed values.

## Core domain model

Use immutable definitions and explicit runtime state:

- Packet definitions are immutable after project load.
- Runtime values, limits state, counters, and timestamps are mutable state.
- Command and telemetry operations return typed errors.
- Numeric conversions use exact rules and explicit overflow behavior.
- Byte order, signedness, bit offsets, and endianness are represented in the
  model rather than inferred at call sites.

## Async server

Use Tokio tasks with explicit ownership:

- One task per interface or router.
- One server coordinator for command/telemetry state.
- Bounded channels for packet, limits, log, and server events.
- Backpressure behavior that is documented and tested.
- Graceful shutdown and deterministic cleanup.

The server must expose both:

- A typed in-process Rust API.
- A JSON compatibility API for existing tools and external clients.

The JSON API should preserve request names, parameters, response shapes, and
error codes during migration.

## Process and procedure boundary

The final runtime should not require Ruby. During migration:

- A temporary `ruby-compat` service may execute existing project procedures.
- It is enabled only by an explicit project setting.
- Its process is isolated and communicates over a versioned IPC contract.
- It is excluded from the final release and removed after procedure migration.

The long-term procedure language should be a Rust-native test/procedure
runtime, with a documented migration path for Ruby procedures. Do not assume
that arbitrary Ruby code can be translated automatically.

## UI host

Tauri owns the native window, process lifecycle, filesystem permissions,
security capabilities, and typed IPC. React owns presentation and interaction
state.

The frontend must use a small, versioned command/event contract generated from
Rust types. It must not call arbitrary shell commands or read arbitrary paths.
