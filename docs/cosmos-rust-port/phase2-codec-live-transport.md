# Phase 2: codec and live transport

## Goal and status

Phase 2 is the first runtime behavior phase of the Rust port. It consumes the
source-located packet and project models produced by Phase 1 and reproduces
COSMOS 4.5.2 command/telemetry wire behavior.

The target behavior includes:

- exact command packet construction and validation;
- exact telemetry buffer identification and item decoding;
- supported conversion, processor, limits, counter, and packet-state behavior;
- fixed, length, terminated, CRC, override, and ignore protocol framing;
- TCP/IP, UDP, serial, stream, and in-memory transport abstractions;
- interface startup, connection, reconnect, shutdown, and error handling; and
- differential comparison with the pinned Ruby 2.5 golden corpus.

Phase 2 does not implement server orchestration, JSON API routing, packet logs,
replay persistence, procedures, or the desktop workbench. Those remain Phase 3,
Phase 4, and Phase 5 work.

**Current status:** Phase 2 is complete for the fixture-backed core scope.
Bit/byte primitives, command/telemetry operations, parameter validation/default
resolution, supported conversion evaluation, limits/processors, transport/
protocol abstractions, source-located configuration diagnostics, and lifecycle
coordination are implemented.
The compatibility artifacts for command bytes, decoded telemetry, and limits
transitions already exist. Command/telemetry operations and transport
implementations are partially implemented: command golden cases, a demo
telemetry decode case, polynomial/segmented conversions, Unix named conversions,
limits transitions, statistics/watermark processors, limits groups, counters,
and stale-state diagnostics pass. Transport traits, TCP/UDP backends, in-memory
streams, fixed/length/terminated/CRC/override/ignore protocols, and protocol
chains have implementation and unit coverage. Custom Ruby execution, serial
hardware backends remain open. Source-located interface/protocol configuration
diagnostics are implemented. Live
interface lifecycle coordination is implemented with bounded queues,
cancellation, reconnect limits, timeout handling, and graceful shutdown.

## Phase 1 packet-model review

The Phase 2 implementation should consume the public model as data and should
not reparse packet configuration files at runtime. The primary project entry
point is `load_project_model(root)`, which returns a `ProjectModelLoad` with an
optional `ProjectModel` and source-located diagnostics.

The main model fields are:

| Type | Phase 2-relevant fields | Review result |
| --- | --- | --- |
| `ProjectModel` | `targets`, `packets`, `limits_groups` | Provides the effective packet set and limits-group membership. Codec use should select packets by target/name and must not mutate the model. |
| `TargetModel` | `packets` | Supplies the target-scoped packet definitions. |
| `PacketDefinition` | `target`, `name`, `kind`, `byte_order`, `items`, `length_bits`, `allow_short`, `disabled`, `processors`, `location` | Defines the packet identity and fixed layout. `location` and `source_statements` identify source declarations; runtime packet state belongs outside this immutable definition. |
| `ItemDefinition` | `name`, `bit_offset`, `bit_size`, `data_type`, `byte_order`, `kind`, `array_size_bits`, `array_length`, `constraints`, `states`, `limits`, `conversions`, `units`, `required`, `overflow`, `overlap`, `location`, `origin` | Supplies the raw layout and model semantics needed for encode/decode. Array fields distinguish signed source size from element count. |
| `ValueConstraints` | `minimum`, `maximum`, `default_value`, `default_value_quoted` | Supports command validation and default resolution. The companion location fields should be used for source-located failures. |
| `StateDefinition` | `name`, `value`, `color`, `hazardous`, `location` | Supports command state resolution and state metadata. |
| `LimitSetDefinition` | `name`, `persistence`, `enabled`, `thresholds`, `location` | Supplies limits behavior. `thresholds` is normalized numeric text; runtime state remains separate. |
| `LimitsResponseDefinition` | `class_name`, `arguments`, `location` | Represents a custom limits response declaration. Rust core execution is not inferred from this field. |
| `ProcessorDefinition` | `name`, `class_name`, `arguments`, `location` | Represents packet processors. The codec may implement supported built-ins but must not instantiate arbitrary Ruby classes. |
| `ConversionDefinition` | polynomial coefficients, named class/arguments, segmented arguments, locations | Supplies deterministic conversion declarations and the boundary for unsupported custom execution. |
| `Units`, `NumericConstraint` | name/abbreviation and resolved integer/float constants | Supports metadata and supported symbol resolution. |
| `PacketOverride` | target, packet, item, statement, generic block | Records effective override declarations. Applied model fields should be consumed; source data can remain available for diagnostics. |
| `LimitsGroup`/`LimitsGroupItem` | normalized names and item target/packet/item references | Supports limits-group lookup, with locations preserved for diagnostics. |

