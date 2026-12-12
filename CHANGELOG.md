# Changelog

## 2.0.0 · Unified experiments · local development

- Compose optional sensitivity screening, design, evaluation, modeling, sampling, optimization, risk, confirmation and project reports. Inspect the chosen methods and request reservations before interpreting results.
- Run the same study from the GUI, CLI, Python helper or C ABI v1. The 1.x study formats continue to work. [Workflow and migration](docs/WORKFLOW.md) · [Portable builds](docs/PORTABLE_BUILD.md)
- Compare eight scalar functions, three multiobjective families and six prediction panels. The fixed-kernel model undercovers several test cases. Review [the measurements and limitations](docs/SCIENTIFIC_BENCHMARKS.md) before relying on its intervals.
- Windows x64 cross-builds passed startup under Wine. Native Windows, commercial models, real distributed installations and device-specific acceleration require separate checks.

## 1.9.0 · Scientific workflow · local development

- Organize experiments into tagged projects, compare numeric metrics and archive or transfer checked numerical records. Generate HTML, Markdown, PDF, LaTeX, CSV and JSON.
- Edit parameters and review plots in the desktop app. Inspect resources, stop and resume the queue, or use optional Python scientific helpers. [Project guide and report limits](docs/PROJECTS.md) · [Portable builds](docs/PORTABLE_BUILD.md)

## 1.8.0 · FEM error control and mesh adaptivity · local development

- Assess overlapping grid triples and select by cost or degrees of freedom after the GCI checks. Run a manufactured 1D Poisson problem, recorded grids or an installed solver.
- Refine a scalar line mesh under h, p and hp capability limits. Compare residual, goal-weighted and learned indicators. [Methods, references and limitations](docs/MESH_CONTROL.md) · [Portable builds](docs/PORTABLE_BUILD.md)

## 1.7.0 · Distributed computing · local development

- Dispatch independent studies or registered solver jobs across local, SSH or Podman workers. Schedule against resource descriptions and license counts.
- Detect failed workers, retry eligible jobs, deduplicate identical work and resume with SHA-256-verified results. [Operations and limits](docs/CLUSTER.md) · [Portable builds](docs/PORTABLE_BUILD.md)

## 1.6.0 · Inverse problems and calibration · local development

- Fit bounded parameters to incomplete, heteroscedastic time series. Compare Gauss–Newton and Levenberg–Marquardt, regularize and optionally sample a posterior.
- Inspect identifiability, correlations and validation residuals. Search a small dimensional grammar and review the error–complexity frontier. [Guide and benchmarks](docs/CALIBRATION.md) · [Portable builds](docs/PORTABLE_BUILD.md)

## 1.5.0 · Multi-fidelity and uncertainty · local development

- Choose an unsampled point and fidelity together. Check physics identities and count shared points between adjacent levels.
- Propagate independent distributions, compare empirical risk and chance constraints, estimate interactions and local sensitivities, and fit low-dimensional polynomial chaos expansions. [Guide and limitations](docs/UNCERTAINTY.md) · [Portable builds](docs/PORTABLE_BUILD.md)

## 1.4.2 · Adaptive surrogate optimization · local development

- Combine Latin sampling, AHGP, surrogate NSGA-II and solver confirmation. Record predicted and confirmed fronts separately and account for cold, cached and unsuccessful requests.
- Rank by curvature, local error or an experimental hybrid. Exclude forbidden regions from operating-point proposals and brackets. [Example, benchmarks and limits](docs/ADAPTIVE_PARETO.md) · [Portable builds](docs/PORTABLE_BUILD.md)

## 1.4.1 · Hardware and numerical performance · local development

- Inspect CPU, NUMA, affinity, SIMD and memory limits. Tune sequential and bounded parallel prediction for a particular workload.
- Form only the lower covariance triangle, reuse the query vector, evaluate posterior variance with one triangular solve and refit on unstable append. [Measurements and limits](docs/HARDWARE.md)

## 1.4.0 · Reliable FEM execution · local development

- Inspect live runs, stop cooperatively and distinguish an optimizer resume, provider-confirmed save, fresh restart and verified cache hit. Monitor attempt budgets, solver progress and saved time separately.
- Check like-unit balances, persistence rules, export provenance, named selections and mesh quality. Support UTF-8 BOM, COMSOL batch logs and explicit MPH retention.
- Checkpoint population and RNG position, replay 1.3 receipts and gate approximation exports on held-out RMSE and domain. [Operations and known limits](docs/RELIABLE_EXECUTION.md) · [Portable builds](docs/PORTABLE_BUILD.md)

## 1.3.0 · Adaptive Numerical Engine

