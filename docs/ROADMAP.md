# Development plan

## Inventory at 1.3.0 and milestones through 2.0

Statuses describe the audited baseline. [Development state](../DEVELOPMENT_STATE.md) records subsequent verified increments. [Reproduction](REPRODUCIBILITY.md) · [Engineering debt](TECHNICAL_DEBT.md) · [External validation](VALIDATION_EXTERNAL.md)

| Target | Status | Scope and evidence |
|---|---|---|
| 1.4.0 | implemented | Operating-point intent, pending scalar searches, queue receipts, seeded Pareto replay, verified cache, private model staging, timeout and process groups. Multi-column approx includes cross-validation, formulas, plots, training domain and extrapolation flags. |
| 1.4.0 | partially implemented | CLI and GUI cancellation, progress, resource slots, residual limits, structured failures, unit checks, COMSOL study and method drivers, export selectors and input cleanup. |
| 1.4.0 | requires redesign | Immediate termination, solver-specific continuation, separation of progress from persisted state and of control settings from actual measurements. |
| 1.4.0 | missing | Cooperative stop, simulation checkpoints, live resources and empirical ETA, physics and persistence rules, topology evidence, BOM handling across formats and stale-export binding. |
| 1.4.0 | requires external validation | Windows COMSOL 6.4 recovery, protected Java API, physical selections, vendor logs and MPH retention, ANSYS licensing. |
| 1.4.1 | implemented | Fixed-kernel quadratic Cholesky append, immutable fitted factors, jitter and pivot diagnostics, triangular solves and Rayon sampling. |
| 1.4.1 | partially implemented | Processor availability, graphics discovery, thread limits, dense storage bounds and serial repeated predictions. |
| 1.4.1 | missing | Topology, NUMA, processor groups, SIMD/backend inventory, GPU and memory limits, measured tuning cache, blocked prediction and kernel profiling. Evaluate BLAS, sparse storage and mixed precision only with evidence. |
| 1.4.2 | implemented | NSGA-II, AHGP, EI, PI, confidence bounds, variance, distance, costs and independent feasibility. Multi-bracket operating-point search and verified Brent fallback. |
| 1.4.2 | partially implemented | Wall, count, memory and concurrency limits, cache accounting, cost-sensitive root proposal and duplicate filtering. |
| 1.4.2 | missing | Joint DOE, predicted and confirmed fronts, learned costs, normalized curvature/local-error hybrid, equal-budget ablations and unified accuracy, uncertainty and improvement stops. |
| 1.5 | implemented | Scalar multilevel GP discrepancy with fallback, Morris, Sobol first/total indices, random, Latin hypercube and Sobol designs. |
| 1.5 | partially implemented | Colocated fidelity transfer and next-level selection, univariate local sensitivity, independent designs and bounded acquisition. |
| 1.5 | missing | Joint fidelity and point choice, normalized sensitivities, interactions and bootstrap, distribution transforms, uncertainty propagation, quantiles, violation probabilities, robust objectives, chance constraints, CVaR and experimental PCE. |
| 1.6 | partially implemented | Least-squares curve families, physical fitting constraints, interpolation, bounded search and model export. |
| 1.6 | missing | Weighted nonlinear time-series inversion, Gauss–Newton, LM, regularization, Bayesian calibration, identifiability and uncertainty diagnostics, dimensional symbolic search and error–complexity frontier. |
| 1.7 | partially implemented | Local queues, receipts, process slots, SQLite catalogue and Podman packaging. |
| 1.7 | missing | Controller, resource and license scheduler, worker leases, heartbeat, rescheduling, artifact transfer, cost-aware placement, authenticated remote transport and local multiprocess fault tests. |
| 1.8 | implemented | Richardson extrapolation, observed order, GCI and overlapping geometric refinement checks. |
| 1.8 | partially implemented | Scalar line mesh adaptation with error bands, cost and size bounds. |
| 1.8 | missing | Automated convergence and least-cost mesh choice, hp, residual and goal indicators, optional learned mesh comparison with classical methods. AMBER, ASMR++ and G-Adaptivity require license and reference audits. |
| 1.9 | partially implemented | Desktop catalogue and resume, C ABI v1, Python ctypes, CSV, JSON, HTML, plots, CLI and GUI study runner. |
| 1.9 | missing | Project archives, tagging and comparisons, notebook and array helpers, automatic multi-format reports including PDF and LaTeX, guided workflow and interactive diagnostics. |
| 2.0 | requires redesign | Unify typed problems, parameter and observable metadata, validation, budgets, resources, evaluators, surrogates, acquisition, experiments, results and artifacts over the existing study dispatcher. |
| 2.0 | missing | Optional ordered stages, explainable strategy selection, manual override and public compatibility/migration checks. |
| All | partially implemented | Analytical functions, reference methods, archival replay, timing, memory and calibration panels. Extend to WFG, sparse and ill-conditioned systems, PDEs, repeated stochastic comparisons with uncertainty and efficiency metrics. |
| All | requires external validation | Licensed engineering models, accelerator and remote host measurements. |

