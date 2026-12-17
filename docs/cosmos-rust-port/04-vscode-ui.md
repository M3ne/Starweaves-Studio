# VSCode-style workbench

## UX goals

The workbench should be familiar to VSCode users without pretending to be
VSCode:

- A compact activity bar for project, command, telemetry, procedures, replay,
  and server views.
- A project explorer with targets, configuration, procedures, screens, tables,
  logs, and generated output.
- Editor tabs for configuration files, procedures, packet definitions, and
  reports.
- A command palette for tools and actions.
- A terminal and output panel for server logs and procedure output.
- Problems and diagnostics for configuration and procedure errors.
- A status bar for project, server state, target state, limits set, and errors.
- A notification center for recoverable failures and long-running tasks.

## Suggested layout

```text
+------------------------------------------------------------------+
| Title bar / project / command palette                             |
+-----+--------------------------+--------------------------+------+
|     | Explorer                 | Editor tabs              |      |
| A   |                          |                          |      |
| c   | targets                  |                          |      |
| t   | config                   |                          |      |
| i   | procedures               |                          |      |
| v   | logs                     |                          |      |
| i   |                          |                          |      |
| t   |                          +--------------------------+      |
| y   |                          | Terminal / Problems      |      |
+-----+--------------------------+--------------------------+------+
| Server: connected | Project | Limits | Target | Notifications      |
+------------------------------------------------------------------+
```

The layout should be configurable. Panels may be hidden, moved, or resized.
The project should remember workspace layout and open editor tabs.

## Core views

### Project explorer

The explorer reads a project manifest from Rust. It should not infer project
structure by scanning arbitrary directories in the frontend.

It presents:

- System configuration.
- Targets and target configuration.
- Tools and tool configuration.
- Procedures and test definitions.
- Screens, tables, and generated artifacts.
- Logs and replay files.

### Configuration editor

Use Monaco for syntax highlighting and diagnostics. Rust provides:

- Syntax and semantic diagnostics.
- Completion candidates.
- Hover documentation.
- Go-to-definition.
- Document formatting when an operation is safe.

The editor must preserve the original text and source locations. It should not
rewrite a file merely because it was opened.

### Command and telemetry workspaces

The command sender, packet viewer, limits monitor, telemetry viewer, and
grapher should be views inside the workbench, not separate Qt windows.

Views subscribe to typed server events. The frontend may filter and render
state, but domain validation and state ownership remain in Rust.

### Procedure and test runner

The procedure editor and runner use a dedicated panel:

- Procedure selection and run controls.
- Step, pause, resume, stop, and continue actions.
- Current line and call-stack information.
- Output, assertions, failures, and generated reports.
- Test case and suite results.

### Server and replay

The server view exposes:

- Start, stop, restart, and disconnect modes.
- Interface and router state.
- Packet counters and errors.
- Logging controls.
- Replay file, position, speed, seek, and play/pause.

## Frontend/backend contract

Define a versioned contract with:

- Commands: request/response operations.
- Events: server, packet, limits, log, and procedure updates.
- Stable IDs for projects, targets, packets, interfaces, procedures, and views.
- Source locations for diagnostics.
- Explicit error codes and human-readable messages.

The frontend should receive snapshots plus incremental events. It must not
poll the server for every packet.

## Security and permissions

- Tauri capabilities should grant only required filesystem and process access.
- Project paths are approved by the Rust host.
- Shell commands are represented by typed launch definitions, not arbitrary
  frontend strings.
- Procedure execution is sandboxed or isolated according to the migration
  phase.
- Secrets and credentials are never placed in frontend state or logs.
