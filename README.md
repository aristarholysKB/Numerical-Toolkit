# Numerical Toolkit

Numerical Toolkit (NTK) is a portable Rust application for engineering parameter studies. It searches for measured operating points, compares surrogate models and optimizes competing objectives. The desktop app, CLI and C/Python SDK share the same study engine. A solver profile connects an installed engineering program to NTK. The bundled analytical heater works offline.

## Download NTK 2.0.0

| Platform | Portable application | Verify SHA-256 |
|---|---|---|
| Windows x64 | [Download ZIP](https://github.com/aristarholysKB/Numerical-Toolkit/releases/download/v2.0.0/ntk-2.0.0-windows-x64.zip) | [Windows checksum](https://github.com/aristarholysKB/Numerical-Toolkit/releases/download/v2.0.0/ntk-2.0.0-windows-x64.zip.sha256) |
| Linux x64 | [Download TAR.GZ](https://github.com/aristarholysKB/Numerical-Toolkit/releases/download/v2.0.0/ntk-2.0.0-linux-x64.tar.gz) | [Linux checksum](https://github.com/aristarholysKB/Numerical-Toolkit/releases/download/v2.0.0/ntk-2.0.0-linux-x64.tar.gz.sha256) |

Extract the entire archive to a writable folder. On Windows, double-click `ntk.exe`. On Linux, run `./ntk` in a graphical session. The desktop uses OpenGL. The applications run without installing Rust, Python or development tools. [Release notes and all downloads](https://github.com/aristarholysKB/Numerical-Toolkit/releases/tag/v2.0.0) · [SHA256SUMS](https://github.com/aristarholysKB/Numerical-Toolkit/releases/download/v2.0.0/SHA256SUMS)

Earlier portable releases remain available. [1.3.0](https://github.com/aristarholysKB/Numerical-Toolkit/releases/tag/v1.3.0) · [1.2.0](https://github.com/aristarholysKB/Numerical-Toolkit/releases/tag/v1.2.0) · [1.0.0](https://github.com/aristarholysKB/Numerical-Toolkit/releases/tag/v1.0.0)

The [unified workflow](docs/WORKFLOW.md) can screen parameters, fit response models, optimize, propagate uncertainty and verify proposed designs. Run `ntk-cli study --job examples/studies/workflow.json` from the 2.0.0 kit or select **Unified workflow** on the desktop. [Benchmark results by version](#benchmarks-by-version)

For source builds, see the [development state](DEVELOPMENT_STATE.md), [supervised batch guide](docs/RELIABLE_EXECUTION.md) and [validation checklist](docs/VALIDATION_EXTERNAL.md).

## Fit a table

From the portable kit, fit both rate columns, evaluate at 15.5 eV and open the resulting offline chart. In a source checkout use `cargo run --locked -p ntk-cli -- approx …` with the same arguments.

```sh
./ntk-cli approx examples/approx/rates.csv --all --at 15.5 --plot --plot-file rates.html --output rates.json
```

The report contains each fitted function, its domain, validation errors and predicted table. [From points to a function](docs/APPROXIMATION.md) · [AHGP mathematics](docs/AHGP.md) · [Benchmarks](docs/BENCHMARKS.md) · [1.3 build artifacts and release report](docs/RELEASE_1.3.md)

## Try a study

From the extracted directory, run the commands below. On Windows use `.\ntk-cli.exe` in place of `./ntk-cli`. In the GUI select **EN → Numerical studies**, select the corresponding preset and run the study.

```sh
./ntk-cli study --job examples/studies/operating-point.json --profile adapters/generic/profile.json --workspace heater
./ntk-cli study --job examples/studies/tungsten-compare.json --workspace tungsten
./ntk-cli study --job examples/studies/nsga2.json
```

The first job calls a deterministic external heater and checkpoints the search. Running the same command resumes it. The second compares predictions against three held-out historical COMSOL temperatures and writes a CSV that distinguishes measured and predicted values. The third computes a feasible Pareto front with NSGA-II on a constrained analytical problem. [Engineering studies and next-shift instructions](docs/ENGINEERING_1.2.md)

## Solvers and numerical methods

- **Operating points.** Reuse compatible measurements, inspect possible brackets, and confirm the target with a solver evaluation. Bisection and Brent–Dekker are also available through automatic and manual ask/tell sessions. [User guide](docs/USER_GUIDE.md) · [Numerical methods](docs/NUMERICAL_METHODS.md)
- **Surrogates.** Fit Gaussian processes, compare AHGP candidates by cross-validation, use a physical trend, and score interpolation and extrapolation separately. [GP and AHGP](docs/SURROGATES_1.1.md)
- **Optimization and analysis.** Run scalar and multivariate optimization, parameter sweeps, design of experiments, interpolation, integration, mesh-convergence studies, Morris screening and Sobol indices. [Numerical studies](docs/NUMERICAL_ACCELERATION.md) · [Advanced methods](docs/ADVANCED_TOOLKIT.md)
- **External models.** Configure an executable, inputs, outputs, units and convergence checks. Generic Solver includes ngspice examples. COMSOL and MAPDL profiles require the corresponding installed solver and a model that exports results. [Solver profiles](docs/SOLVER_CONNECT.md) · [COMSOL](docs/COMSOL_INTEGRATION.md) · [ANSYS](docs/ANSYS_INTEGRATION.md)

## Existing experiments and SDK

The desktop stores experiments in `experiments/ntk.sqlite3` inside the workspace. Use `--workspace "My studies"` to choose a directory. To import a previous manual experiment, run `./ntk --workspace "My studies" --import experiments/heater.json`. The CLI also supports `solver run`, `solver evaluate`, `root`, `demo` and `manual start/ask/tell/export`. The synthetic demonstration finds about 47.53049 kW for 500 °C.

The archives include a native x64 library, C header, Python ctypes module, schemas and examples. Run `python sdk/examples/root.py` from the extracted archive to try the ABI v1 interface. [SDK reference](docs/SDK.md)

## Verify a 1.0.0 portable download

| Platform | Archive | SHA-256 file |
|---|---|---|
| Windows x64 | [ZIP](https://github.com/aristarholysKB/Numerical-Toolkit/releases/download/v1.0.0/ntk-1.0.0-windows-x64.zip) | [Windows checksum](https://github.com/aristarholysKB/Numerical-Toolkit/releases/download/v1.0.0/ntk-1.0.0-windows-x64.zip.sha256) |
| Linux x86_64 | [TAR.GZ](https://github.com/aristarholysKB/Numerical-Toolkit/releases/download/v1.0.0/ntk-1.0.0-linux-x86_64.tar.gz) | [Linux checksum](https://github.com/aristarholysKB/Numerical-Toolkit/releases/download/v1.0.0/ntk-1.0.0-linux-x86_64.tar.gz.sha256) |

Save both files in the same folder. On Windows, run `Get-FileHash .\ntk-1.0.0-windows-x64.zip -Algorithm SHA256` in PowerShell and compare the result with the first value in the checksum file. Extract the ZIP and open `ntk.exe`. On Linux, run `sha256sum -c ntk-1.0.0-linux-x86_64.tar.gz.sha256` before extracting the archive.

## Benchmarks by version

Each row uses the workload and reference shown. Follow the version links for the data, including regressions. All solver timings below come from synthetic fixtures. The busbar comparison uses archived observations. Versions 1.4.0 through 1.9.0 are development milestones included in 2.0.0.

| Version | Workload | Reference | NTK result |
|---|---|---|---|
| [1.0.0](benchmarks/sdk-1.0/roots.md) | Quadratic root, absolute x tolerance 1e-10 | SciPy brentq, 9 evaluations | Brent–Dekker, 10 evaluations, absolute residual 4.44e-16 |
| [1.1.0](benchmarks/surrogate-1.1/comparison.json) | Busbar 006, 5 training and 12 test points | Legacy RMSE 0.02617 | AHGP RMSE 0.06183 |
| [1.2.0](benchmarks/engineering-1.2/acceptance.json) | Interrupted linear solver, two reusable endpoints | Exact root 10 | Root 10, one new call after recovery |
| [1.3.0](docs/BENCHMARKS.md) | Five multidimensional functions, 20 training points, two seeds | 1.2 selector median NRMSE 0.10109 | Expanded selection 0.10278 |
| [1.4.0](benchmarks/execution-1.4/heater.json) | Synthetic heater, 15 cold and 15 cached commands per version | 1.3.0 medians 51.77 / 35.26 ms | 55.76 / 38.93 ms, both versions within 1.14e-13 °C |
| [1.4.1](docs/HARDWARE.md) | Dense GP, 512 training points and 512 queries, three seeds | 1.4.0 median 78.397 ms | 68.282 ms serial, 46.059 ms with saved tuning, max absolute change ≤ 2.82e-13 |
| [1.4.2](docs/ADAPTIVE_PARETO.md) | Constrained Schaffer, ten evaluations, eight seeds | Median IGD 0.24695 for EI and 0.15371 for distance | Hybrid 0.23249, with median synthetic work 18.45 |
| [1.5.0](docs/UNCERTAINTY.md) | Mean of x + y + xy, 256 points, independent unit uniforms | Monte Carlo median absolute error 0.02544 over eight seeds | Latin hypercube 0.001385 over eight seeds, deterministic Sobol 0.000003815 |
| [1.6.0](docs/CALIBRATION.md) | Cooling model, absolute error at one withheld time, 36 forward evaluations | Linear interpolation 0.7200 | PCHIP 0.06745, natural cubic spline 0.002632. Across 16 separate noisy fits, maximum parameter difference from SciPy 1.20e-7 |
| [1.7.0](docs/CLUSTER.md) | Four synthetic jobs with 200 ms delay, five paired Linux runs, same EPYC host as 1.4.1 | One local worker 1.935 s median | Two local workers 0.975 s median, zero output error. Includes startup and simulated waiting |
| [1.8.0](docs/MESH_CONTROL.md) | Twelve manufactured Poisson fields, 13 nodal degrees of freedom | Median L² error 0.02159 on a uniform grid | 0.02464 with residual marking and 0.01957 with an independent five-neighbor score. Intervals overlap |
| [1.9.0](docs/PROJECTS.md) | Five Poisson levels through CLI and Python SDK, followed by project import | 1.8.0 selected integral 0.636491938067939 | Zero numerical difference. Six reports and the SVG reproduced byte for byte |
| [2.0.0](benchmarks/workflow-2.0/results.json) | Constrained Schaffer, NSGA-II, 48 evaluations per seed | 1.9.0, population 32, eight seeds | Identical ordered Pareto fronts in all eight runs. Median IGD 0.05726, bootstrap 95% interval 0.05384–0.06415 |

The [2.0 scientific benchmarks](docs/SCIENTIFIC_BENCHMARKS.md) cover 88 paired optimizer runs, 48 independent prediction tests and nine engineering integrals. On Ishigami, fitting the GP covariance on the same 24 training points raised median R² from −0.529 to 0.446. Calibrated intervals remained wide. [Seed-level measurements](benchmarks/workflow-2.0/scientific.json)

The 1.4.0 and 1.4.1 timings include command startup on Linux x86-64, AMD EPYC 9V74, four permitted workers and Rust 1.94.0 release builds. The 1.4.1 comparison includes fitting and serialization. Smaller errors and IGD indicate closer agreement with the reference. [Reproduction guide](docs/REPRODUCIBILITY.md)

## Development

```sh
cargo build --release --workspace --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 scripts/validate-engineering.py --binary target/release/ntk-cli
```

[Architecture](docs/ARCHITECTURE.md) · [Roadmap](docs/ROADMAP.md) · [Validation](docs/VALIDATION.md) · [Release history](CHANGELOG.md) · [Status](STATUS.md) · [Portable build](docs/PORTABLE_BUILD.md) · [MIT license](LICENSE)
