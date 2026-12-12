# Development state

## Baseline audit · 1.3.0 → 1.4.0

Local development starts at `38ad1d4` (release `v1.3.0` plus the OCI publication workflow). The open issue query returned zero items. On Linux, Rust 1.94.0, `cargo test --workspace --locked` passed 99 tests. No new release or remote branch is part of this development series.

The sixteen crates separate ask/tell state, numerical algorithms, studies, adapters, storage and clients. The existing operating-point journal, seeded NSGA-II replay, queue receipts and table fitter are reusable. External process cancellation currently kills immediately. No solver snapshot is authenticated and table units come from configuration alone. See the [milestone inventory](docs/ROADMAP.md) and [technical debt](docs/TECHNICAL_DEBT.md).

Decision: extend version-one profiles using omitted-by-default policies. Put the process journal below study dispatch so GUI, CLI and SDK share acceptance rules. Keep the optimizer checkpoint separate from provider-owned recovery files. Next: add unit-aware checks on inputs and outputs, including cache and receipt replay. Baseline numerical evidence is in [the 1.3 report](docs/RELEASE_1.3.md).

## 1.4.0 · validation increment

Added exact-unit constraints, compensated balance checks, positive and bounded controls, named responses, measurements and objectives. Apply the same rules to live values, SQLite hits, receipts and queue replay. Added BOM handling, optional run/dataset/export evidence, batch logs and explicit MPH retention. Next: connect the persistence tracker to verified intermediate observations and exercise stop and recovery using an external process fixture.

## 1.4.0 · supervised execution

A per-attempt atomic checkpoint records the request, driver and tags, provenance, wall budget, phases, provider-reported simulation progress, measured resources, independent save digest and recovery lineage. Added stop, status, restart and field recovery, scalar pending-request binding, cooperative geometry and mesh gates and export checks. CLI and desktop use the same snapshot. The scripted fixture passed cooperative stop, forced timeout, interrupted budget, stale manifests, bad units and topology changes. Four 1.3 profile identities and a real cache hit matched the previous Linux kit. Direct COMSOL continuation and Windows host metrics require provider validation. Next: verify optimizer replay and the numerical gates.

## 1.4.0 · local gates

Rust 1.94.0 Linux x64. Formatting, strict Clippy, debug and release (103 tests each), release build, both feature combinations, rustdoc with warnings denied, extracted Linux kit and checksum, C/Python SDK, curves, adapters, supervision, engineering, adaptive studies and NumPy/SciPy references passed. The first compilation exposed a missing failure-code display arm. Clippy caught the generation bound and rustdoc caught a broken link. All were corrected and rechecked. The 1.3 and 1.4 optimizers returned identical fronts with 80 replayed receipts.

Matched synthetic heater, AMD EPYC 9V74, release binaries, 3 seeds, 15 launches and 15 cache hits per version. Median command time was 51.77 vs 55.76 ms cold and 35.26 vs 38.93 ms cached. Both maximum errors were 1.14e-13 °C. These measurements include startup, hashing and durable writes and are sensitive to host load. [Raw observations](benchmarks/execution-1.4/heater.json) · [Reproduction script](scripts/benchmark-execution.py)

The local changes are unreleased. Provider-confirmed recovery is tested with a synthetic process. Actual licensed runs and native Windows acceptance are open. Next: 1.4.1 CPU inventory, bounded tuning and matched GP prediction comparisons.

## 1.4.1 · hardware and numerical changes

Added `ntk-cli hardware` and a prediction policy for the Gaussian-process study. This host exposes five logical CPUs and a four-CPU cgroup quota. No accelerator was used. A warm tuning record selects a per-workload Rayon or sequential plan under the process cap. Nested Rayon calls run serially.

The symmetric covariance fill, one triangular solve and per-block scratch vector preserve the GLS mean correction. A near-degenerate Schur complement now triggers a bounded-jitter refit. The new near-duplicate test matched a full refit. The first paired comparison at 32, 128 and 512 training points found maximum prediction deviations under 3e-13, with substantial variability in timing under build load. Next: repeat in isolation and record all version gates.

## 1.4.1 · local gates