Layout-related fields have the following codec rules:

- `PacketDefinition.byte_order` is the packet default.
- `ItemDefinition.byte_order` overrides the packet default for that item.
- `ItemDefinition.bit_size` is the fixed/raw item width; `array_size_bits` and
  `array_length` describe array layouts when present.
- `ItemDefinition.data_type` determines raw integer, float, string, block,
  derived, and array handling.
- `ItemKind` distinguishes items and parameters from array forms.
- `PacketDefinition.length_bits` is already the effective packet length after
  Phase 1 layout processing.
- `origin` identifies source and generated model entries, but codec operation
  must use layout and metadata fields rather than origin alone.

The public project and packet parsers are also useful boundaries:

- `parse_packet_file` and `parse_packet_file_resolved` return standalone packet,
  override, and diagnostic data for focused codec fixtures.
- `resolve_numeric_constraint` resolves supported `MIN`, `MAX`, integer, and
  float values; unsupported widths and types return a string error rather than
  a silently coerced value.
- `ProjectModelLoad.diagnostics` and every phase-supported model object preserve
  `SourceLocation`; codec errors should attach these locations where the
  operation originates in a packet/item declaration.

This review establishes the following implementation constraints:

1. The codec API will receive immutable `PacketDefinition` data and explicit
   runtime parameter/value/state inputs.
2. The codec will not depend on `cosmos-config` parsing internals or on a
   filesystem read for each packet operation.
3. Raw layout fields and effective model fields must remain separate from
   post-conversion values.
4. Unsupported XTCE dynamic layouts, custom Ruby conversion/processor behavior,
   and runtime-only model fields must produce explicit diagnostics or remain
   outside the supported Phase 2 API.
5. Runtime packet counters, received time/count, limits state, stale state,
   protocol residue, and interface state are not `PacketDefinition` fields and
   require separate Phase 2 runtime types.

## Transport and protocol inventory

The Phase 0 source inventory identifies the following COSMOS interface and
protocol implementations:

- Interfaces: `CmdTlmServerInterface`, `DartStatusInterface`, `LincInterface`,
  `SerialInterface`, `SimulatedTargetInterface`, `StreamInterface`,
  `TcpipClientInterface`, `TcpipServerInterface`, and `UdpInterface`.
- Protocols: `BurstProtocol`, `CrcProtocol`, `FixedProtocol`,
  `IgnorePacketProtocol`, `LengthProtocol`, `OverrideProtocol`,
  `PreidentifiedProtocol`, `TemplateProtocol`, and `TerminatedProtocol`.
- Streams: `SerialStream`, base `Stream`, `TcpipClientStream`, and
  `TcpipSocketStream`.

This is the compatibility surface from the pinned source inventory, not a
claim that every implementation is immediately required by the Phase 2 exit
gate.

The demo project configuration provides concrete baseline declarations:

- `INST_INT` uses `SimulatedTargetInterface` with a read-side
  `OverrideProtocol`.
- `INST2_INT` uses the same simulated interface with a read/write
  `OverrideProtocol`.
- `TEMPLATED_INT` uses `templated_interface.rb` and declares a
  `TEMPLATE` protocol with delimiter bytes.
- `SYSTEM_INT` uses `cmd_tlm_server_interface.rb`.
- `DART_INT` uses `dart_status_interface.rb`.
- `EXAMPLE_INT` uses an example TCP-style interface.
- `INST_ROUTER` uses `TcpipServerInterface` with `LENGTH 32 16 7`, listens on
  port 2055, and routes packets to `INST_INT`.

For a transport implementation, this inventory establishes three separate
concerns:

1. A **stream** reads and writes a byte connection. `TcpipClientStream`,
   `TcpipSocketStream`, and `SerialStream` are concrete I/O sources.
2. An **interface** owns lifecycle, connection policy, target routing,
   reconnect behavior, and read/write access to streams and protocols.
3. A **protocol** transforms a stream byte sequence into packet candidates or
   transforms outgoing packets before writing.

Phase 2 should implement protocols incrementally and prove behavior with
in-memory streams before platform-specific I/O backends.

### Protocol scope

The roadmap protocol terms map to the following target behavior:

