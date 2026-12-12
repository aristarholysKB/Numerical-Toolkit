# Reproducing numerical experiments

Record the Git commit, lockfile, toolchain, build profile, CPU and operating system. Keep the original JSON, profile, input hashes, units, solver revision, seed, stopping tolerances, work limit, thread count and raw outputs together. Use a fresh workspace for a cold run. Repeat with the same workspace to measure cache hits separately. Retain the number of failed attempts and consumed wall time.

Use `cargo test --workspace --locked` and its `--release` counterpart. Build with `cargo build --workspace --release --locked`. The [validation instructions](VALIDATION.md) and [matched benchmark suite](BENCHMARKS.md) identify analytical references and historical observations. Run `python3 scripts/validate-adapters.py target/release/ntk-cli` for controlled process tests. Python is optional for application users.

Keep training and evaluation sets disjoint. Match expensive call limits, seeds, initial designs and stopping accuracy. For stochastic comparisons retain each paired result, summarize dispersion and identify the sampling unit and confidence interval method. Record skipped cases. Report wall time, process CPU time, resident memory and device memory only when the measurement is available. Label hardware, data source, precision and baseline for every speed comparison. Keep real licensed solver checks in a [separate log](VALIDATION_EXTERNAL.md).

## 2.0.0 replay

Use [the scientific panel](SCIENTIFIC_BENCHMARKS.md) for seed-level statistics and [the workflow example](WORKFLOW.md) to compare execution paths. Rebuild the 1.9.0 reference at `b772acc` in a separate checkout with its own target directory. Pass its CLI to `scripts/validate-workflow.py --baseline-1-9` alongside `--kit` and an optional output file. The two jobs must agree exactly on every ordered point and objective. Variable hardware limits can change worker counts. Sorted output and fixed random streams keep the offline numerical choices deterministic.
