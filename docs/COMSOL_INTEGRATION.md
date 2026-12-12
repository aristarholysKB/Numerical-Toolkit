# COMSOL Batch

Use a licensed COMSOL installation and an MPH model with a scalar export. The batch adapter runs the requested study against a private copy. The `comsol_method` driver can invoke a model method that rebuilds geometry and mesh before solving.

1. Copy the relevant template from `adapters/comsol`. Configure the actual executable and solver revision. Use the full path to `comsolbatch.exe` on Windows. On Linux use the `comsol` executable with `"prefix_args":["batch"]`.
2. Set `model`, dependencies, input/output quantities and units. Select an existing study tag such as `std1`. Verify parameter-sweep settings in the model. For the method example, create a Model Method and a Method Call tagged as specified by the profile. Adapt the tags in `ntkEvaluate.java.txt` to the actual component, geometry, mesh, solver and scalar evaluation.
3. Configure the model to write the scalar result to the run directory only after a successful study. The standard study example reads `temperature.csv` with columns `status,converged,temperature_degC`. The method example uses `status,converged,T`. The example verifies a nonempty solution and checks the mesh/solver problem flags. Its conservative policy also rejects warnings. A JSON exchange can provide a measured residual and `residual_limit`. Missing or excessive residuals fail validation before caching.
4. Evaluate a point and compare units and temperature against a manual solve with the same mesh, parameters and solver settings. Review `launch.json`, `stdout.log`, `stderr.log` and the scalar export. Test two distinct geometry parameters on the work machine.

```sh
./ntk-cli solver evaluate --profile path/to/profile.json --parameters '{"P":47.5}'
```

A batch study uses arguments such as `-inputfile model.mph -outputfile solved.mph -study std1 -pname P -plist 47.5[kW]`. A model method uses `-methodcall`. Parameter names and values retain matching order. With `discard_input:true`, NTK removes private input files after verified success and keeps failed runs for diagnosis. Duplicate aliases can use hard links to the private copy. The method example uses `-nosave` for scalar output. Remove it if the solved field must be archived.

## Direct Windows launch and diagnostics

Version-one profiles, JSON evidence and table exports accept a UTF-8 BOM. Keep every argument as a separate JSON string. The profile folder resolves the model and dependency paths. Run `ntk-cli solver inspect --profile profile.json` before submitting work. For a strict export, configure `"export":{"dataset":"dset1","expressions":{"T":"maxop1(T)"}}` and have the driver export the matching evidence file. The launcher can check declared bindings before a run. Actual model tags, expressions and units require a provider or a check inside the model. An absent CSV leaves the expected path in `execution.json`.

Choose `"mph":"retain"` to require a nonempty solved model, `"discard_after_success"` to remove it after validation, or `"suppress"` to request `-nosave`. Remove a manual `-nosave` before setting this policy. Explicit MPH and export policies enable `-batchlog comsol.log` unless the profile already supplies the flag. Keep the installation's Java security settings. Pass parameters through the launcher and approved model inputs. The supplied Model Method uses no environment variable lookup. Verify access to the intended export path under the site's default policy.

The generic recovery protocol requires a provider that confirms a durable save and knows how to restore it. Direct COMSOL drivers reject generic recovery arguments. Use a documented procedure for the exact COMSOL build and validate the recovered field independently. [Execution protocol](RELIABLE_EXECUTION.md) · [Licensed checks](VALIDATION_EXTERNAL.md)

NTK starts the executable directly and sets a per-evaluation working directory. It simplifies canonical drive or UNC paths when safely representable and prepends the executable directory to the child's PATH. This preserves the user's process environment. The audit file records the program, separate arguments, working directory and timeout.

NTK 1.0 passed an extended-length canonical path to the vendor launcher. The companion-library error on a particular installation requires a local diagnosis. Run the following probe on the affected Windows machine. It tests all eight combinations of ordinary/extended path, run/binary working directory and inherited/prepended PATH using `-version`. Compare cases differing in one variable and then run the actual model.

```powershell
python scripts/diagnose-comsol-launch.py 'C:/Program Files/COMSOL/Multiphysics/bin/win64/comsolbatch.exe' --output probe.json
```

The packaged launcher tests use an observable stand-in. The archived tungsten log separately records successful COMSOL Method evaluations. Home acceptance replays these historical values. Installation-specific geometry, mesh and thermal results still require a local model. [Workstation protocol](ENGINEERING_1.2.md)

## Persistent sessions

The supported COMSOL Multiphysics server and Java API `ModelUtil.connect` can retain a loaded model across evaluations. A practical integration must validate state reset after failure, licensing and numerical equivalence to cold batch runs. Measure startup and solve times separately on the licensed workstation. The current portable adapter launches a child process for each uncached evaluation.

[COMSOL Batch and Method Call](https://doc.comsol.com/6.4/doc/com.comsol.help.comsol/comsol_ref_running.38.31.html) · [Parameter sweeps](https://www.comsol.com/support/knowledgebase/1250) · [SolverSequence](https://doc.comsol.com/6.3/doc/com.comsol.help.comsol/api/com/comsol/model/SolverSequence.html) · [ModelUtil](https://doc.comsol.com/6.4/doc/com.comsol.help.comsol/api/com/comsol/model/util/ModelUtil.html)