| COSMOS behavior | Phase 2 implementation target |
| --- | --- |
| Fixed | Reads or writes packets with a fixed-width framing rule and preserves incomplete packet boundaries. |
| Length | Uses configured length offset/width/shift metadata to determine the complete packet size. |
| Terminated | Uses configured delimiter bytes and retains bytes spanning stream reads. |
| CRC | Calculates or verifies framed packet CRC/checksum data according to the supported protocol arguments. |
| Override | Changes or supplies selected packet fields before/after read or write processing without changing the immutable packet model. |
| Ignore | Rejects selected packets or targets without leaking ignored raw bytes into telemetry consumers. |
| Burst | Handles queued or burst-framed byte sequences where the fixture scope is reproducible. |
| Preidentified | Uses COSMOS preidentified packet framing only when the fixture or server contract requires it. |
| Template | Uses configured request/response delimiters and template state for the supported templated interface subset. |

The inventory and corpus do not provide enough evidence to implement every
source-level protocol variant immediately. Unsupported arguments or class
semantics must produce a source-located diagnostic rather than a guessed
default.

### Transport scope

The baseline implementation should use async traits or equivalent abstractions
for:

- TCP client and TCP server sockets;
- UDP datagrams;
- serial ports;
- generic byte streams;
- bounded reads/writes and timeouts;
- partial reads and writes; and
- explicit connection and shutdown state.

The fixture inventory provides direct evidence for:

- a TCP server router with length framing;
- a simulated in-process interface;
- template and override protocol declarations;
- and the command/telemetry server and DART interfaces.

It does not provide a direct Phase 0 golden record that proves every serial,
UDP, or protocol implementation in isolation. These transports remain required
by the roadmap but should be implemented with focused differential or
in-memory tests and should not claim parity merely because a Ruby class exists.

### Interface lifecycle scope

An interface implementation will consume configuration and packet models but
must keep runtime state separate:

- `Configured`, `Starting`, `Connected`, `Disconnected`, `Reconnecting`,
  `Stopping/Stopped`, and `Failed` states;
- connection and reconnect policy;
- read/write protocol chains;
- target and router routing;
- timeout and error policy;
- raw bytes or packet logs only as explicitly enabled runtime features;
- bounded queues and cancellation; and
- source-located diagnostics where configuration declarations are available.

`DONT_CONNECT`, `DONT_RECONNECT`, `DISABLE_DISCONNECT`, `RECONNECT_DELAY`,
`LOG_RAW`, and `TARGET`-related declarations observed in the demo configuration
are inventory inputs for lifecycle behavior, not silently ignored configuration
fields.

## Conversion, processor, limits, counter, and packet-time inventory

The demo fixture exercises the Phase 2 runtime model across all of these
areas. The install fixture has a small SYSTEM META telemetry packet and does
not add a comparable packet-runtime corpus. The relevant demo declarations
are:

- polynomial read conversions on telemetry items;
- polynomial write conversions on command parameters;
- named read conversions for Unix time and DART formatted-time derived items;
- processor conversions that expose derived statistics and watermark values;
- limits with persistence, enabled state, green/blue values, and yellow/red
  thresholds;
- custom limits-response declarations;
- packet and item processors;
- limits groups; and
- generated packet/receive time and received-count items.

### Conversion behavior

The fixture contains linear polynomial conversions, for example
`POLY_READ_CONVERSION -100.0 0.00305` and
`POLY_WRITE_CONVERSION 32768.885246 327.86885`. DART bytes also use a small
linear coefficient to convert bytes to gigabytes. Phase 2 should evaluate the
stored coefficient list and apply read/write conversion directions separately.

The demo contains named read conversions for:

- `unix_time_seconds_conversion.rb`;
- `unix_time_formatted_conversion.rb`;
- `processor_conversion.rb`; and
- a statistics/watermark processor result as derived item input.

DART also uses named formatted-time conversions combining seconds and
microseconds derived values. Generic Ruby conversion blocks exist in table
manager fixtures, but Phase 2 must treat arbitrary generic Ruby bodies as
non-core behavior unless a future compatibility bridge executes them safely.

The initial Rust conversion implementation should support deterministic
polynomial and known named conversion operations. It must reject or isolate:

- arbitrary Ruby conversion bodies;
- custom Ruby constructor state that cannot be reconstructed from model
  arguments;
- non-finite conversion output;
- coefficient/segment validation failures; and
- derived conversion dependencies that are cyclic or unresolved.

### Processor and derived-item behavior

The demo declares:

- `TEMP1STAT statistics_processor.rb TEMP1 100`; and
- `TEMP1WATER watermark_processor.rb TEMP1`.

`TEMP1STAT` feeds maximum, minimum, mean, and standard deviation derived items.
`TEMP1WATER` feeds high and low watermarks. Runtime state must keep recent
`TEMP1` samples and high/low values, update them when telemetry is processed,
and expose values to derived-item conversions.