Linux x64, Rust 1.94.0. Formatting, strict Clippy, rustdoc, all/default-disabled feature checks, 104 debug and 104 release tests, release build, Linux portable extraction, manifest, SDK and all 1.4.0 process and reference scripts passed. The tuning example ran and reused its hardware-specific plan. Actual Windows topology, GPU counters and licensed profiles remain external. [Benchmark and limitations](docs/HARDWARE.md)

Next: 1.4.2 couple inexpensive NSGA-II predictions to a verified cost-aware adaptive loop and test physical front separation.

## 1.4.2 · verified adaptive search

The adaptive driver shares feasibility and dominance with NSGA-II. Candidates and observations use distinct collections. The operating-point journal omits empty exclusions to keep 1.3 checkpoints compatible. New debug CLI tests covered 7 cold and 7 cached checks, failed-call accounting and rejection of a false sign change across a forbidden domain. Run the package and release tests before advancing. [Benchmark](benchmarks/adaptive-1.4.2/schaffer.json)

## 1.4.2 · local gates

Linux x64 with Rust 1.94.0 passed formatting, strict Clippy, rustdoc, 104 debug and 104 release tests, release build, both feature checks, Linux Portable SHA and extraction, SDK, curves, supervision, drivers, engineering and adaptive regression tests, 12 analytic checks and 12 SciPy comparisons plus the numerical and advanced reference suites.

In 64 Schaffer runs the median IGD was 0.23249 for the hybrid, 0.24695 for EI and 0.15371 for distance. The README now links versioned benchmark data. Limits include empirical single-objective stopping, sequential verification and estimated model memory. No releases or remote updates. Next: joint fidelity recommendations and uncertainty propagation in 1.5.0.

## 1.5.0 · response propagation and screening

Added a joint fidelity recommendation with compatibility checks. Reused the AHGP fit, external profile, Jansen estimator, randomized designs, Joe–Kuo sequence and Morris trajectories. The sensitivity crate owns independent transforms, empirical risk, Legendre regression, local gradients and paired bootstrap. Six sensitivity tests and the 107-test debug suite passed. Verified direct analytical and surrogate studies against exact moments, gradients and independent statistics. [Raw runs](benchmarks/uncertainty-1.5/results.json). Next: finish release, SDK, controlled process and package checks.

## 1.5.0 · local gates

Linux x64 with Rust 1.94.0 passed formatting, strict Clippy, rustdoc, both feature checks, 107 debug and 107 release tests, release build, Linux Portable SHA and extraction, SDK, curves, process supervision, solver adapters, engineering, adaptive and uncertainty regressions, SciPy, numerical and advanced references. CLI and SDK results matched exactly in the comparison panel. Local README and documentation links resolved.

At 256 points the median mean errors on x+y+xy were 0.02544 (Monte Carlo), 0.001385 (Latin hypercube) and 3.815e-6 (single Sobol design). The empirical intervals and chance constraints have limited coverage. External solver validation is still required. Next: 1.6.0 weighted bounded time-series inversion using the existing interpolation layer, including rank-deficiency diagnostics.

## 1.6.0 · weighted inversion and expression search

Implemented normalized bounded Gauss–Newton and LM, diagonal Tikhonov penalties, data-only SVD rank, covariance diagnostics and optional Metropolis posterior samples. Time series use existing linear, PCHIP or cubic interpolation. The new scalar discovery study uses a bounded grammar with unit checks, leave-one-out scoring and a complexity frontier. The first builds exposed an ambiguous damping type and ownership of the shared study configuration. Both were fixed before testing. The 109 debug tests passed and the independent noisy cooling fits agreed with SciPy within 1e-5. Next: check release results, the test solver, kit and SDK.

## 1.6.0 · local gates

Linux x64 with Rust 1.94.0 passed formatting, strict Clippy, rustdoc, both feature checks, 109 debug and 109 release tests, release build, Linux Portable SHA and extraction, SDK, curves, process supervision, solver adapters, engineering, adaptive, uncertainty and calibration regressions, SciPy, numerical and advanced references. CLI and SDK matched exactly. The external fixture estimated x=4 and replayed all evaluations from the cache.

Sixteen noisy fits differed from SciPy by at most 1.20e-7 per parameter. Time-grid interpolation dominated one held-out error even though training agreement was near machine precision. [Reproduction and limitations](docs/CALIBRATION.md). The user must verify real physical data and posterior mixing. Next: 1.7.0 controller and worker leases, local subprocess fault tests, resource scheduling and authenticated remote execution.

