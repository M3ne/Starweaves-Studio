# Current-state assessment

## Repository baseline

The target repository is COSMOS 4.5.2. It is a Ruby application with a Qt4
desktop UI and a separate optional Rails/DART subsystem.

Important current boundaries:

- `lib/cosmos/system` loads system configuration, targets, paths, ports, and
  shared command/telemetry models.
- `lib/cosmos/packets` contains command and telemetry definitions,
  conversions, processors, limits, and packet log handling.
- `lib/cosmos/interfaces`, `lib/cosmos/streams`, and
  `lib/cosmos/interfaces/protocols` implement transport and framing.
- `lib/cosmos/tools/cmd_tlm_server` coordinates interfaces, routers,
  background tasks, packet logging, limits, and replay.
- `lib/cosmos/tools` contains the desktop tools.
- `lib/cosmos/gui` contains the Qt base classes and widgets.
- `lib/cosmos/script` and `lib/cosmos/processors` contain scripting and
  packet-processing extension points.
- `demo/config` is the representative project configuration and should be the
  initial compatibility fixture.
- `install/` is the bare project template and should be tested as a separate
  project-generation fixture.

## Runtime contracts to preserve

The port must treat the following as compatibility contracts:

1. `COSMOS_USERPATH` discovery and project layout.
2. `config/system/system.txt`.
3. Target files under `config/targets/<TARGET>/`.
4. Command and telemetry definition syntax.
5. Configuration include, default, and error behavior.
6. Command packet construction and validation.
7. Telemetry identification, decoding, conversions, limits, and stale state.
8. Interface lifecycle and protocol framing.
9. Command/telemetry server API behavior.
10. Packet log formats and replay timing.
11. `config/tools/<TOOL>/` settings.
12. Launcher configuration and launch commands.
13. Project libraries, procedures, and extension hooks.

## Current UI coupling

Most desktop tools derive from `Cosmos::QtTool`. That base class provides
window state, configuration discovery, menus, classification banners, I/O
redirection, and Qt-specific lifecycle behavior.

The Qt coupling is not only visual. Tools often read `System` and call the
command/telemetry server directly, while the launcher parses configuration
and starts other processes. The port should therefore introduce a typed
backend API rather than translating individual Qt widgets line by line.

## Ruby compatibility constraints

The repository requires Ruby 2.4-era dependencies and Qt4 bindings. Ruby
procedures may contain arbitrary Ruby behavior, so they cannot be converted
automatically to Rust with confidence.

The migration plan therefore distinguishes:

- **Data/configuration:** parse and port to Rust.
- **Core behavior:** reproduce in Rust with golden tests.
- **Project Ruby libraries:** temporary compatibility bridge, then explicit
  user migration.
- **Qt widgets:** replaced by the new workbench rather than translated.

## Initial inventory tasks

Before implementation starts, create a machine-readable inventory in the
COSMOS repository:

- Count source files and tests by subsystem.
- List all `ConfigParser` keywords and accepted forms.
- List all command/telemetry server API methods and event types.
- List all interface/protocol implementations.
- Record packet log schemas and binary fixtures.
- List launcher commands and tool configuration files.
- Identify Ruby extension points used by `demo/`.

The inventory should be committed in the COSMOS repository as an evidence
artifact, not copied into this plan.
