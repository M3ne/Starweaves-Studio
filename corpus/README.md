# Phase 0 compatibility corpus

The corpus pins the COSMOS 4.5.2 source revision used for baseline fixtures.
The project fixture paths are copied from that revision:

- `demo/config`
- `install/config`

The copied configuration trees are project fixtures, not a source checkout.
The manifest records the upstream repository, tag, and commit so the fixtures
can be reproduced.

The golden artifact categories are intentionally marked `pending` until the
Ruby 2.4-era baseline can be executed. The current repository has no Ruby
runtime, so command bytes, decoded telemetry, limits transitions, packet logs,
replay sequences, server responses, and configuration diagnostics are not
fabricated here.

Run `python scripts/validate-corpus.py` to validate the manifest and fixture
paths. Run `python scripts/differential-harness.py --help` for the
Ruby-versus-Rust comparison interface.
