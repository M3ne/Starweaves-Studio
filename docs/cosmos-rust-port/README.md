# COSMOS to Rust and VSCode-style UI port

This document set is the implementation plan for refactoring the COSMOS 4.5.2. [https://github.com/ballaerospace/cosmos](https://github.com/ballaerospace/cosmos)


The destination is a Rust-first desktop application with a VSCode-like
workbench. The plan intentionally separates the runtime port from the UI
replacement so that command bytes, telemetry decoding, configuration behavior,
interfaces, and project compatibility are validated before Qt is removed.

## Scope

- Replace the Ruby runtime with Rust crates.
- Replace Qt with a native desktop shell and a web-based VSCode-style UI.
- Preserve existing COSMOS projects and configuration syntax where practical.
- Preserve command/telemetry behavior, server APIs, packet logs, replay, and
  live interface behavior.
- Keep the existing COSMOS repository unchanged until the plan is approved.

## Recommended target stack

- **Desktop host:** Tauri 2.
- **Backend:** Rust workspace with async Tokio services.
- **Frontend:** React + TypeScript.
- **Editor:** Monaco Editor for configuration, procedures, and logs.
- **UI shell:** VSCode-inspired activity bar, explorer, editor tabs, command
  palette, terminal, problems panel, status bar, and notifications.
- **IPC:** typed Tauri commands and typed events; no direct frontend access to
  the filesystem or process APIs.

The UI should feel similar to VSCode, not reproduce VSCode's branding or
implementation.

## Documents

1. [Current-state assessment](01-current-state.md)
2. [Target architecture](02-target-architecture.md)
3. [Migration roadmap](03-migration-roadmap.md)
4. [VSCode-style workbench](04-vscode-ui.md)
5. [Validation and risk controls](05-validation-and-risk.md)
6. [Phase 0 baseline](phase0-baseline.md)
7. [Phase 1 configuration and model status](phase1-configuration-model.md)
8. [Phase 2 codec and live transport status](phase2-codec-live-transport.md)
9. [Phase 3 server, logs, and replay status](phase3-server-logs-replay.md)
10. [Phase 4 Ruby compatibility bridge](phase4-ruby-compatibility-bridge.md)

## Guiding decisions

- **Compatibility is a contract.** Existing project configuration is an input
  to the new runtime, not a deployment artifact to be regenerated.
- **Port behavior, not Ruby implementation.** Ruby classes should be used to
  understand behavior and produce fixtures; they are not a target architecture.
- **Strangler migration.** The Rust runtime is introduced behind compatibility
  APIs and is switched on by explicit feature flags.
- **Core before UI.** Command/telemetry correctness, interfaces, replay, and
  packet logs are validated before replacing the Qt tools.
- **No silent Ruby dependency in the final release.** A Ruby compatibility
  bridge may exist during migration, but it is temporary and opt-in.
- **Windows first.** The initial port is validated on Windows because the
  current project and development environment are Windows-oriented. Linux and
  macOS are subsequent release gates.

## Success criteria

The refactoring is complete when:

- The Rust application can open an existing COSMOS project without conversion.
- A representative project can send commands and receive telemetry through
  live and simulated interfaces.
- Packet decoding, limits, logs, replay, and server APIs match the approved
  compatibility corpus.
- The VSCode-style workbench replaces the Qt tools for the supported workflow.
- No Qt runtime or Ruby runtime is required by the final release.
- Automated tests and reproducible manual acceptance tests cover each migrated
  capability.
