# XTCE work for Phase 1

The non-XTCE Phase 1 gate is complete. This checklist tracks the explicitly
deferred XTCE compatibility work that remains for future programming sessions.
See the [Phase 1 notes](docs/cosmos-rust-port/phase1-configuration-model.md),
[roadmap](docs/cosmos-rust-port/03-migration-roadmap.md), and
[general checklist](todo.md).

The current loader covers a subset of XTCE, including fixed layouts, scalar
and array items, simple inheritance, integer equality restrictions, polynomial
calibration, and static warning/critical alarms. See the Phase 1 notes for
the precise supported subset.

## Activities

### 1. Establish compatibility requirements

- [ ] Inventory XTCE constructs used by representative project files and
  compare them with the current parser and the pinned COSMOS 4.5.2 parser.
- [ ] Identify the applicable XTCE schema/version and document the intended
  supported subset and any deliberate differences from Ruby.
- [ ] For constructs Ruby ignores or approximates, decide whether to support
  their actual semantics or reject them explicitly; do not infer correct
  semantics from Ruby's silence.

### 2. Dynamic sizes and offsets

- [ ] Design a source-located model for dynamic values and references,
  including the distinction between fixed and runtime-dependent layouts.
- [ ] Implement the chosen dynamic string/binary sizes, array dimensions and
  entry offsets without substituting a fixed size or dropping the reference.
- [ ] Define how references, ordering, inheritance, minimum packet length,
  overflow and invalid or cyclic dependencies are handled.
- [ ] Add cases for telemetry and commands, malformed references, boundary
  values and any unsupported dynamic forms. Keep unsupported forms diagnosed
  until their semantics are implemented.
- [ ] Identify the work needed by the Phase 2 codec to evaluate dynamic layouts;
  retaining a model expression alone is not runtime support.

### 3. Restrictions and inheritance

- [ ] Inventory required comparison operators, logical combinations and
  reference forms beyond direct and list-based integer equality.
- [ ] Extend the model and parser to retain their semantics, rather than
  treating non-equality conditions as packet IDs.
- [ ] Test inherited telemetry containers and commands, multiple conditions,
  invalid values and references, source locations, and unsupported forms.

### 4. Alarms and calibrators

- [ ] Inventory required alarm severities, ranges, contextual conditions and
  calibrator forms beyond the existing static warning/critical ranges and
  polynomial conversion.
- [ ] Extend the model where necessary so conditions, values, units and source
  locations are not lost. Define what Phase 1 stores and what later runtime
  phases must evaluate.
- [ ] Add representative valid, boundary and malformed cases, including
  inheritance or context interactions where applicable.

### 5. Remaining types and XML constructs

- [ ] Compare the parser's supported types, encodings, references, namespaces
  and element/attribute handling against the chosen compatibility scope.
- [ ] Implement needed forms incrementally and add source-located diagnostics
  for forms that remain unsupported. Do not silently discard information.
- [ ] Verify fixed-layout behavior, command defaults, arrays, inheritance and
  per-item byte order still match existing reference fixtures.

### 6. Diagnostics and exit review

- [ ] Expand Ruby-backed malformed-input comparisons beyond the current
  cases; record intentional differences in rejection, messages and locations.
- [ ] Audit XML path, line and column for invalid values, missing references,
  unsupported constructs and inherited definitions. Verify a file with errors
  contributes no partial packet models.
- [ ] Add project-level loading tests for new XTCE behavior and update the
  Phase 1 notes, reference documentation and checklists.
- [ ] Review remaining XTCE differences against the agreed scope and the Phase 1
  exit gate. Do not mark the overall phase complete solely because this list
  is complete.

## Instructions for future work

1. Inspect [the XTCE parser](crates/cosmos-model/src/xtce.rs), the
   [packet model](crates/cosmos-model/src/lib.rs) and existing tests before
   changing behavior. Preserve source locations and existing non-XTCE models.
2. Make one coherent feature change at a time. Add a small reference fixture
   and focused tests covering both successful behavior and malformed or
   unsupported input. Compare against pinned Ruby where it implements the
   behavior; document divergences where it does not.
3. Keep the model truthful: do not flatten dynamic expressions, mixed byte
   orders or conditional restrictions into misleading fixed values. Retain
   diagnostics for unsupported input and avoid partial successful models.
4. Update the relevant `phase0/xtce-*.xtce` and `phase0/xtce-*.rb` fixtures,
   `corpus/golden/xtce_*.json`, and, when adding a reference, the Dockerfile
   and runner. See [Phase 0 baseline generation](phase0/README.md).
   The full runner regenerates multiple corpus artifacts, so inspect its
   changes rather than overwriting unrelated work.
5. Run the smallest relevant tests during development, then validate the
   broader impact. From the repository root:

   ```powershell
   cargo fmt --all -- --check
   cargo test -p cosmos-model xtce
   cargo test --workspace --all-targets
   cargo clippy --workspace --all-targets -- -D warnings
   $env:PYTHONDONTWRITEBYTECODE = '1'
   python scripts\validate-corpus.py
   python -m unittest discover -s scripts -p 'test_*.py'
   ```

6. Reproduce affected Ruby snapshots using the pinned Phase 0 environment and
   inspect the final diff. Report what is verified and what remains open.
