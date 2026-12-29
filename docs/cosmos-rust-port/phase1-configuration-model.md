# Phase 1: configuration and model

## Goal and status

Phase 1 loads existing COSMOS projects and builds source-located configuration
and command/telemetry models. It does not encode commands, decode telemetry, or
execute conversions; those belong to Phase 2.

Remaining XTCE compatibility is deferred to [future work](../../TODO_XTCE.md).
The demo and install fixtures load without diagnostics. The recorded packet
snapshot fields match the pinned COSMOS 4.5.2 Ruby baseline for both fixtures.
**Phase 1 is complete for the non-XTCE configuration and model gate.**
Remaining XTCE compatibility is explicitly excluded from this gate and remains
tracked as future work. General Ruby ERB and runtime Ruby class execution are
documented non-goals of this phase rather than unexplained compatibility gaps.

## Modules

### `cosmos-config`

- `parse_document` tokenizes statements, preserves which arguments were
  quoted, and retains generic Ruby conversion blocks as source text.
- `load_project` discovers the system file, targets and aliases, and global
  and target-local tool configuration. Simple tool `render` partials are
  expanded with the included file's source location; their basenames must
  begin with an underscore. `ProjectConfig.target_order` preserves effective
  declaration and automatic-discovery order for packet loading. Each
  `DECLARE_TARGET` can select its own target configuration filename, including
  for aliases; relative filenames are resolved from the original target
  directory. An explicitly named missing file is diagnosed at the declaration.
- A `SYSTEM` target is created implicitly if no effective target has that
  name. Existing target configuration, packet definitions and tools are
  loaded from its directory. Like Ruby, a target directory can exist without
  `target.txt`; `TargetConfig.path` is then `None` and `directory` still
  identifies its files. `TargetOrigin::Implicit` identifies implicit targets.
  When no packet files are explicitly listed, `.txt` packet definitions are
  discovered recursively and sorted, excluding partials from automatic loading.
  Directory symlinks are not traversed. File symlinks may be read as packet
  definitions, but a directory symlink contributes no recursively discovered
  packet files. Discovered or explicitly listed XTCE
  files are passed to the packet model loader.
- Diagnostics identify the source path, line and column. Keyword recognition
  and selected argument counts are validated, but recognition does not mean
  every tool's semantics or context-dependent arity are implemented. Unsupported
  ERB in configuration statements and Ruby-like lines outside conversion blocks
  are diagnosed rather than silently discarded.
  Tool validation is context-aware for the overloaded syntax compared with
  Ruby: Launcher `TOOL`, `DONT_CAPTURE_IO` and `LABEL`; Telemetry Extractor
  `ITEM`; and Table Manager `TABLE`/`ITEM`. Other tool parser semantics,
  including interface `PROTOCOL` and screen-widget argument validation, remain
  syntax-retaining rather than globally arity-checked. This avoids applying one
  rule to the same keyword in unrelated tools.

### `cosmos-model`

- `parse_packet_file` and `parse_packet_file_resolved` parse packet definitions;
  `load_project_model` loads the project, applies supported overrides and
  builds target and packet models.
- XTCE loading supports scalar integer, float, enumerated, fixed string and
  binary telemetry and commands; fixed arrays; simple base-container and
  base-command inheritance; integer and enumerated command assignments;
  units, fixed entry offsets, byte-order lists, polynomial calibrators and
  static warning/critical telemetry alarms. Item-specific byte order is retained
  separately from packet byte order. Packet, item,
  constraint, conversion and limits locations refer to XML elements.
  Malformed XML, unresolved references, and unsupported elements or attributes
  produce diagnostics; a file with errors contributes no partial packet models.
  Direct and list-based integer equality container restrictions are supported;
  other comparison operators and advanced restrictions,
  dynamic sizes and offsets, other XTCE types and advanced alarms and
  calibrators are not yet supported. Like the pinned Ruby parser, command array entries use the
  `parameterRef` attribute.
  Dynamic layout values are diagnosed rather than silently treated as fixed
  values or omitted offsets.
  Polynomial exponents must be integral and between 0 and 4096.
