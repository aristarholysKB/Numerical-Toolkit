# Reproducing numerical experiments

Record the Git commit, lockfile, toolchain, build profile, CPU and operating system. Keep the original JSON, profile, input hashes, units, solver revision, seed, stopping tolerances, work limit, thread count and raw outputs together. Use a fresh workspace for a cold run. Repeat with the same workspace to measure cache hits separately. Retain the number of failed attempts and consumed wall time.

Use `cargo test --workspace --locked` and its `--release` counterpart. Build with `cargo build --workspace --release --locked`. The [validation instructions](VALIDATION.md) and [matched benchmark suite](BENCHMARKS.md) identify analytical references and historical observations. Run `python3 scripts/validate-adapters.py target/release/ntk-cli` for controlled process tests. Python is optional for application users.

Keep training and evaluation sets disjoint. Match expensive call limits, seeds, initial designs and stopping accuracy. For stochastic comparisons retain each paired result, summarize dispersion and identify the sampling unit and confidence interval method. Record skipped cases. Report wall time, process CPU time, resident memory and device memory only when the measurement is available. Label hardware, data source, precision and baseline for every speed comparison. Keep real licensed solver checks in a [separate log](VALIDATION_EXTERNAL.md).