The processor model supplies `name`, `class_name`, and arguments, while runtime
state belongs outside `PacketDefinition`. The core implementation should cover
the statistics and watermark classes visible in the demo or document a precise
unsupported boundary. Custom processors remain explicit compatibility work.

### Limits behavior

The demo limits sets include:

- `DEFAULT` and `TVAC` sets;
- persistence values;
- enabled state;
- green/blue thresholds;
- yellow/red low thresholds;
- yellow/red high thresholds; and
- custom `LIMITS_RESPONSE`.

For a converted `TEMP1` value, the golden cases establish the visible states:
blue below the first threshold span behavior, yellow low, red low, yellow high,
and red high. The codec must evaluate limits against converted values and
retain per-item enabled state and active set/persistence state separately.
Persistence counts consecutive out-of-limit samples according to the active
limits set.

The limits model also includes `EXAMPLE`-target limits and an override that
replaces TEMP1-related limits for an existing item. Phase 2 must apply effective
Phase 1 model values after overrides rather than reconstructing limits directly
from packet source text.

Custom `example_limits_response.rb` declarations should be represented and
diagnosed as unsupported core behavior unless a deterministic implementation
is added. Limits-group references in `limits_groups.txt` are runtime lookup
inputs:

- `INST2_TEMP2` contains `INST2 HEALTH_STATUS TEMP2`; and
- `INST2_GROUND` contains `INST2 HEALTH_STATUS GROUND1STATUS` and
  `INST2 HEALTH_STATUS GROUND2STATUS`.

### Counters and packet time

Phase 1 generates the following reserved telemetry items for project packets:

- `PACKET_TIMESECONDS`;
- `PACKET_TIMEFORMATTED`;
- `RECEIVED_TIMESECONDS`;
- `RECEIVED_TIMEFORMATTED`; and
- `RECEIVED_COUNT`.

Targets can explicitly ignore received count/time items. Phase 2 runtime state
must therefore retain:

- packet time;
- receive time;
- received packet count;
- packet local time/count state;
- stale state; and
- item and processor counters as separate runtime fields.

The decoded demo case uses packet receive time
`2024/01/01 00:00:00.123` and received count zero. Packet time/count values are
not layout fields in `PacketDefinition`; they are updated only after packet
identification and receive processing.

The Phase 2 runtime API should expose raw values and converted values
separately. Formatted and derived packet-time items use conversions, while
received count uses its own generated conversion. No conversion or processor
result should mutate `ItemDefinition`, `PacketDefinition`, or the project
model.

## Ruby runtime compatibility classification

Phase 2 should classify Ruby behavior explicitly. The compatibility corpus
proves behavior and golden data; it does not imply that arbitrary Ruby code
must execute in the Rust core.

| Behavior | Phase 2 classification | Required action |
| --- | --- | --- |
| Packet layout, item offsets, byte order, integer/float/string/block reads and writes | Reproduce directly in Rust | Implement typed bit/byte operations and exact golden tests. |
| Polynomial read/write conversions | Reproduce directly in Rust | Evaluate finite coefficients with the declared read/write direction and test boundary values. |
| Segmented polynomial conversions | Reproduce directly in Rust only for a defined supported segment subset | Define segment parsing/evaluation; diagnose unsupported or malformed segments. |
| State-name resolution and numeric constraints | Reproduce directly in Rust | Use the effective model fields and `resolve_numeric_constraint`; preserve source locations. |
| Limits thresholds, persistence, active sets, and limits-group lookup | Reproduce directly in Rust | Maintain separate runtime limits state and evaluate effective post-override models. |
| Packet and item counters, receive time/count, stale state, and fixed packet-time metadata | Reproduce directly in Rust | Maintain separate runtime state; generated reserved items consume packet receive state. |
| Statistics and watermark processor behavior visible in demo fixtures | Reproduce directly in Rust | Implement bounded sample history and high/low state; verify values against Ruby data. |
| Fixed, length, terminated, CRC, override, and ignore framing with supported arguments | Reproduce directly in Rust | Implement protocol state machines and in-memory differential tests. |
| TCP, UDP, serial, stream, timeout, reconnect, and shutdown primitives | Reproduce directly in Rust | Implement in `cosmos-transport` behind typed traits; Ruby class behavior is not copied. |
| Unix seconds/formatted named conversions and processor derived conversions | Bridge candidate, because arguments resolve external Ruby classes | Implement only a small deterministic named-conversion subset in Phase 2 or delegate until bridge behavior is available. |
| Custom named conversions with arbitrary constructor arguments | Compatibility bridge | Preserve declaration and arguments in the model; execute through the opt-in `ruby-compat` process in a later phase. |
| Generic read/write conversion bodies | Compatibility bridge | Preserve source text and locations; never eval or translate Ruby implicitly. |
| Custom processors | Compatibility bridge | Execute classes through an allowlisted future bridge; the core must not infer constructor state. |
| Custom limits-response classes | Compatibility bridge | Retain class and arguments; execute outside core packet/limits evaluation through the bridge. |
| Interface implementations written as Ruby classes | Compatibility bridge | A future bridge may construct selected project classes; core traits must not depend on Ruby objects. |
| Simulated, templated, DART, and example fixture interface behavior | Reproduce where semantics are data-driven and fixture-visible | Implement Rust protocol/transport equivalents or bridge only the Ruby class-specific portions. |
| Arbitrary Ruby ERB, screen Ruby, general handbook templates, procedures, and project libraries | Intentionally unsupported in the Rust core | Diagnose or defer to the compatibility/UI phases; do not evaluate or silently omit behavior. |
| Qt widgets, Qt lifecycle, and desktop tool implementations | Intentionally unsupported in Phase 2 | Leave to the UI migration and removal phases. |
| Server APIs, packet logging, replay, and background server tasks | Intentionally unsupported in Phase 2 | Defer to Phase 3. |
| Dynamic XTCE layout expressions and advanced restrictions/calibrators | Intentionally unsupported for runtime Phase 2 until XTCE work and model expressions are extended | Diagnose unsupported runtime layout without substituting fixed values. |
| Arbitrary protocol arguments or Ruby protocol extension classes | Intentionally unsupported unless a fixture-backed supported subset is defined | Return a source-located diagnostic rather than guessing class behavior or defaults. |
| Arbitrary-size persistence and thresholds outside Rust-supported ranges | Intentional compatibility difference | Preserve Phase 1 diagnostic/range behavior rather than imitating Ruby infinity or arbitrary precision. |

