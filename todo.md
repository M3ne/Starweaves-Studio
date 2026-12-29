# Phase 0  - Baseline and Acceptance Corpus

- [x] Create this Phase 0 activity list.
- [x] Inspect the migration plan and current-state documentation.
- [x] Identify the Phase 0 baseline commands and acceptance corpus requirements.
- [x] Capture the current repository and build/test baseline.
- [x] Create or update the acceptance corpus for the migration.
- [x] Run the acceptance corpus against the current implementation.
- [x] Record baseline results, gaps, and next actions.
- [x] Verify the Phase 0 deliverables and summarize completion.
- [x] Generate the Ruby 2.5 COSMOS 4.5.2 golden corpus.
- [x] Generate the configuration, API, interface, and source inventory.
- [x] Promote reproducible golden artifacts and binary packet log.
- [x] Configure differential cases for every artifact category.
- [x] Add the reproducible Phase 0 Docker runner.
- [x] Close the Phase 0 exit gate.

# Phase 1
- [x] Limits groups: compare membership against Ruby.
- [x] Source-location audit: verify fixture objects and representative diagnostics.
- [x] Diagnostic coverage: test configuration, packet, override, partial and template error locations.
- [x] Diagnose malformed loop headers, unmatched template ends and unsupported ERB comments.
- [x] Verify inline ERB and rejected-constraint-modifier diagnostic locations.
- [x] Audit project-loading, limits-group, modifier and empty-loop diagnostic locations.
- [x] Diagnose ignored Ruby-like lines, unsupported configuration ERB and target discovery failures.
- [x] Discover nested packet definitions and report unsupported XTCE files.
- [x] Compare representative packet diagnostics and locations against Ruby.
- [x] Audit invalid render forms, nested partial names and appended-item offset overflow locations.
- [x] Generated objects and overrides: cover SYSTEM META fallbacks.
- [x] Create implicit SYSTEM target and load its available configuration and packet files.
- [x] Compare duplicate-item replacement and limits groups across packet files with Ruby.
- [x] Compare cross-target limits-group ordering for explicit, automatic and aliased targets with Ruby.
- [x] Preserve generic conversion override bodies and compare them with Ruby.
- [x] Diagnose unterminated quotes without creating items from partial tokens.
- [x] Compare selected limits declaration validation and persistence formats with Ruby.
- [x] Compare decimal limits threshold formats, ordering and diagnostic locations with Ruby.
- [x] Support the optional target filename in `DECLARE_TARGET` and compare it with Ruby, including aliases.
- [x] Capture a basic Ruby XTCE reference fixture.
- [x] Load basic scalar XTCE telemetry and compare the reference fixture with Ruby.
- [x] Compare scalar XTCE commands, polynomial calibration and static alarm limits with Ruby.
- [x] Compare fixed telemetry arrays and simple base-container inheritance with Ruby.
- [x] Compare fixed command arrays, base commands and argument assignments with Ruby.
- [x] Compare enumerations, units, fixed strings and binary fields, and integer container restrictions with Ruby.
- [x] Compare fixed entry offsets and mixed and inherited byte orders with Ruby.
- [x] Compare direct integer equality restrictions and selected malformed XTCE values with Ruby.
- [x] Check source-located diagnostics for unsupported dynamic XTCE sizes and offsets.
- [x] Compare malformed XTCE XML and missing-reference diagnostics with Ruby.
- [x] Compare additional malformed packet declarations and unknown keywords against Ruby.

## Phase 1 remaining work (excluding XTCE)

Use the pinned COSMOS 4.5.2 Ruby reference for comparisons. Add focused
regression cases and document intentional differences; do not treat Ruby class
execution, packet encoding or telemetry decoding as Phase 1 requirements.

### Limits and numeric validation

- [x] Compare and support Ruby-compatible hexadecimal limits thresholds,
  including signed values, fractional/exponent forms, malformed values and
  threshold ordering; preserve source arguments and diagnostic locations.
- [x] Compare remaining limits numeric edge cases, including overflow and
  persistence values outside Rust's `i128` range; resolve or explicitly
  document any supported-range differences.

  Ruby accepts arbitrary-size persistence and floating-point overflow to
  infinity; Rust reports a source-located error for persistence outside `i128`
  or non-finite thresholds. These differences are covered by reference cases.

### Model comparisons

- [x] Compare custom limits response and processor class declarations and
  arguments against Ruby, including replacement and quoted arguments; document
  what cannot be inferred without executing custom Ruby classes.
- [x] Compare custom named conversion declarations and arguments with Ruby,
  including read/write conversions and overrides.
- [x] Audit remaining model fields in the demo and install fixtures against
  Ruby and extend snapshots for fields not yet compared.
- [x] Compare additional generated objects and override interactions beyond
  the covered `SYSTEM META` and implicit-target cases.

### Diagnostics, templates and tool configuration

- [x] Expand Ruby differential cases for malformed values and unknown keywords
  in system, target, tool and packet contexts; check rejection, error line and
  Rust source column, and compare messages where practical.
- [x] Audit source locations for remaining malformed declarations and
  unsupported templates, including nested partials and expanded loop bodies.
- [x] Inventory template constructs used by existing projects; implement the
  required subset or explicitly document unsupported constructs and verify
  their source-located diagnostics. General Ruby ERB is not currently supported.
- [x] Compare context-dependent tool syntax and arity with Ruby; implement or
  document unsupported tool semantics without imposing global rules on
  overloaded keywords.
- [x] Review and document known intentional differences, including orphaned
  limits-group items, unterminated quotes and directory symlink discovery.

### Exit gate

- [x] Reproduce the Ruby references and run the Phase 1 verification commands;
  confirm demo and install load without unexplained differences and loaded
  objects have source locations. Update the Phase 1 documentation.

Remaining XTCE compatibility is deferred and excluded from this gate; see
[TODO_XTCE.md](TODO_XTCE.md).

Phase 1 is complete with the exception of the explicitly deferred XTCE
compatibility work tracked in `TODO_XTCE.md`.