## 1.4.0 · local implementation

Implemented the shared run journal, explicit field recovery protocol, cooperative stop, CLI and desktop monitor, physical rules, topology gates, export evidence, deterministic optimizer checkpoints and curve export thresholds. Windows, resource telemetry for proprietary providers and native vendor semantics require external validation. [Protocol](RELIABLE_EXECUTION.md) · [Test record](../DEVELOPMENT_STATE.md)

## 1.4.1 · local implementation

CPU discovery and bounded prediction tuning, lower-triangular covariance construction, incremental-pivot fallback and batched prediction passed the Linux gates. Optional device acceleration remains subject to accuracy and speed evidence. [Profile and measurements](HARDWARE.md)

## Historical releases

## 0.1 — Numerical Foundation

Working foundation: core contracts, bisection and Brent–Dekker, ask/tell, CLI, synthetic solver, export, tests and measurements, the results of which are stored in the [report 0.1](../STATUS-0.1.md).

The following tasks within the roots are: Secant, Newton–Raphson, and Ridder; each has its own applicability conditions, budgets, diagnostics, and independent reference tasks. The addition of methods should not change the contract of the external solver.

## 0.2 — Portable Desktop

Implemented GUI on egui/eframe, manual continuation of experiments, automatic start of synthetic heater, table and graph. SQLite stores the history and waiting point. Workspace and export directory is selected by the user. Full JSON state CLI can be imported through `--import`. Prepared packing methods GUI together with CLI for Linux x86_64 and Windows x64. Approved platforms, launch results and dimensions are given in [report 0.2](../STATUS-0.2.md).

## 0.3 — Solver Connect

Generic Solver, COMSOL Batch and MAPDL Batch have been implemented, sequential queue, cancellation, timeouts and cache. Automatic root search is available in CLI and GUI. Generic Solver has been tested on ngspice 44.2. Process protocol has been tested for COMSOL and MAPDL. To complete the verification of these two integrations, run reference models on licensed installations. [Report 0.3](../STATUS-0.3.md)

## 0.4 — Numerical Acceleration

External studies are available through the GUI and `ntk-cli study`. Independent sweep points are performed through the Rayon pool. [Study guide](NUMERICAL_ACCELERATION.md) · [Protocol 0.4](../STATUS-0.4.md)

- `ntk-optimize`: Golden Section and Brent Minimization, followed by Nelder–Mead, Powell, L-BFGS-B, Differential Evolution, CMA-ES; Boundaries, min/max and budget.
- `ntk-sampling`: Uniform/Random, LHS, Sobol, and Adaptive Sweep. Local interpolation error does not guarantee the detection of all features of an unknown function.
- `ntk-interpolation`: linear interpolation, splines, PCHIP, regression, Chebyshev, least squares and RBF.
- `ntk-convergence`: Richardson, GCI, observable order, spatial/temporal convergence and sensitivity to settings.
- Parallel execution of independent tasks; nalgebra and Rayon are entered where they are required by the algorithm.