This classification follows the migration sequence:

- Core Rust behavior is implemented first and independently of Ruby.
- A compatibility bridge is a temporary, opt-in, allowlisted process for
  fixture/project Ruby extension behavior that cannot be represented safely.
- Unsupported behavior is explicit and source-located rather than silently
  approximated or omitted.
- The final release must not require Ruby. Bridge support is a migration
  mechanism, not a permanent dependency in codec or transport crates.

## Proposed public Phase 2 API shapes

The Phase 2 public API should describe values and runtime state explicitly,
while consuming `PacketDefinition` and `ItemDefinition` from `cosmos-model`.
The names below are API contracts for implementation planning, not current
source-level declarations.

### Packet values

Packet values should distinguish raw values, converted values, formatted
values, and derived values:

```rust
pub enum PacketValue {
    Integer(i128),
    Unsigned(u128),
    Float(f64),
    String(Vec<u8>),
    Array(Vec<PacketValue>),
    Derived(Box<PacketValue>),
}

pub struct PacketValueSet {
    pub packet: PacketIdentity,
    pub raw: HashMap<String, PacketValue>,
    pub converted: HashMap<String, PacketValue>,
    pub formatted: HashMap<String, String>,
}

pub struct PacketIdentity {
    pub target: String,
    pub packet: String,
    pub kind: PacketKind,
}
```

The codec should not replace `PacketDefinition` or `ItemDefinition` with
post-conversion values. Item names in these maps should be case-normalized
consistently with the model, and each item operation should retain the
`SourceLocation` of the relevant item or packet declaration.

### Command encoding

Command encoding should take explicit parameters and return an exact buffer
with its effective packet values:

```rust
pub struct EncodeCommandRequest {
    pub target: String,
    pub packet: String,
    pub parameters: HashMap<String, PacketValue>,
}

pub struct EncodedPacket {
    pub identity: PacketIdentity,
    pub buffer: Vec<u8>,
    pub effective_values: PacketValueSet,
}

pub struct CodecResult<T> {
    pub value: Option<T>,
    pub diagnostics: Vec<Diagnostic>,
}
```

Encoding should resolve defaults and states only inside a request operation.
It must validate required fields, constraints, overflow policy, width, array
size, and supported conversions. `PacketDefinition.length_bits` should control
the exact output length; unsupported layout fields should return diagnostics
rather than partial encoded packets.

### Telemetry decoding

Telemetry decoding should return raw and converted item values, packet metadata,
and runtime transition information:

```rust
pub struct DecodeTelemetryRequest {
    pub target: String,
    pub packet: String,
    pub buffer: Vec<u8>,
    pub receive_time: Option<SystemTime>,
}

pub struct DecodedPacket {
    pub identity: PacketIdentity,
    pub values: PacketValueSet,
    pub metadata: PacketRuntimeMetadata,
}

pub struct PacketRuntimeMetadata {
    pub packet_time: Option<SystemTime>,
    pub receive_time: Option<SystemTime>,
    pub received_count: u64,
    pub packet_count: u64,
    pub stale: bool,
}
```

