# NTK 1.3.0 · Adaptive Numerical Engine

Portable curve fitting, adaptive Gaussian processes, fidelity studies and deterministic adapter checks are available in the 1.3 candidate. [Release report](docs/RELEASE_1.3.md) · [Matched mathematical benchmarks](docs/BENCHMARKS.md)

# NTK 1.2.0 · Engineering Optimization

The common CLI, GUI and SDK study engine supports measured operating points, small-sample comparisons and constrained NSGA-II. The three-fold replay matches the historical 255.284858357 °C RMSE. The tungsten archive brackets 1000 °C but contains no confirmed power within ±10 °C and no upper bracket for 1500 °C. New home evaluations use a separate deterministic test process. [Acceptance and workstation protocol](docs/ENGINEERING_1.2.md) · [Measured results](benchmarks/engineering-1.2/acceptance.json)

# NTK 1.1.0 - Adaptive Gaussian processes

In CLI, GUI and SDK, the AHGP study is available. At held-out busbar points, the previous kriging gave a smaller maximum error, and on the archival heater, the optimized GP gave a smaller RMSE. To run COMSOL directly, Windows path processing, process environment and calculation diagnostics are updated. The cause of the library loader error on the source machine requires verification with the COMSOL installed. [Comparison of models](docs/SURROGATES_1.1.md) · [Launch verification](docs/COMSOL_INTEGRATION.md)

# NTK 1.0.0 – Universal Engineering SDK

The version was prepared on December 2, 2026. The engineering application can run any of the 14 NTK studies via C, Rust, or Python, as well as conduct a step-by-step search for the root of its function by bisection or Brent–Dekker. GUI and CLI are in the same archive. [Examples, contract and exchange formats](docs/SDK.md)

## Launch.

Unpack your platform archive. To work in the GUI, open `ntk.exe` on Windows or `./ntk` on Linux. To check the Python library, run `python sdk/examples/root.py` from the build directory. An example outputs 1.4142135623731364 for the equation x2 − 2 = 0. To connect from C, use `sdk/include/ntk.h` and the `ntk_sdk.dll` or `libntk_sdk.so` library.

| Platform | Archives | Archive bytes | Bytes of files after unpacking |
|---|---|---:|---:|
| Linux x86_64 GNU | [tar.gz](https://github.com/AristarhK/Numerical-Toolkit/releases/download/v1.0.0/ntk-1.0.0-linux-x86_64.tar.gz) | 7 420 698 | 16 396 631 |
| Windows x64 GNU | [zip](https://github.com/AristarhK/Numerical-Toolkit/releases/download/v1.0.0/ntk-1.0.0-windows-x64.zip) | 7 579 713 | 14 854 935 |

SHA-256 checksums and archives are verified, and the C header, Python module, call examples, JSON schemas, and method manuals are included. [Checksums and amounts](benchmarks/sdk-1.0/packages.json)

## That's verified.

- We passed 88 Rust tests, formatting, Clippy and both release builds, tested Rosenbrock, Himmelblau, Rastrigin and Ackley with predefined starting points and budgets, handling erroneous queries and damaged state. [Analytical problems of optimization](https://github.com/AristarhK/Numerical-Toolkit/blob/38ad1d4efb0002a9f030df4d27c2d21a61f4b845/crates/ntk-optimize/tests/landscapes.rs)
- Linux and Windows compared the full Python SDK and CLI reports for all 14 job types. Linux matched the numerical fields exactly. Windows Wine had a maximum absolute divergence of 6.7 × 10−16. 64 calls from four threads were tested, error handling and forwarding the continued root search. [Linux, CPython 3.12.14](benchmarks/sdk-1.0/linux-sdk.json) · [Windows under Wine, CPython 3.11.9](benchmarks/sdk-1.0/windows-sdk.json)
- The C example was compiled for both architectures with the packaged header. Both returned 2.6666666666666665 for the integral of x² on [0, 2]. In both graphics applications, a complete integration task was performed on five unevenly located nodes.
- Numerical methods were retested against SciPy 1.17.0 and analytical solutions. 12 analytical tests and 12 comparisons with SciPy were performed for the roots. In ngspice 44.2 Bayesian search for 16 estimates restored a maximum power of 25 mW at a load of 1000 ohms [Root comparison](benchmarks/sdk-1.0/roots.md) · [Interpolation and optimization](benchmarks/sdk-1.0/numerical.json) · [Krieging, sensitivity and ngspice](benchmarks/sdk-1.0/advanced.json)
- Version 1.0 read the stored state of the heater with the `schema_version: 1` field from the first phase. Export reproduced the previous report in its entirety, including the history of the calculations. [Reference state](benchmarks/heater-demo/brent-experiment.json)

## Boundaries of verification

Linux build tested natively, Windows GNU build in Wine 10.0. Windows 10/11 native test, MSVC build on Windows, and COMSOL and ANSYS MAPDL validation on licensed installations remain open. Stable 1.x contract extends to documented SDK entry points, operations, and JSON v1 fields. [Contract](docs/SDK.md) · [Version 0.5 report](STATUS-0.5.md)