- Models retain item layout, types, descriptions, constraints, states,
  limits and response declarations, conversions, processors, metadata and
  source statements. Limits responses retain the class filename, arguments,
  and source location; the loader does not instantiate or execute Ruby classes.
  Array
  `array_size_bits` preserves the signed source size; `array_length` is an
  element count only for positive fixed-size arrays. Default-value quote
  information distinguishes literal text from an unquoted binary hex value.
- Packet templates support the fixture's target-name interpolation, numeric
  loops and whole-line output partial renders (`<%= render ... %>`) with
  optional integer locals. Partial basenames must begin with an underscore.
  Unsupported template constructs produce diagnostics; arbitrary Ruby is not
  evaluated. Non-output renders (`<% render ... %>`) are unsupported rather
  than being expanded as output. Loop variables and render-local names must be
  valid supported local identifiers, and
  standalone ERB comments must end on the same line without trailing text.
  An `end` without a matching supported loop is diagnosed. Recursive partials
  are detected using file identity when available. Inline template syntax in
  zero-iteration loops is checked without emitting output or reading their
  partials.
  The current corpus inventory contains 54 ERB-bearing `.txt` lines: 29 in
  packet definitions, 6 in tool configurations and 19 in screen definitions.
  Packet constructs use target-name interpolation, `(1..5).each` loops,
  integer locals and partial renders, and are supported. The tool cases are
  four whole-line partial renders plus two commented-out ERB lines, and are
  supported or ignored. Screen files additionally use `Integer#times`,
  arithmetic, filesystem expressions and trailing comments after `<% end %>`.
  Screen files are UI Phase 5 templates rather than files discovered by the
  Phase 1 loader; if parsed as configuration, these constructs produce
  source-located diagnostics.

  The fixtures also contain 306 ERB-bearing lines in handbook `*.html.erb`
  templates. These execute general Ruby over runtime packet models and are
  outside Phase 1. Non-`.txt` handbook templates are not discovered as tool
  configuration; direct parsing diagnoses unsupported Ruby ERB without
  evaluating it.
- Project loading adds the reserved telemetry time/count items and a command
  derived from `SYSTEM META` telemetry. If the telemetry is missing, a required
  item has the wrong offset or size, or a `SYSTEM META` command is declared,
  loading reports an error and generates Ruby-compatible default telemetry and
  command models. Overrides are applied before this check. Reserved item names
  are excluded from the generated command even when explicitly declared.
- Limits groups in loaded packet files retain source locations, including in
  partials and nested files. Group and member names are case-normalized;
  repeated declarations append members, including across files. The Rust
  loader checks references at load time; Ruby defers lookup until use.
- Later same-named packet items replace earlier definitions, matching Ruby's
  case-insensitive duplicate lookup. Packet length retains the space occupied
  by earlier definitions; the surviving item retains its own source location.
- Conversion definitions and generic Ruby conversion bodies are represented,
  not executed. The standalone packet parser returns source-defined packets;
  generated project entries are added by `load_project_model`.

### Other workspace crates

`cosmos-codec`, `cosmos-transport`, `cosmos-server`, `cosmos-replay`,
`cosmos-api`, `cosmos-procedures`, and `cosmos-desktop` are currently crate
boundaries without implementation. They are not Phase 1 deliverables.

## Source locations

Locations use a path and one-based line and character column; tabs count as
one character rather than their display width. Statements and diagnostics
point to the relevant source text. For supported packet templates, locations
refer to the original file, including partials and repeated loop bodies;
characters inserted by an expression map to the start of that expression.
Expressions that expand to multiple lines are rejected with a diagnostic.
Unsupported or malformed ERB tags point to the tag itself, including after
other interpolations. Invalid constraint modifiers do not replace the source
location of an earlier effective value. A missing tool partial is reported at
its render declaration, with the missing path in the message. Other missing
project or packet files use the missing path with line and column set to 1.

