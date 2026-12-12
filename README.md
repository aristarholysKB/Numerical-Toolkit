# Numerical Toolkit 1.3 · Adaptive Numerical Engine

Numerical Toolkit (NTK) is a portable Rust application for engineering parameter studies. It searches for measured operating points, compares surrogate models and optimizes competing objectives. The desktop app, CLI and C/Python SDK share the same study engine. A solver profile connects an installed engineering program to NTK. The bundled analytical heater works offline.

**Download 1.3.0.** Extract the archive into a writable directory. On Windows, double-click `ntk.exe`. On Linux, run `./ntk` in a graphical session. The desktop uses OpenGL. The portable kit includes the command-line application and runs without installing Rust or Python. [Windows x64 ZIP](https://github.com/AristarhK/Numerical-Toolkit/releases/download/v1.3.0/ntk-1.3.0-windows-x64.zip) · [Linux x64 TAR.GZ](https://github.com/AristarhK/Numerical-Toolkit/releases/download/v1.3.0/ntk-1.3.0-linux-x64.tar.gz) · [SHA-256 checksums](https://github.com/AristarhK/Numerical-Toolkit/releases/download/v1.3.0/SHA256SUMS)

Earlier portable kits remain available. [1.2.0 release](https://github.com/AristarhK/Numerical-Toolkit/releases/tag/v1.2.0) · [1.0.0 release](https://github.com/AristarhK/Numerical-Toolkit/releases/tag/v1.0.0)

For source builds, see the [development state](DEVELOPMENT_STATE.md), [supervised batch guide](docs/RELIABLE_EXECUTION.md) and [validation checklist](docs/VALIDATION_EXTERNAL.md).

## Fit a table with 1.3

From a 1.3 portable kit, fit both rate columns, evaluate at 15.5 eV and open the resulting offline chart. In a source checkout use `cargo run --locked -p ntk-cli -- approx …` with the same arguments.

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
| Windows x64 | [ZIP](https://github.com/AristarhK/Numerical-Toolkit/releases/download/v1.0.0/ntk-1.0.0-windows-x64.zip) | [Windows checksum](https://github.com/AristarhK/Numerical-Toolkit/releases/download/v1.0.0/ntk-1.0.0-windows-x64.zip.sha256) |
| Linux x86_64 | [TAR.GZ](https://github.com/AristarhK/Numerical-Toolkit/releases/download/v1.0.0/ntk-1.0.0-linux-x86_64.tar.gz) | [Linux checksum](https://github.com/AristarhK/Numerical-Toolkit/releases/download/v1.0.0/ntk-1.0.0-linux-x86_64.tar.gz.sha256) |

Save both files in the same folder. On Windows, run `Get-FileHash .\ntk-1.0.0-windows-x64.zip -Algorithm SHA256` in PowerShell and compare the result with the first value in the checksum file. Extract the ZIP and open `ntk.exe`. On Linux, run `sha256sum -c ntk-1.0.0-linux-x86_64.tar.gz.sha256` before extracting the archive.

## Development

```sh
cargo build --release --workspace --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 scripts/validate-engineering.py --binary target/release/ntk-cli
```

[Architecture](docs/ARCHITECTURE.md) · [Roadmap](docs/ROADMAP.md) · [Validation](docs/VALIDATION.md) · [Release history](CHANGELOG.md) · [Status](STATUS.md) · [Portable build](docs/PORTABLE_BUILD.md) · [MIT license](LICENSE)