- Fit multiple tabulated functions with one command, save complete formulas and standalone evaluators, and plot the full domain.
- Validate residual depth, interval quality and smooth local models. Add cost-aware batch recommendations and cross-validated multilevel fidelity transfer.
- Add typed execution failures, fidelity controls, resource pools, Pareto receipts, a one-dimensional mesh provider and CPU-only OCI builds. [Release report](docs/RELEASE_1.3.md)

## 1.2.0 · Engineering Optimization

- Added measured operating-point searches with reusable brackets, cost-aware proposals, solver receipts and resumable checkpoints.
- Added separate interpolation and extrapolation holdouts, physical-trend GP regression, fold-level AHGP diagnostics and labelled dense CSV output.
- Added constrained NSGA-II with min/max objectives and continuous or integer parameters through CLI, GUI and SDK v1.
- Replayed the tungsten experiment and translated repository and portable documentation into English. [Engineering guide](docs/ENGINEERING_1.2.md)


The versions follow Semantic Versioning. Up to 1.0, public APIs and status formats can vary between minor releases.

## 1.1.0 — Gaussian processes and COMSOL Batch

- Expanded GP kernels and trends, added hyperparameter tuning and factor updates, and exposed AHGP studies through the CLI, GUI and SDK v1.
- Independent calibration, budget point selection, Benchmark 006 playback and archival heater comparisons are added.
- The COMSOL adapter handles Windows paths, isolates the process environment, invokes a Model Method, captures diagnostics and cleans up its private input files. Industrial testing at a licensed facility remains open.
- The Rust module ntk_core::mesh defines an independent MeshAdapter contract for future adaptive grid integrations.

## 1.0.0 — Universal Engineering SDK

- Added SDK library for Linux and Windows, header C, Python module and JSON v1 schemas.
- Through a single contract, research is available, running and continuing to search for the root. Verifications include exchange between languages and four benchmark optimization tasks. [SDK Guidelines](docs/SDK.md)

## 0.5.0 — Advanced Numerical Toolkit

- Gaussian processes with a fixed or estimated average and standard deviation of the forecast are added.
- Bayesian search selects points for expected improvement. Two-tier optimization takes into account the cheap model and the correction of high-precision estimates.
- Morris global sensitivity, Sobol indices and table integration are available. Examples work in GUI and CLI. [Management](docs/ADVANCED_TOOLKIT.md)

## 0.4.0 — Numerical Acceleration

- Added four packages for optimization, parametric studies, interpolation and convergence analysis, their common performer is available from the GUI and the `ntk-cli study` team.
- Independent points of uniform, random, Latin and Sobol-planes can be run in parallel with separate working directories.
- Examples of tasks and models are supplied, including two-dimensional load optimization and maximum power check in ngspice. [Documentation](docs/NUMERICAL_ACCELERATION.md)

## 0.3.0 — 2026-12-01

- Added Generic Solver and launch profiles COMSOL Batch and ANSYS MAPDL Batch. The profile specifies the process, model, additional files, arguments, units, and format of the result.
- CLI and GUI perform automatic point-saving search. The CLI supports single assessment and sequential queueing.
- Time-outs, process cancellations, separate launch logs and a cache of confirmed results in SQLite appeared.
- Generic Solver is tested with ngspice 44.2 and the test volume of each integration is listed in the [report 0.3](STATUS-0.3.md).

## 0.2.0 — 2026-12-01

- Added desktop `ntk` on egui/eframe with a workspace for finding the root. Interface supports Russian and English.
- A synthetic heater and manual experiment are available in the desktop. The history of the accepted results is displayed in the table and on the graph of the non-binding module.
- Added `ntk-storage`. SQLite saves a full snapshot of the experiment, a waiting point, and a revision. When two windows conflict, the app prompts you to reread the record.
- Importing the full JSON state to SQLite via the `ntk --import` and exporting the current audit report to the CSV and JSON has been added. The workspace can be transferred with the `--workspace` key.
- Portable packages combine desktop and CLI. The build and validation results for each platform are listed in the [report 0.2](STATUS-0.2.md).

## 0.1.0 — 2026-12-01

- The independent Cargo Workspace is made up of five working crates.
- Typed queries and external solver results with units, metadata, status and convergence information are added.
- Implemented bisection and Brent–Dekker, control of input data, tolerances and computational budgets, history and reasons for stopping.
- Added serialized ask/tell protocol and save manual experiments between CLI launches.
- Added synthetic heater, comparison with a sweep of 0.5 kW and export CSV/JSON/SVG.
- Tests, reproducible measurements and Russian documentation were added.

Actual test results and support boundaries are given in `STATUS.md`. Issue 0.1 does not state integration with real engineering solvers.
