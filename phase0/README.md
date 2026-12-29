# Phase 0 baseline generation

The Phase 0 baseline uses Docker to reproduce the COSMOS 4.5.2 Ruby 2.5
environment. It pins the source commit and the `ffi` and `ruby-termios`
versions required by the legacy runtime.

From the repository root, run:

```powershell
powershell -ExecutionPolicy Bypass -File .\phase0\run.ps1
```

If PowerShell reports that running scripts is disabled, use the command above.
`-ExecutionPolicy Bypass` applies only to this invocation; it does not change
the system-wide policy.

The script:

1. Builds `starweaves-cosmos-phase0:4.5.2`.
2. Generates golden artifacts from `demo/config`.
3. Generates project-load and diagnostic artifacts from `install/config`.
4. Generates the COSMOS source inventory.
5. Copies the artifacts into `corpus/golden` and `corpus/inventory`.
6. Validates the manifest and fixture paths.

The script also generates `packet_model_demo.jsonl` and
`packet_model_install.jsonl` from the pinned Ruby models. The Rust acceptance
test compares the fields recorded in those snapshots.
The snapshots include effective conversion metadata and the separate
`phase0/conversions.txt` cases for segmented, generic, custom named and
replacement behavior, including read/write conversions and quoted arguments.
Packet snapshots also compare packet flags and metadata plus item endianness,
array dimensions, overflow, overlap, state hazard/color metadata and item
metadata.
Generic source is compared after Ruby parser normalization; Rust retains the
unmodified source. Named conversion arguments use Ruby's `to_config` output.
The `phase0/conversion-overrides.rb` reference compares generic and custom named
read/write overrides in combined and separate files.
The `phase0/limits-processors.txt` cases compare limits set replacement,
enabled state, persistence, threshold values and processor replacement and
arguments, without executing limits or processors.
The `phase0/limits-responses.txt` cases compare response classes, arguments
and replacement using Ruby's `to_config`; arbitrary response state and runtime
execution are not compared.
The `phase0/limits-groups.txt` cases compare group membership, case
normalization and repeated declarations; project snapshots include groups
loaded by Ruby for each fixture.
The `phase0/system-meta.rb` cases capture the Ruby fallback for missing or
invalid metadata telemetry, command conflicts, and packet/item overrides that
flow into the generated metadata command.
The `phase0/packet-diagnostics.rb` cases capture malformed packet errors and
Ruby's duplicate-item behavior.
The `phase0/configuration-diagnostics.rb` cases compare malformed values and
unknown keywords in system, target, packet, Launcher, Telemetry Extractor and
Table Manager contexts, including state-dependent and overloaded syntax.
The `phase0/limits-diagnostics.rb` cases compare limits declaration validation,
numeric persistence and decimal threshold formats, and diagnostic locations
with Ruby. It also covers hexadecimal thresholds, rounding and range boundaries;
the Rust tests record its intentional `i128` and non-finite range differences.
The `phase0/limits-group-files.rb` reference captures groups spanning packet
files and mixed packet/group content. `phase0/limits-group-target-order.rb`
compares explicit, automatically discovered and aliased target order.
The `phase0/target-filenames.rb` reference covers default and custom target
files, separate aliases, target replacement and missing or invalid files.
The `phase0/conversion-overrides.rb` reference captures generic conversion
overrides.
The XTCE references cover scalar telemetry and commands, enumerations, units,
fixed strings and binary data, polynomial calibration, static alarms, fixed
arrays and entry offsets, inherited containers and commands, integer
restrictions, and mixed and inherited byte orders.
XTCE diagnostic cases capture malformed XML, missing references, and invalid
calibrator, alarm, enumeration and fixed-size values.
The Rust loader supports these subsets but not all XTCE constructs.

The generated packet log uses hostname `phase0` and fixed packet timestamps,
so the binary fixture and SHA-256 can be reproduced.