The packet identity may initially be resolved from the target and packet
definition; future identification overloads may accept a set of packet
definitions and classify a raw buffer using COSMOS packet IDs. The latter
does not belong in `PacketDefinition` and should remain a codec operation.

### Limits and processor state

Limits and processor state should be explicit runtime values:

```rust
pub enum LimitsState {
    Blue,
    Green,
    YellowLow,
    YellowHigh,
    RedLow,
    RedHigh,
    Stale,
    Disabled,
}

pub struct ItemRuntimeState {
    pub limits_state: Option<LimitsState>,
    pub stale: bool,
    pub limits_persistence: u32,
}

pub struct ProcessorRuntimeState {
    pub recent_samples: Vec<f64>,
    pub low_watermark: Option<f64>,
    pub high_watermark: Option<f64>,
}
```

Counters may grow beyond the `u64` shape where a project uses larger values;
the exact storage width will be selected and tested before implementation.
Processor state should be keyed by packet, processor name, and item name.

### Interface state

Interface state belongs in `cosmos-transport` and should not reuse packet
model types:

```rust
pub enum InterfaceState {
    Configured,
    Starting,
    Connected,
    Disconnected,
    Reconnecting,
    Stopping,
    Stopped,
    Failed,
}

pub struct InterfaceStatus {
    pub name: String,
    pub state: InterfaceState,
    pub reconnect_attempt: u32,
    pub last_error: Option<Diagnostic>,
}
```

Interface operations should use an async trait or equivalent, with explicit
start, stop, connect, disconnect, read, write, and shutdown outcomes. Queue
and protocol state remain separate from `InterfaceStatus`.

### Protocol state

Protocol implementations should expose supported configuration and retained
partial state:

```rust
pub struct ProtocolStatus {
    pub name: String,
    pub direction: ProtocolDirection,
    pub state: ProtocolState,
}

pub enum ProtocolDirection {
    Read,
    Write,
    ReadWrite,
}

pub enum ProtocolState {
    Idle,
    Collecting,
    PacketReady,
    Failed,
}
```

The concrete protocol trait will be finalized in `cosmos-transport` with
byte-buffer input/output types. It should return no packet for incomplete
input, return one or more complete packets for burst input, and retain
partial framing bytes between calls.

The public API may expose an opaque or trait-based protocol context rather
than a fixed enum that incorrectly assumes fixed-length, length, terminated,
CRC, override, ignore, or template state uses the same fields.

### Diagnostics

Phase 2 should reuse `cosmos-config::Diagnostic`,
`cosmos-config::DiagnosticSeverity`, and `cosmos-config::SourceLocation`
without redefining equivalent diagnostic records:

```rust
pub type Phase2Diagnostic = cosmos_config::Diagnostic;
```

Every runtime operation should expose diagnostics alongside an optional value:

- codec layout or parameter failures point to the item or packet source
  location;
- protocol argument/configuration failures point to the interface or protocol
  declaration location when configuration data supplies it;
- transport I/O failures use an operational location or diagnostic code and
  should not fabricate a source location;
- unsupported Ruby class behavior should use an explicit unsupported diagnostic
  rather than a generic I/O error or silent fallback.

The proposed API is designed to keep `cosmos-codec` independent of desktop,
server, and filesystem concerns. `cosmos-transport` owns interface/protocol
runtime state and transport I/O; `cosmos-model` remains the immutable packet
definition input.

## Dependency boundary

The implementation boundary is currently dependency-free:

- `cosmos-codec` has no external dependencies and no implementation dependency
  on server, transport, desktop, or filesystem crates.
- `cosmos-transport` has no external dependencies and no implementation dependency
  on server or desktop crates.
- The workspace lockfile contains no Tokio, serial, CRC, async-trait, byte-buffer,
  or similar crate locked as a Phase 2 dependency.

Phase 2 dependency changes will be made only with a concrete implementation:

1. `cosmos-codec` will depend on `cosmos-model` and `cosmos-config` where public
   packet types and source diagnostics are used directly.
2. `cosmos-transport` will choose an async runtime and async trait abstractions
   when interface tasks are implemented; this must not leak into codec types.
3. Serial-port support will add a platform dependency only when a serial
   backend and tests are added.
4. CRC, byte-buffer, or serialization dependencies will be added only for
   features that cannot be implemented cleanly and tested with the standard
   library.
5. Server, replay, API, procedure, and desktop dependencies remain excluded
   from codec and transport crate manifests.