## 0.5 — Advanced Numerical Toolkit

Gaussian process regression and conventional kriging, Bayesian optimization for expected improvement, two-tier optimization with GP correction and global sensitivity of Morris and Sobol. Table numerical integration is implemented. Anderson/Aitken requires an iterative mapping contract, and to regularize inverse tasks requires an observation operator, a noise model and a regularization selection criterion. These capabilities remain promising. [Description of methods](ADVANCED_TOOLKIT.md) · [Protocol 0.5](../STATUS-0.5.md)

## 1.0 — Universal Engineering SDK

SDK v1 provides ABI C, Rust interface, optional Python module and JSON schemas. All types of numerical research and step-by-step root search are supported. Verification covers analytical problems, batch runs and calls to the finished library by C- and Python clients. [SDK Guidelines](SDK.md) · [Protocol 1.0](../STATUS.md)

## Release criteria

Each milestone requires a runnable example, tests, formatting, Clippy, a portable build and recorded measurements. Industrial integration also requires validation with the corresponding external solver and model.

## 1.1 · Surrogate modeling

Shipped GP kernels, trend estimation, ARD, incremental updates, fold-local tuning, hierarchical model selection, independent interval calibration and budgeted active sampling. [Evidence and limitations](SURROGATES_1.1.md)

## Engineering Optimization and subsequent releases

| Version | Capability | Status | Acceptance criterion |
|---|---|---|---|
| 1.2 | Measured operating point | Implemented | Restore both endpoints and continue a verified Brent step after a crash without a duplicate solve |
| 1.2 | Small-sample surrogate comparison | Implemented | Separate measured interpolation and extrapolation errors, and label all rows in a dense sweep |
| 1.2 | NSGA-II and constrained Pareto front | Implemented | Check feasibility, nondominance, coverage of a known front and the evaluation budget |
| Follow-up to 1.2 | NSGA-III | Planned | Verify reference-direction coverage on a many-objective DTLZ problem |
| Follow-up to 1.2 | MOEA/D | Planned | Compare a decomposition front to an independently computed reference at equal budget |
| Follow-up to 1.2 | Multi-objective Bayesian optimization | Planned | Demonstrate feasible hypervolume improvement on held-out evaluations |
| 1.3 | Constrained Bayesian proposals | Implemented for independent scalar constraints | Check feasibility predictions and count objective and constraint evaluations separately |
| Follow-up to 1.2 | Robust optimization | Planned | Verify worst-case or risk-quantile performance on independent perturbations |
| Follow-up to 1.2 | Trust-region optimization | Planned | Check radius updates, acceptance and bounded convergence against reference problems |
| 1.2 and follow-up | Mixed and conditional variables | Continuous and integer coordinates supported in NSGA-II. Categorical and conditional variables planned | Enforce integral coordinates now. Test inactive branches and categorical choices before shipping them |
| 1.3 and later | PlasmaMesh and adaptive fidelity | Fidelity and line mesh implemented. PlasmaMesh provider planned | Run a real mesh adaptation, track model/mesh identities, check discretization error and verify accuracy versus cost |
| 1.7 | Distributed execution | Planned | Recover interrupted remote jobs, deduplicate results and enforce license/concurrency limits |
| Later research | POD/ROM | Planned | Build a basis on training snapshots and validate projection and output errors on independent full-order solutions |
| Later research | Automatic algorithm selection across study types | Planned | Compare selection with fixed methods using held-out problem families and equal budgets |

For 2.0 we propose validating the complete local and distributed workflow on reference engineering problems, with a documented upgrade path for saved 1.x studies and SDK clients. These are planning targets. No release date has been set.

Each shipped method needs a normal CLI/GUI/SDK entry point, a portable example, regression coverage and an independent numerical check. [1.2 acceptance](ENGINEERING_1.2.md)

