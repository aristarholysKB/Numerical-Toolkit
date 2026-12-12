# Development state

## Baseline audit · 1.3.0 → 1.4.0

Local development starts at `38ad1d4` (release `v1.3.0` plus the OCI publication workflow). The open issue query returned zero items. On Linux, Rust 1.94.0, `cargo test --workspace --locked` passed 99 tests. No new release or remote branch is part of this development series.

The sixteen crates separate ask/tell state, numerical algorithms, studies, adapters, storage and clients. The existing operating-point journal, seeded NSGA-II replay, queue receipts and table fitter are reusable. External process cancellation currently kills immediately. No solver snapshot is authenticated and table units come from configuration alone. See the [milestone inventory](docs/ROADMAP.md) and [technical debt](docs/TECHNICAL_DEBT.md).

Decision: extend version-one profiles using omitted-by-default policies. Put the process journal below study dispatch so GUI, CLI and SDK share acceptance rules. Keep the optimizer checkpoint separate from provider-owned recovery files. Next: add unit-aware checks on inputs and outputs, including cache and receipt replay. Baseline numerical evidence is in [the 1.3 report](docs/RELEASE_1.3.md).

## 1.4.0 · validation increment

Added exact-unit constraints, compensated balance checks, positive and bounded controls, named responses, measurements and objectives. Apply the same rules to live values, SQLite hits, receipts and queue replay. Added BOM handling, optional run/dataset/export evidence, batch logs and explicit MPH retention. Next: connect the persistence tracker to verified intermediate observations and exercise stop and recovery using an external process fixture.

## 1.4.0 · supervised execution

A per-attempt atomic checkpoint records the request, driver and tags, provenance, wall budget, phases, provider-reported simulation progress, measured resources, independent save digest and recovery lineage. Added stop, status, restart and field recovery, scalar pending-request binding, cooperative geometry and mesh gates and export checks. CLI and desktop use the same snapshot. The scripted fixture passed cooperative stop, forced timeout, interrupted budget, stale manifests, bad units and topology changes. Four 1.3 profile identities and a real cache hit matched the previous Linux kit. Direct COMSOL continuation and Windows host metrics require provider validation. Next: verify optimizer replay and the numerical gates.
