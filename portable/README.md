# Numerical Toolkit 2.0.0 · Development build

Extract this directory in full to a writable location. On Windows run `ntk.exe`. In a Linux graphical session run `./ntk`. The GUI requires OpenGL. The portable kit includes SQLite, the CLI, the SDK library and examples. A native application or Python client can use the SDK. Standalone numerical studies and the supplied test heater run offline.

Open **Numerical studies** and select **Unified workflow**, **Operating point**, **Tungsten: compare surrogate models**, **Pareto front (NSGA-II)** or an existing numerical preset. The same study job works in the CLI and SDK. The operating-point preset uses the packaged generic heater. For a live engineering model, supply the matching solver profile and installed solver. Read `docs/ENGINEERING_1.2.md` before using historical measurements with a live profile.

```sh
./ntk-cli approx examples/approx/rates.csv --all --at 15.5 --plot --plot-file rates.html
./ntk-cli study --job examples/studies/tungsten-compare.json --workspace comparison
./ntk-cli study --job examples/studies/nsga2.json
./ntk-cli study --job examples/studies/workflow.json
./ntk-cli study --job examples/studies/operating-point.json --profile adapters/generic/profile.json --workspace heater
```

In Windows use `.\ntk-cli.exe`. To place experiments on a different disk, start the GUI with `--workspace "My studies"`. In the desktop app you can reopen saved experiments in `experiments/ntk.sqlite3`. Close the application before copying the workspace. Keep checkpoint files and their sibling receipts together. The `demo --output results/heater` command still produces the synthetic heater comparison with bisection, Brent–Dekker and a uniform sweep.

[User guide](docs/USER_GUIDE.md) · [SDK v1](docs/SDK.md) · [Connecting solvers](docs/SOLVER_CONNECT.md) · [Adaptive Gaussian processes](docs/SURROGATES_1.1.md) · [Platform requirements](docs/PORTABLE_BUILD.md)

[Approximation and export](docs/APPROXIMATION.md) · [Fidelity and mesh examples](docs/ADAPTIVE_FIDELITY.md) · [Third-party notices](docs/THIRD_PARTY.txt)