## Adaptive engine follow-up

Track licensed-solver acceptance separately from the local process contract. Profile cross-fitted depth searches under a fixed accuracy and wall-time budget. The present local expert has one split. Recursive local cascades need boundary and data-scarcity tests. Windows hard process-memory enforcement needs native job-object tests.

| Experimental direction | Gate before implementation or promotion |
|---|---|
| Symbolic regression | Domain-safe expression search, held-out accuracy and a measured complexity budget |
| Physics-informed AHGP | Validated differential or integral operators and independent physical reference data |
| Sparse GP and inducing points | Bound uncertainty and error loss against exact GP at the same memory budget |
| Recursive local cascades | Measure continuity, coverage and benefit over smooth two-expert blends |
| Neural mesh providers | A maintained external exchange format, physical labels, quality metrics and independent three-dimensional tests |

## 1.4.2 · local implementation

Implemented the shared verification loop, separate fronts, constrained normalized hybrid, learned cost, admission checks, empirical target stops and sign isolation across invalid domains. Aggregate RSS enforcement and parallel verification remain open. [Evidence and budgets](ADAPTIVE_PARETO.md)

## 1.5.0 · local implementation

Implemented joint fidelity decisions, named physics compatibility, local sensitivity, paired Jansen bootstrap, aggregate interactions, distribution transforms, finite robust design and experimental degree-two PCE. Correlated inputs, joint posterior draws and guaranteed chance feasibility remain outside the estimators' scope. [Equations and examples](UNCERTAINTY.md)

## 1.6.0 · local implementation

Implemented bounded weighted time-series inversion, diagonal regularization, posterior sampling, identifiability and validation diagnostics, and optional scalar symbolic search. Real thermal-property calibration requires a reviewed profile and sufficiently informative experiments. [Worked examples](CALIBRATION.md)

## 1.7.0 · local implementation

Implemented asynchronous slots, priority and cost scheduling, license reservations, leases, retry, deduplication, checkpointed results, SSH and Podman launch modes. Local process interruption and SSH loopback are exercised. Host-wide enforcement, actual Podman, other physical hosts, Windows and licensed software require external checks. [Worker protocol](CLUSTER.md)

## 1.8.0 · local implementation

Implemented grid studies, reliability checks, cost and degree selection, budgeted scalar hp adaptation, residual, dual-weighted and learned scores. The experimental interface accepts independent predictions. Multidimensional conformity, real adjoints and commercial solver-specific remeshing require further validation. [Review and benchmark](MESH_CONTROL.md)

## 1.9.0 · local implementation

Implemented the native project catalogue, tagged history, archive and comparison operations, six report formats, optional Python scientific integrations, a guided study panel, plots and controller management. A headless frame and programmatic operations were exercised. Native interaction, accessibility and platform fonts require workstation checks. [Guide](PROJECTS.md)

## 2.0.0 · local implementation

Implemented the shared [experiment contract](WORKFLOW.md), preflight checks, optional stages, measured and predicted fronts, strategy rationale and overrides, native project reporting, and 1.x replay. The development build preserves the v1 SDK entry points. [Architecture review](ARCHITECTURE.md) · [Measured results](SCIENTIFIC_BENCHMARKS.md)

| Status | Remaining boundary |
|---|---|
| Implemented | CPU workflow, measured confirmation, analytic regression panel, Windows cross-build and Linux native package |
| Partially implemented | CPU prediction scheduling, scalar hp refinement, empirical confidence intervals and one test per multiobjective family |
| Missing | Whole-workflow interruption journal, native analytic gradient transport and validated GPU execution |
| Requires external validation | Windows on physical hardware, actual remote deployments, rootless Podman, licensed output semantics, fidelity controls and high-dimensional remeshing |

See the [technical debt register](TECHNICAL_DEBT.md) and [workstation checklist](VALIDATION_EXTERNAL.md).