## 1.7.0 · worker transport and recovery

Implemented one-shot Rust workers over private local pipes, authenticated OpenSSH stdio and an optional network-disabled Podman runner. The controller schedules independent tasks, limits concurrent license use and validates artifacts before reuse. The local process fixture recovered after killing a worker, detected an edited artifact and serialized licensed jobs. A first script mismatch used 0.0 versus 0 in a fixture filename. The test now uses integer labels. The SSH fixture initially failed strict directory ownership checks. An isolated directory under the user's home resolved that without disabling verification. Linux loopback with temporary keys ran two jobs and rejected an unexpected server key. Next: finish package tests and measure the paired fixture after compiling.

## 1.7.0 · local gates

Linux x64 with Rust 1.94.0 passed formatting, strict Clippy, rustdoc, both feature checks, 111 debug and 111 release tests, release build, Linux Portable SHA and extraction, SDK, curves, process supervision, adapter, engineering, adaptive, uncertainty, calibration and cluster regressions and numerical references. The authenticated loopback check passed including host-key mismatch rejection. On the synthetic four-job fixture, one and two worker times were 1.935 and 0.975 seconds with zero output error. [Raw data](benchmarks/cluster-1.7/local.json). Remote hardware and Podman remain external. Next: 1.8.0 automatic GCI applicability, local hp decisions, solver capabilities and matched learned versus classical indicators.

## 1.8.0 · mesh control and local indicators

Added a four-grid convergence gate, least-cost selection, a tridiagonal Poisson fixture, h, p and hp line refinement, local residual and dual weights, and an optional learned score adapter. The first compilation caught a mismatched numeric literal for the degree count. After correction, 113 debug tests passed. Twelve held-out fields at 13 scalar degrees of freedom gave median L² errors of 0.02159 on a uniform grid and 0.01957 with an independent five-neighbor score. This is a small overlapping comparison. Next: confirm the external grid controls, SDK replay, release and portable checks.

## 1.8.0 · local gates

Linux x64 with Rust 1.94.0 passed formatting, strict Clippy, rustdoc, both feature checks, 113 debug and 113 release tests, release build, Linux Portable SHA and extraction, SDK, curves, process supervision, adapter, engineering, adaptive, uncertainty, calibration, cluster and mesh regressions and numerical references. The four measured grid controls were then served by the cache. Poisson error at 65 DOFs was 1.27834e-4 versus GCI 1.59741e-4. The portable package now includes versioned results and all 12 benchmark-section links resolved locally. [Source review](docs/MESH_CONTROL.md). OpenReview returned HTTP 403. The G-Adaptivity description and license were checked against its official repository instead. No external model code was included. Next: 1.9.0 reproducible projects, reports, Python analysis and desktop diagnostics.

## 1.9.0 · project records, reports and desktop controls

Added immutable study snapshots, tag filtering, comparison, archival and integrity-checked import. Reports include HTML, Markdown, PDF, LaTeX, CSV, JSON and a standalone SVG. Optional Python helpers use the existing ABI. The desktop can edit presets and load past configurations, view diagnostic series and stop the current controller by run ID. The workspace restarted after the initial CLI build. Existing changes and commits were intact.

114 debug tests passed, including a headless desktop frame. The first release kit passed cross-interface replay with exact equality, digest checks on all seven artifacts, a tamper rejection and the optional scientific Python integrations. The controller honored a targeted stop and restarted successfully. Next: finish the release suite and verify the final package.

## 1.9.0 · local gates

Linux x64 with Rust 1.94.0 passed formatting, strict Clippy, rustdoc, both feature checks, 114 debug and 114 release tests, release build, Linux Portable SHA and extraction, SDK, curves, process supervision, adapter, engineering, adaptive, uncertainty, calibration, cluster, mesh, project and numerical regression checks. CLI and SDK returned exactly 0.636491938067939 for the selected Poisson level. PDF text extraction and the NumPy, pandas, SciPy, Matplotlib and IPython helpers passed. Interactive OS windows and LaTeX compilation remain outside the check. [Evidence](benchmarks/workflow-1.9/results.json). Next: 2.0.0 architecture review, optional typed stages, strategy selection and migration checks.