This closes the implementation-boundary package. Phase 2 implementation can now
begin with codec primitive work; transport dependencies and work remain bounded
to later transport work packages.

## Inputs from completed phases

Phase 0 provides the pinned COSMOS 4.5.2 repository revision, demo and install
fixtures, golden command/telemetry/limits artifacts, the corpus manifest, and
the Docker-based Ruby reference runner.

Phase 1 provides:

- project and target configuration models;
- source-located command and telemetry packet/item models;
- fixed layouts, packet lengths, item offsets, byte orders, arrays, states,
  units, identifiers, limits, conversions, processors, metadata, and overrides;
- supported XTCE fixed-layout subsets and source-located XTCE diagnostics;
- a known boundary for dynamic XTCE layouts, advanced restrictions, custom
  alarms/calibrators, and remaining XML constructs.

Phase 2 must not silently reinterpret a Phase 1 diagnostic or unsupported model
entry as a valid fixed layout. Unsupported runtime layouts remain explicit
errors or documented scope exclusions.

## Implementation work packages

### 1. Public codec API

The codec crate should expose typed operations rather than directly depending on
the server or desktop. The first implementation should define:

- packet value or parameter maps;
- command construction input and command buffer output;
- decoded item values and packet metadata;
- limits state and transition output;
- conversion/processor execution results; and
- codec diagnostics with source locations where the model provides them.

The public types should remain independent from Ruby and serialization details.
The JSON and server layers will adapt to these types in later phases.

### 2. Bit and byte operations

Implement exact bit-oriented reads and writes around `PacketDefinition`,
`ItemDefinition`, and item-specific layout:

- unsigned and signed integers;
- 32-bit and 64-bit floating-point values;
- fixed strings and binary blocks;
- fixed arrays and array lengths;
- packet byte order and item byte-order overrides;
- required fields, state resolution, constraints, defaults, and overflow rules;
- exact length and remaining-bit validation;
- no silent truncation or padding of invalid command values.

The implementation must distinguish source offsets, raw buffer positions, and
post-conversion values. It must preserve Ruby-compatible packet length behavior
without flattening source items that Phase 1 retained for replacement and
diagnostics.

### 3. Command encoding

Command construction should use the effective project packet model, apply
command overrides, and resolve supported parameter values. The result should
contain both the encoded bytes and the selected effective values needed for
verification.

The initial acceptance set is `corpus/golden/command_bytes.jsonl`, starting with
the `COLLECT` and `SETPARAMS` demo commands. Additional cases should cover
defaults, states, arrays, overflow, required values, and malformed layouts.

### 4. Telemetry decoding

Telemetry decoding should identify packets from the project model and then:

- extract raw item values at packet/item offsets;
- apply byte order and item size rules;
- decode arrays, strings, blocks, enums, integer, and floating-point values;
- apply read conversions;
- compute limits state and packet counters;
- retain packet time/count metadata when available; and
- return diagnostics for unsupported layouts or data that violates boundaries.

The primary acceptance artifact is
`corpus/golden/decoded_telemetry.jsonl`. Fixture comparisons should normalize
Ruby-visible values but retain exact packet buffer and raw layout checks.

### 5. Conversions and processors

Phase 1 already retains supported conversion declarations:

- polynomial read/write conversion;
- named read/write conversion;
- segmented read/write conversion; and
- generic conversion source blocks.

Phase 2 will implement the supported built-ins and model-hosted data. Arbitrary
named Ruby classes and generic Ruby bodies are not core runtime behavior:
they must be unsupported or delegated to the later compatibility bridge. Their
presence must not change the meaning of a packet model in ways that depend on
class construction or side effects.

Processors and limits response classes follow the same boundary. Processor
argument and limits data can be retained and represented by Rust, but executing
custom Ruby class behavior remains a compatibility decision outside the core
codec.

### 6. Limits and counters

Use `LimitSetDefinition`, `LimitsResponseDefinition`, `LimitsGroup`, item limits,
and runtime packet state to calculate:

- blue and green states;
- yellow low/high and red low/high states;
- persistence and disabled/enable behavior;
- limits-group membership;
- packet, item, and received counters; and
- packet/limits transition records.

The limits transition golden is
`corpus/golden/limits_transitions.jsonl`. Tests should cover threshold
boundaries, persistence, replacement, and numeric overflow. The model's
`i128` persistence and finite Rust threshold rules are intentional Phase 1
compatibility boundaries unless a later implementation demonstrably supports
more.

### 7. Transport and protocol abstractions

`cosmos-transport` should define traits and typed state for in-memory and
operating-system transports. Protocol wrappers should be composable and must
preserve partial data.

