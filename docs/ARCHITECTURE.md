# Numerical Toolkit architecture

The portable application runs on one workstation. The GUI, CLI and SDK call `ntk-studies::execute`. JSON jobs have a tagged `kind` and use the same numerical implementation on all three entry points. The CLI supplies a progress callback and keeps stdout available for the final JSON. The GUI runs studies on a worker thread and saves results under the selected workspace. ABI v1 returns the result to the calling process.

```text
GUI (eframe) ──┐
CLI ───────────┼── ntk-studies ── numerical crates
C/Python SDK ──┘         │        roots, optimize, interpolation, surrogate,
                         │        sampling, sensitivity, integration, convergence
                         ├── ntk-runtime ── ask/tell state, atomic file replacement
                         └── ntk-adapters ── ntk-core request/result validation
                                  ├── ntk-storage ── bundled SQLite
                                  └── local child process in a private run directory
```

## From job to measurement

A batch profile declares model identity, input and output names, units, executable, resources and output format. The adapter hashes its inputs, stages private files and starts a process with explicit arguments. A successful exit, a valid status, convergence and finite outputs in the declared units are required before accepting a measurement. The numerical crates receive coordinates and scalar results. Adapters implement the exchange for Generic Solver, COMSOL Batch and MAPDL Batch. [Solver contract](SOLVER_INTERFACE.md) · [Profile guide](SOLVER_CONNECT.md)

The operating-point study queries compatible measurements from SQLite, selects or requests a bracket and drives the existing Brent–Dekker ask/tell session. Before requesting a new point it saves its intent to a locked checkpoint. A verified receipt records the input and result independently of cache settings. The next run can finish committing that step after a process interruption. An interrupted attempt without a receipt remains visible. Cached and launched requests are counted separately.

`solver run` uses `ntk-runtime::ManualExperiment` to persist a scalar search. The same runtime drives manual measurements. A pending point, method, tolerances, units, revision and evaluation history survive serialization. Loading the legacy state replays its transcript and checks consistency. The desktop catalogue stores experiments and their snapshots in SQLite. The numerical solver cache is a separate table in the same database.

## Numerical responsibilities

The 1.4 adapter owns a private attempt journal. The consumer sees a value only after process completion, export verification and physics validation. The CLI status stream and desktop read the same snapshots. A recovery gets a fresh directory, a verified copy of the saved field and a link to the attempt that created it. The optimizer stores its own observations, remaining work and pending point independently. NSGA-II commits the population and ChaCha12 position at generation boundaries and checks deterministic replay against the receipt sequence. [Execution and recovery](RELIABLE_EXECUTION.md)

`ntk-roots` implements bisection and safeguarded Brent–Dekker. `ntk-optimize` implements bounded optimization and NSGA-II. `ntk-interpolation` provides interpolants and least-squares approximation. `ntk-surrogate` implements GP regression and validation-based hierarchy selection. The remaining numerical crates build sampling designs, estimate sensitivity, integrate tabulated data and assess refinement. Unit conversion, scheduling, external process control and GUI state stay outside these numerical routines.

`ntk-studies` combines these pieces. Independent samples may use a bounded local Rayon pool. Dependent root or active-learning steps wait for the preceding measurement. The mesher interface in `ntk-core` exchanges file paths, digests and units with optional providers. The binary can run without PlasmaMesh.

## Future external workers

Release 1.7 is planned to let an independent executor accept versioned evaluation requests and return verified results. This requires matching model and executable identities, tracking attempts, recovering lost workers, handling cancellation and respecting solver license limits. Today the portable application's adapter starts and supervises a local process. Persistent COMSOL server sessions and distributed work queues have separate lifecycle and verification requirements. [Roadmap](ROADMAP.md)

## 1.3 product boundaries

```mermaid
flowchart LR
    Table[CSV / TSV / JSON] --> CLI
    CLI --> Studies[ntk-studies]
    SDK[C / Python ABI v1] --> Studies
    GUI[Optional desktop] --> Studies
    Studies --> Math[Interpolation, GP, AHGP and optimization]
    Studies --> Adapter[Batch and mesh adapters]
    Adapter --> Storage[Receipts, SQLite and execution records]
```

The default workspace build produces the headless CLI and SDK. Build `-p ntk-gui` for the desktop, or `--workspace` for the entire kit. Core contracts have no GUI, Python or GPU dependency. Advanced studies use plain Rust library calls behind explicit job kinds. CLI file parsing and offline charts live at the edge of this architecture. [Adaptive fidelity](ADAPTIVE_FIDELITY.md) · [Containers](CONTAINERS.md)

## Prediction scheduling

Hardware discovery lives in the adapter layer. A Gaussian-process study checks its workspace estimate, fits one immutable model, and either selects a bounded CPU plan from a representative query panel or uses explicit worker and block counts. Study-level pools preserve input order. The numerical crate remains usable without the scheduler. [Hardware and tuning](HARDWARE.md)

## Uncertainty and fidelity

The study dispatcher uses one ordered set of coordinates for external evaluations, AHGP fits and an analytical reference. The sensitivity crate owns distribution transforms, design estimators, paired bootstrap, empirical risks and orthogonal regression. It has no solver or Python dependency. The fidelity model chooses a level and point from typed observations. Solver identities and per-fidelity cache handling remain in the adapter. [Study contract](UNCERTAINTY.md)

## Inverse models

The optimizer consumes a typed parameter box and a callback returning standardized residuals. Study code owns time alignment, holdouts, solver bindings and accounting. The same least-squares engine works with a synthetic cooling law and an installed user evaluator. Symbolic discovery separately evaluates a restricted dictionary with dimensional checks. [Inputs and diagnostics](CALIBRATION.md)

## Controller and workers

The CLI controller holds the registry lock. The scheduler consumes immutable tasks, resource offers and global license counts. A transport owns one attempt and relays heartbeats and a verified JSON result through private pipes or OpenSSH. Workers invoke the shared numerical dispatcher or a preinstalled solver profile in private directories. [Deployment and failure semantics](CLUSTER.md)

## Mesh control

The convergence crate implements the mathematical estimators, marking strategy, capabilities and score-provider trait. A study supplies recorded levels, a tridiagonal Poisson fixture or reviewed external controls. Explicit parent elements and orders pass to the next solve. The original file-based line adapter remains compatible. [Assumptions](MESH_CONTROL.md)

## Experiment records

The study dispatcher wraps an existing numerical job in an optional project action. Execution produces a checked immutable record. Catalogue labels can change without altering the numerical evidence. Both desktop and automatic report generation consume the same chart series. The SDK keeps ABI v1. [Reporting and import](PROJECTS.md)