System and tool configurations identify their source file by path. A target's
`location` points to its configuration file when present, its declaration or
auto-discovery statement when no file exists, or the system file for a
fileless implicit target. The implicit origin also points to the system file.
Alias declarations retain their own location in the system configuration,
while an alias target's path identifies the original target file. Generated
reserved telemetry items and a command derived from valid `SYSTEM META`
telemetry use the originating packet's location. Default `SYSTEM META`
telemetry uses `ModelOrigin::SystemMetaTelemetry` and is anchored to the
diagnostic location: the conflicting command, invalid item, invalid packet, or
system configuration file when the telemetry is missing. Its generated command
uses the same anchor. Units and individual constraint values retain the
location of their declaration or latest override. Other scalar metadata can be
traced through the retained source statements rather than separate per-field
locations.

The source-location audit checks objects loaded from both fixtures and
diagnostic cases for configuration validation, malformed packets, overrides,
generic blocks, item modifiers, limits groups, unsupported templates, partials
and loops. End-to-end project tests cover missing files and diagnostics inside
included tools. Tests also cover Unicode indentation, malformed constraint
modifiers, invalid render forms and partial names (including nested partials),
appended-item offset overflow and errors following template substitutions.
Nested packet and tool partial tests verify malformed declarations,
unsupported expressions and missing files retain the innermost partial path,
line and column, including diagnostics repeated by expanded loop bodies.
They do not
exhaustively verify every malformed input or compare all diagnostics with Ruby.
Unreadable target discovery reports the `AUTO_DECLARE_TARGETS` statement;
packet-directory discovery errors report the affected directory.
Eleven pinned Ruby packet-diagnostic cases compare rejection and error line;
Rust also checks the source column. Four further cases compare duplicate-item
replacement and layout against Ruby, normalizing item names for comparison.
Ruby accepts an unterminated item-description quote in a separate reference
case; Rust diagnoses it and does not create an item from partial tokens.
Fourteen XTCE cases compare Ruby and Rust rejection for malformed XML, invalid
calibrator, alarm, enumeration and fixed-size values, and missing
parameter, argument and container references; Rust checks the source location.
Ruby supplies an XML parser error line for the malformed XML case but not for
the missing-reference cases.
Diagnostic messages, arbitrary ERB behavior, and every malformed declaration
are not yet compared.
Twenty-five Ruby-backed configuration cases now compare malformed values and
unknown keywords across system, target, launcher tool and packet contexts.
Ruby integer syntax is used for ports without imposing a `u16` range;
launcher numeric settings validate integer syntax without evaluating tool
runtime behavior. Additional Launcher, Telemetry Extractor and Table Manager
cases compare state-dependent and overloaded tool syntax.

## Intentional compatibility differences

Phase 1 retains the following explicit differences from COSMOS 4.5.2 Ruby:

- Ruby ignores a `LIMITS_GROUP_ITEM` that appears before any `LIMITS_GROUP`;
  Rust emits a source-located error. This prevents a declaration from silently
  disappearing. The model still loads subsequent valid groups.
- In the pinned malformed-input case, Ruby accepts an unterminated trailing
  item-description quote. Rust emits an unterminated-quote diagnostic, points
  to the opening quote, and creates no partial item. This favors deterministic
  tokenization and avoids success-shaped partial models.
- Packet discovery follows regular files and file symlinks but intentionally
  does not recurse into directory symlinks. This avoids cycles and duplicate
  files caused by linked directory trees. Tool configuration and target
  discovery retain their separate traversal rules.
- General Ruby ERB, custom Ruby class construction and conversion/processor
  execution are intentionally unsupported. Phase 1 records declarations and
  compares `to_config` projections where available.
- Ruby accepts arbitrary-size integer persistence and threshold overflow to
  infinity; Rust reports persistence outside `i128` and non-finite thresholds.
  These range differences are covered by differential tests.

## Verification

Run from the repository root:

```powershell
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
python scripts/validate-corpus.py
python -m unittest discover -s scripts -p "test_*.py"
```

