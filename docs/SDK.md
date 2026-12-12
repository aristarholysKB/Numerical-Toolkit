# Engineering SDK · ABI v1

The portable archive includes a native library for x64 processes, a C header, a Python ctypes module, two request/response schemas and runnable examples. The CLI, GUI and SDK call the same study engine. NTK 1.2 adds `operating_point`, `compare1d` and `nsga2` job types while retaining the v1 envelope and root protocol. [Engineering studies](ENGINEERING_1.2.md) · [GP studies](SURROGATES_1.1.md)

## First call

Run from the extracted Linux kit. The C example integrates x² on [0,2] and returns 8/3. Python uses Brent–Dekker for x²−2.

```sh
cc -std=c99 -I sdk/include sdk/examples/study.c -L. -lntk_sdk -Wl,-rpath,'$ORIGIN' -o ntk-example
./ntk-example
python3 sdk/examples/root.py
```

In an MSVC developer command prompt, use `cl /I sdk\include sdk\examples\study.c sdk\lib\ntk_sdk.lib /Fe:ntk-example.exe`. For a MinGW kit with its GNU import library, use `gcc -std=c99 -I sdk/include sdk/examples/study.c -Lsdk/lib -lntk_sdk -o ntk-example.exe`. Keep the library next to the client executable. On Linux the library is `libntk_sdk.so`. On Windows it is `ntk_sdk.dll`.

Add `sdk/python` to your Python 3.8+ import path. With the original directory layout `Toolkit()` locates the library automatically. For a separate installation use `Toolkit(library=...)`.

```python
import json
from pathlib import Path
from ntk import Toolkit
ntk = Toolkit()
job = json.loads(Path("examples/studies/nsga2.json").read_text())
answer = ntk.study(job)
print(answer["report"]["report"]["front"])
```

## Ownership and errors

| C symbol | Contract |
|---|---|
| `ntk_abi_version()` | Returns 1. Check before invoking other functions |
| `ntk_execute_v1(data, len)` | Takes a readable buffer of exactly len UTF-8 bytes. Returns a separately owned, NUL-terminated JSON response |
| `ntk_free_v1(response)` | Frees that response once using the same library. Accepts NULL |

A call runs synchronously on the caller's thread. Each response remains valid until freed. Separate calls may run concurrently. Isolate workspaces when studies write to the same filenames. The Rust FFI boundary catches unwinding panics and returns structured errors where possible. Follow the input-pointer and ownership rules in `sdk/include/ntk.h`.

## JSON protocol

Every request has integer `version: 1` and `op`. Pass finite double-precision coordinates and values. Responses contain either `ok:true` and `result`, or `ok:false` and an `error` object. The Python wrapper raises `NtkError` on an SDK error. Numerical budget exhaustion can produce a valid report with `complete:false`. Preserve the entire opaque root state across calls and accept additional response fields.

| Operation | Inputs | Result |
|---|---|---|
| `study` | `job` as used by the CLI, optional `workspace` and `profile` | `complete` and the same structured `report` as the CLI, including the original study |
| `root_start` | `method` (`bisection` or `brent_dekker`), ordered `bounds` and optional `options` | `next`, `state` and a numerical `report` |
| `root_tell` | Previous `state`, exact requested `x` and function `value` | Same response shape. At `next:null` inspect `report.stop_reason` and `report.residual` |

For SDK study calls the default workspace is the process working directory. Relative profile paths resolve against the workspace, and model paths against the profile's directory. Malformed requests return `invalid_request`, unknown protocol versions return `unsupported_version` and numerical failures return `calculation_error`. A valid study stopped by its budget returns a successful envelope with `complete:false`. The C caller owns each returned UTF-8 response and releases it with `ntk_free_v1`. The schemas live in `sdk/schema/request-v1.json` and `sdk/schema/response-v1.json`.

## External mesher interface

The Rust `MeshAdapter` trait in `ntk-core` takes an `AdaptMesh` request and working directory and returns a `MeshArtifact`. Declare the input mesh path, format, SHA-256, length unit, named geometry parameters, target size in the same length unit and element budget. The provider creates a new file. The consumer verifies its digest and includes it as a solver-profile resource so cache identity reflects the mesh. The numerical kernel has no PlasmaMesh dependency.

## Tabulated curves and candidate batches

`Toolkit.approx(x, functions, **options)` returns `functions`, `x_unit` and `warnings` directly. Pass named arrays from a verified solver result in the common independent-coordinate order. The C equivalent is the ABI v1 study request with `kind: "curve_fit"`. Additional jobs include `recommend`, `fidelity_gp` and `adapt_line_mesh`. A downstream external-driver failure can return a specific code such as `license_error`, `non_converged` or `timeout`. The response schema lists the complete set. [Runnable example](APPROXIMATION.md) · [ABI response schema](../sdk/schema/response-v1.json)

## Project analysis

Use `Toolkit.project` for record management. Optional array conversions, pandas normalization, a SciPy spatial index, Matplotlib plotting and Jupyter display are described in the [project guide](PROJECTS.md).

## Optional workflow in 2.0.0

Use the [workflow study](WORKFLOW.md) through the existing `ntk_execute_v1` entry point with `version = 1` and `op = "study"`. The application version and protocol version evolve independently. The [request schema](../sdk/schema/request-v1.json) enumerates allowed kinds. Rust deserialization and domain checks enforce the fields of each study.

In the extracted 2.0.0 directory run the following Python example.

```python
import json
from pathlib import Path
import sys

sys.path.insert(0, "sdk/python")
from ntk import Toolkit

job = json.loads(Path("examples/studies/workflow.json").read_text())
result = Toolkit().workflow(job, workspace="runs")
if not result["accepted"]:
    raise RuntimeError("Review numerical acceptance checks")
print(result["evaluations"], result["confirmed_front"])
```

`Toolkit.workflow` returns the inner report. `Toolkit.study` still returns the complete envelope with `complete` and `report`. A top-level `profile` argument selects an installed adapter. Retain the report, study and input provenance when reproducing a run.