The implementation sequence should be:

1. codec and protocol unit tests using in-memory streams;
2. fixed-length and terminated framing;
3. length-based framing;
4. CRC/checksum and override/ignore behavior;
5. TCP/IP and UDP transport backends;
6. serial and platform stream support;
7. interface lifecycle, reconnect, timeout, and bounded queue tests.

Protocol implementation must not drop bytes at buffer boundaries or convert
state-machine failures into successful partial packets.

### 8. Interface lifecycle

An interface should expose explicit states and operations:

- configured;
- starting;
- connected;
- disconnecting/reconnecting;
- stopped; and
- failed with a diagnostic.

Start, stop, read, write, timeout, disconnect, reconnect, cancellation, and
graceful shutdown must be testable without a desktop or server process.
Receive and send queues should be bounded, and cancellation must stop tasks
without blocking shutdown indefinitely.

### 9. Verification and differential coverage

The first Rust acceptance tests should use the existing golden artifacts:

- `corpus/golden/command_bytes.jsonl`
- `corpus/golden/decoded_telemetry.jsonl`
- `corpus/golden/limits_transitions.jsonl`

Relevant Ruby-backed cases should be checked through the existing differential
harness or focused Rust test adapters. New tests should validate exact
buffers/fields and source-located failures for unsupported layouts.

Packet logs and replay sequences remain Phase 3, as do server API responses.
They should not block or obscure Phase 2 codec/transport implementation unless
their types are simple dependencies needed for a transport test.

## Current implementation boundaries

- `crates/cosmos-model` is implemented for the supported Phase 1 model and is
  the primary input to Phase 2.
- `crates/cosmos-config` is implemented for project and configuration loading.
- `crates/cosmos-codec/src/lib.rs` is currently a boundary comment only.
- `crates/cosmos-transport/src/lib.rs` is currently a boundary comment only.
- Server, replay, API, procedure, and desktop crates remain placeholders.
- The Phase 0 corpus contains the baseline wire and limits artifacts needed for
  acceptance work.

## Intentional scope exclusions

- General Ruby ERB and arbitrary Ruby class execution.
- Custom conversion, processor, and limits-response class construction in the
  Rust core.
- Unimplemented dynamic XTCE layouts and advanced XTCE restrictions.
- Packet log and replay persistence.
- Server orchestration and JSON API response compatibility.
- Qt or desktop UI work.

Where a fixture requires behavior that the core cannot implement safely, add a
source-located diagnostic or a documented unsupported feature. Do not silently
drop an item or invent a fixed value.

## Verification commands

Run from the repository root:

```powershell
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
python scripts/validate-corpus.py
python -m unittest discover -s scripts -p "test_*.py"
```

For a Ruby golden refresh, use the pinned baseline:

```powershell
powershell -ExecutionPolicy Bypass -File .\phase0\run.ps1
```

## Phase 2 exit

**Gate status:** Closed for the fixture-backed codec and live-transport subset.
The remaining scope exclusions are deliberate and recorded below.

The closure criteria are:

- command bytes match the pinned Ruby golden corpus;
- decoded telemetry matches the pinned Ruby golden corpus;
- supported conversion, processor, limits, and counter behavior is covered;
- limits transitions match or have exact documented intentional differences;
- fixed/length/terminated/CRC/override/ignore protocol behavior is tested;
- TCP/IP, UDP, serial, and in-memory transport lifecycle behavior is tested;
- source-located diagnostics cover malformed packets and unsupported layouts;
- workspace tests, Clippy, corpus validation, and Python validation pass; and
- remaining unsupported runtime behavior is recorded, not hidden.

Verified for this gate:

- `cargo fmt --all -- --check` passes.
- `cargo test --workspace --all-targets` passes.
- `cargo clippy --workspace --all-targets -- -D warnings` passes.
- `python scripts/validate-corpus.py` validates both project fixtures and all
  seven ready artifact categories.
- `python -m unittest discover -s scripts -p "test_*.py"` passes all 8 tests.
- `cosmos-codec` passes 22 tests, including command bytes, decoded telemetry,
  limits transitions, conversions, parameter validation, and negative cases.
- `cosmos-transport` passes 19 tests, including TCP/UDP abstractions, in-memory
  streams, protocols, lifecycle, source locations, and negative cases.

Explicit Phase 2 exclusions:

- arbitrary Ruby class, conversion, processor, and limits-response execution;
- hardware serial backends beyond the typed serial transport trait;
- dynamic XTCE runtime layouts and advanced XTCE restrictions/calibrators;
- packet logs and replay; and
- server API orchestration and desktop UI behavior.