The packet snapshot test compares both fixtures against Ruby-generated packet
membership, descriptions, byte order, flags, lengths, metadata, item layout,
effective item byte order, array dimensions, states, hazard and color details,
units, formats, identifiers, required, overflow and overlap flags, defaults and
numeric and symbolic bounds, plus effective read/write conversions.
Conversion comparisons cover
polynomial coefficients and named conversion classes and arguments in both
fixtures. Separate Ruby-backed cases cover segmented polynomials, generic
conversion bodies and metadata, and replacement ordering. The comparison
projects retained declarations into effective conversions; generic bodies are
normalized as the pinned Ruby parser reads them while the model retains the
original source. Named arguments are compared with Ruby's `to_config` output,
not arbitrary custom constructor state. Conversion execution is not tested.
Generic read and write conversion overrides are also compared with Ruby, both
within one packet file and when the override is loaded from another file.
Custom named read and write conversions are compared through Ruby's `to_config`
output for quoted arguments and replacements, including overrides in combined
and separate files. Rust retains class names and arguments but does not
instantiate or execute conversion classes.

The same snapshots compare item limits sets, threshold values, and the final
enabled and persistence settings, as well as processor names, classes, and
arguments. Focused Ruby-backed cases cover multiple and replaced limits sets,
disabled and green limits, and processor replacement. Processor arguments are
compared with Ruby's `to_config` output, including projected defaults for the
fixture's statistics and watermark processors. Limits and processors are not
executed by the Rust model.
Custom limits-response and processor class declarations are compared through
Ruby's `to_config` output, including replacement and quoted arguments. Rust
retains class names and arguments but does not instantiate custom Ruby classes.

Additional Ruby-backed cases cover threshold ordering, missing default sets,
conflicting states, command limits and selected persistence formats. Persistence
is limited to the model's `i128` range; Ruby integers are arbitrary precision.
Decimal thresholds support Ruby-style digit separators, including exponents,
and reject misplaced separators and trailing decimal points. Threshold strings
are normalized for numeric parsing; source statements retain the original
arguments. Ruby-backed cases also cover signed hexadecimal integers, fractional
and exponent forms, rounding, subnormal and underflow values, malformed forms,
and ordering. Ruby accepts arbitrary-size integer persistence and thresholds
that overflow to infinity; Rust diagnoses persistence outside `i128` and
non-finite thresholds. These intentional range differences are tested.

Limits response classes and arguments are also compared with Ruby snapshots.
Separate cases cover responses without limits, quoted arguments and replacement.
Arguments are compared with the response class's `to_config` output, which may
not preserve arbitrary custom constructor state. Class loading, response
execution, and custom Ruby class validation are not implemented.

Limits group names and membership are compared against Ruby for both project
fixtures. Separate Ruby-backed cases cover mixed case, repeated declarations,
duplicate members, empty groups and declarations spanning packet files. Rust
diagnoses an item without a preceding group, which Ruby ignores. Reference
cases compare cross-target membership order for explicit and automatic
declarations, aliases and nil aliases.

Ten Ruby-backed `SYSTEM META` cases compare packet fields, flags and metadata,
item layout, identifiers, descriptions and metadata for missing or invalid
telemetry, conflicting commands, extensions, reserved items and overrides.
The override case verifies packet and item metadata changes propagate to the
generated command. The model does not execute Ruby's runtime metadata
initialization or populate packet buffers.

Numeric constraint resolution supports Ruby's named integer and float
constants and `MIN`/`MAX` for supported item widths. Integer comparisons are
exact within the model's `i128` range; unsupported widths produce diagnostics.
The corpus README and Phase 0
documentation explain baseline regeneration; Ruby is not a Rust runtime
dependency.

## Phase 1 exit

The Phase 1 exit gate is closed for non-XTCE work:

- `demo/config` and `install/` load without unexplained differences.
- Every loaded model object covered by the corpus has a source location.
- Ruby references reproduce through `phase0/run.ps1`.
- Workspace tests, Clippy, corpus validation and Python checks pass.
- Intentional differences are documented above.

XTCE work is tracked separately in [TODO_XTCE.md](../../TODO_XTCE.md) and does
not block the completed Phase 1 gate.

The original gate is defined in the
[migration roadmap](03-migration-roadmap.md).
