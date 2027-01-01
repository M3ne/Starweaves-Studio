# Migration roadmap

## Phase 0: Baseline and acceptance corpus

**Goal:** Make behavior observable before changing code.

- Create the Rust workspace and CI baseline.
- Inventory all configuration keywords and server API methods.
- Create a compatibility corpus from `demo/config`.
- Record command bytes, decoded telemetry, limits transitions, packet logs,
  replay sequences, and server API responses.
- Add a differential harness that can run the Ruby implementation and compare
  the Rust implementation.
- Define supported platforms and the minimum Windows build target.

**Exit gate:** The corpus is reproducible and failures identify the exact
contract difference.

## Phase 1: Configuration and model

**Goal:** Load existing projects into Rust.

- Implement `cosmos-config` for system, target, and tool configuration.
- Implement the packet definition model.
- Port command/telemetry parsing and validation.
- Produce source-located diagnostics.
- Add model fixtures from `demo/config`.
- Verify unknown keyword and malformed-value behavior.

**Exit gate:** `demo/config` and `install/` load with no unexplained
differences; every loaded object has source locations.
Remaining XTCE compatibility is deferred to future work, tracked in
[TODO_XTCE.md](../../TODO_XTCE.md); it is excluded from this gate.

**Status:** Complete for non-XTCE configuration and model work. XTCE
compatibility remains explicitly deferred to a future work session.

## Phase 2: Codec and live transport

**Goal:** Reproduce command/telemetry wire behavior.

**Status:** Complete for the fixture-backed codec and live-transport subset.
Custom Ruby execution, unimplemented hardware serial backends, dynamic XTCE
runtime layouts, packet logs, replay, and server APIs remain outside this gate.

- Implement packet encoding and telemetry decoding.
- Port conversions, processors, limits, and counters.
- Implement TCP, UDP, serial, and stream abstractions.
- Port fixed, length, terminated, CRC, override, and ignore protocols.
- Add live interface lifecycle and error handling.
- Compare command bytes and decoded telemetry against Ruby golden files.

**Exit gate:** The compatibility corpus passes with no byte or timing mismatch
that is not explicitly documented.

## Phase 3: Server, logs, and replay

**Goal:** Replace the command/telemetry server core.

**Status:** Complete for the fixture-backed server, packet-log, replay, and
JSON API subset. Arbitrary Ruby server/project extensions, procedure execution,
desktop UI integration, and the Ruby compatibility process remain outside this
gate.

- Implement server orchestration and typed state.
- Port routers, background tasks, packet logging, limits events, and replay.
- Preserve server API names and response shapes.
- Add bounded event queues and backpressure tests.
- Implement graceful shutdown and restart.
- Run the existing Ruby server and Rust server in parallel for selected tests.

**Exit gate:** Existing clients can use the Rust JSON API; replay and packet
logs match the corpus.

## Phase 4: Compatibility bridge

**Goal:** Run existing projects without requiring immediate procedure rewrite.

- Implement the opt-in `ruby-compat` process.
- Define a versioned IPC contract for procedure execution and callbacks.
- Keep the bridge outside the core server and domain crates.
- Add allowlists for project libraries and process permissions.
- Document which Ruby features are unsupported.

**Exit gate:** Representative project procedures run through the bridge with
explicit diagnostics and no implicit Ruby dependency.

## Phase 5: VSCode-style workbench

**Goal:** Replace Qt tools with one integrated workbench.

- Create the Tauri host and React shell.
- Implement the activity bar, explorer, editor area, command palette,
  terminal, bottom panel, status bar, and notifications.
- Add project/configuration browsing and diagnostics.
- Add command sender, packet viewer, limits monitor, server controls, and
  telemetry view.
- Add script/test runner and replay controls.
- Add optional editor support for configuration and procedures.

**Exit gate:** The supported workflow can be completed without Qt.

## Phase 6: Tool migration and Qt removal

**Goal:** Complete user workflows and remove Qt.

- Port one tool at a time behind feature flags.
- Keep a Qt fallback only while the corresponding Rust workflow is incomplete.
- Add migration notes for each tool.
- Remove Qt-specific configuration behavior after parity tests pass.
- Remove Qt dependencies and the Ruby runtime from release builds.

**Exit gate:** The release build contains no Qt or Ruby runtime dependency.

## Phase 7: Hardening and release

**Goal:** Produce a supportable release.

- Run full compatibility, stress, crash-recovery, and platform tests.
- Add telemetry for internal errors without collecting project secrets.
- Add signed installers and upgrade/migration documentation.
- Create rollback instructions for existing COSMOS projects.
- Complete Windows release, then Linux and macOS gates.

**Exit gate:** Production acceptance tests pass and the release can be rolled
back without corrupting project configuration or packet logs.

## Phase sequencing rules

- Do not start UI replacement before the server and codec gates pass.
- Do not remove the Ruby bridge until procedure migration is complete.
- Do not remove Qt until every supported tool has an acceptance test.
- Do not change existing configuration syntax as a convenience during porting.
- Do not combine dependency upgrades with behavioral porting.