## 2.0.0 · shared experiment runner

The new `workflow` study composes scalar and Pareto domains, an optional configured solver, staged evaluation and adaptive sampling, propagation and candidate confirmation. The planner records effective choices, reasons and call reservations. It reuses the 1.x algorithms, project renderer and ABI. Strict Clippy and 119 debug tests passed, including disabled stages, manual strategy, failed acceptance, cancellation and reproducible parallel prediction. The seed-610 offline job used 16 calls and its two confirmed points had maximum absolute objective error 0.000359. Next, verify signed-off data paths against 1.9.0, complete release tests and document the strategy and remaining scientific coverage.

## 2.0.0 · interface and replay

Added the desktop preset and Python helper and kept the v1 envelope. The first release run passed 119 tests in each profile, documentation, formatting, strict Clippy, both feature checks and all Linux portable validators. Linux GUI startup, window visibility and workspace SQLite passed under Xvfb after the first display connection failed. The new 48-call search reproduced all eight ordered NSGA-II fronts from the 1.9.0 kit. Median IGD was 0.05726. The synthetic heater served both repeated requests from cache and rejected incompatible units. The first MinGW build exposed a Unix-only mutation warning in the CLI worker. Next, rebuild Windows after removing the warning, check the ZIP and finish the scientific coverage inventory.

## 2.0.0 · portable startup

The Windows cross-build with Rust 1.94.0 and MinGW GCC 14 passed strict cross-target Clippy. The worker now creates its directory with Unix mode 0700 only on Unix and uses the platform default on Windows. The extracted ZIP ran under Wine 10 and Xvfb with no developer tools on the application path. Both executables returned their versions. The offline workflow, visible desktop window and workspace SQLite integrity passed. This checks compatibility under Wine. Native Windows and real engineering providers remain on the external checklist. Next, finish the scientific panel, repeat the gates and package the final documentation.

## 2.0.0 · matched scientific experiments

Added eight scalar functions, ZDT1, DTLZ2, WFG4, six surrogate cases, a nearly singular GP covariance solve, independent sparse Poisson verification and nine manufactured engineering integrals. The Rust example's known solutions passed debug and release testing. All 88 paired optimization runs and 48 holdout runs completed. Differential evolution had a larger median Branin gap than random sampling. For Ishigami the global GP had median R² of −0.5292 and nominal observation coverage of 35.16%. Independent calibration reached 95.31% with median width 20.31. Stored all results including poor cases in the [scientific panel](docs/SCIENTIFIC_BENCHMARKS.md). Next, check links and package the final archive pair.

## 2.0.0 · development handoff

The active branch is `development/ntk-2` based on `38ad1d4`. The workflow and benchmark data are included in the 2.0.0 source. The [release page](https://github.com/aristarholysKB/Numerical-Toolkit/releases/tag/v2.0.0) provides the versioned downloads and checksums. [Version table](README.md#benchmarks-by-version) · [API and migration](docs/WORKFLOW.md) · [Scientific results](docs/SCIENTIFIC_BENCHMARKS.md)

The repeat Linux run passed formatting, strict Clippy, 119 debug tests, 119 release tests, rustdoc, all-feature and no-default-feature checks, the optimized build and all portable scripts. The scientific reference example has one additional test, run separately in both modes. The unpacked applications passed the C and Python SDK, curves, process supervision, adapters, engineering, adaptive search, uncertainty, calibration, cluster, mesh, project, workflow and independent SciPy regression checks. Windows x64 compiled with MinGW. Wine 10 ran the desktop and CLI. Both packaging paths now include the historical reports, benchmark evidence and validation scripts linked by the documentation.

Outstanding work includes native Windows and MSVC runtime validation, physical worker and Podman runs, licensed integration tests, device measurements, higher-dimensional FEM and a restart journal spanning workflow stages. The fixed-kernel model also needs further work on noisy and non-smooth cases. The paired covariance study reused 40 holdouts and reduced median RMSE in all five single-fidelity cases. Ishigami median R² rose to 0.446 with a calibrated interval width of 13.03. Next, time full adaptive runs at several training sizes and compare measured solution quality before changing the planner's default model. On a Windows workstation follow the [validation checklist](docs/VALIDATION_EXTERNAL.md) with the extracted kit.
