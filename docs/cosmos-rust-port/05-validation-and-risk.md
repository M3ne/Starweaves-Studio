# Validation and risk controls

## Compatibility tests

Create a test corpus with three categories:

1. **Golden data:** command bytes, decoded telemetry, logs, and API responses.
2. **Behavioral tests:** interface lifecycle, limits transitions, replay,
   error handling, and shutdown.
3. **Project fixtures:** `demo/config`, `install/`, and a minimal project.

Every ported subsystem should have:

- Unit tests for parser and model rules.
- Integration tests for interface and server behavior.
- Differential tests against the Ruby implementation during migration.
- Manual acceptance tests for UI workflows.

## Differential strategy

During migration, a harness should run the same input through Ruby and Rust:

- Compare command bytes.
- Compare telemetry values and limits state.
- Compare packet log records.
- Compare server API responses.
- Compare configuration diagnostics.
- Record differences in a machine-readable report.

Differences that are intentional must be documented with a migration note.
Differences that are not intentional block the relevant exit gate.

## Required acceptance checks

### Project load

- Existing `demo/config` project loads.
- A bare project created from `install/` loads.
- `COSMOS_USERPATH` discovery still works.
- Missing files and malformed configuration produce actionable diagnostics.

### Command and telemetry

- Representative commands encode to the same bytes.
- Representative telemetry decodes to the same values.
- Conversions, limits, stale state, and counters match.
- Interface and protocol failures behave consistently.

### Server and replay

- Existing JSON API clients receive compatible responses.
- Packet logging is readable by the existing reader and the Rust reader.
- Replay position, timing, and packet ordering match.
- Shutdown does not leave interfaces or tasks running.

### UI workflow

- Open a project and browse targets/configuration.
- Start and stop the server.
- Send a command to a simulated target.
- Observe telemetry and limits changes.
- Run a procedure or test.
- Replay a packet log.
- Save workspace layout and editor tabs.

## Risks and mitigations

| Risk | Mitigation |
| --- | --- |
| Ruby behavior is undocumented or implicit | Build golden fixtures and differential tests |
| Configuration syntax has many edge cases | Parse to a syntax tree and test every keyword |
| Binary packet rules are easy to misinterpret | Use byte-level fixtures and property tests |
| Async timing differs from Ruby | Test ordering, backpressure, reconnect, and shutdown |
| Procedure migration is too broad | Keep an opt-in temporary bridge and explicit migration notes |
| UI becomes a second domain implementation | Keep domain logic in Rust and test typed IPC |
| Qt fallback delays removal | Use per-tool feature flags and hard exit gates |
| Project secrets enter logs or frontend state | Enforce capability permissions and secret handling |
| Cross-platform behavior differs | Gate Windows first, then Linux and macOS |

## Rollback strategy

The Rust build should be released as a separate executable, not overwrite the
existing Ruby/Qt installation.

- Preserve the original project files.
- Keep packet logs and generated reports in their existing locations.
- Provide a command to export project diagnostics.
- Do not automatically rewrite configuration or procedures.
- Allow the existing Qt application to remain available until the relevant
  tool gate passes.

## Definition of done

The refactoring is complete only when:

- The final release requires neither Qt nor Ruby.
- Existing projects load without conversion.
- The compatibility corpus passes.
- The VSCode-style workbench supports the approved workflow.
- Procedure migration is complete or unsupported features are explicitly
  documented.
- Release builds, installers, rollback, and support documentation are complete.
