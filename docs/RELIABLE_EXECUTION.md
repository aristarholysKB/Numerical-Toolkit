# Reliable batch execution

## Choose the operation

A root checkpoint and a field save answer different questions. `solver resume --state search.json` continues the numerical search. `solver recover` continues a provider-confirmed field. `solver restart` starts that interrupted evaluation from its original inputs. A normal identical request can reuse a previously verified cache entry. Retrying a completed recovery reads its receipt. A failed successor must be retried from its own directory, preserving the attempt chain and its cost.

In the extracted portable directory, run the example below. The command writes JSON to stdout and live status to stderr. On Windows use `.\ntk-cli.exe`. A typical field solver will run much longer than this synthetic heater.

```sh
./ntk-cli solver inspect --profile adapters/generic/validated.json --workspace lab
./ntk-cli solver evaluate --profile adapters/generic/validated.json --workspace lab --parameters '{"P":47.5}' --live
```

For an active run replace `RUN` with its printed ID. In the desktop solver panel, cancel requests the same stop as Ctrl+C. To continue a pending desktop evaluation, select its experiment, supply the matching recovery directory and resume. Leave the field empty to retry the pending request normally.

```sh
./ntk-cli solver status --run lab/runs/RUN --follow
./ntk-cli solver stop --run lab/runs/RUN
./ntk-cli solver recover --workspace lab --profile provider.json --run lab/runs/RUN
./ntk-cli solver restart --workspace lab --profile provider.json --run lab/runs/RUN
./ntk-cli solver resume --workspace lab --profile provider.json --state search.json --recover-run lab/runs/RUN
```

## Provider protocol

Use a trusted executable in a version-one profile. The following optional block enables the portable cooperative protocol. Set the grace interval to cover the provider's measured save latency. The default is 250 ms. The wall budget covers the attempt chain, including prior failures, staging, resource waits and elapsed execution. The per-request timeout is also capped by the profile timeout. Stop grace can extend past a deadline.

```json
{"supervision":{"study_tag":"std1","solver_tag":"sol1","wall_budget_ms":3600000,
  "grace_ms":30000,"recovery_args":["--continue","{{recovery}}"]}}
```

1. Read `request.json` and `checkpoint.json` in the private working directory. `run_id` is also the directory basename. Model, executable, dependencies, revision, driver, control settings and validation policy enter the identity.
2. Append complete UTF-8 lines to `progress.ndjson` in strictly increasing sequence order. Each line is limited to 64 KiB. Only provider-confirmed observations count toward early stopping. An example follows below. Do not mix units within a channel. Standard output stays in `stdout.log`.
3. For each durable save, finish writing a new immutable `save-N.bin`, then atomically replace `save.json` with `run_id`, `solver_revision`, `model_sha256`, `physical_seconds`, `file` and the lowercase `sha256` of that payload. NTK verifies the private file and records its time independently of simulation progress. The provider owns the binary format and must reject an incompatible internal state. Recovery stages the checked bytes in a fresh directory as `resume.bin`. Only a configured generic provider can consume this contract.
4. Watch for `stop.json`. Flush a final consistent save, release resources and exit. On deadline, user stop, application cancellation or a physical violation, NTK records the reason, waits for the configured grace period and kills a still-running process group. A partial CSV or a zero exit during a stop cannot complete an evaluation.
5. Produce the final output only after checking the solution. A valid status, convergence, quantities, units, optional residual bound, export evidence and physical checks precede receipts and cache insertion. Inspect `execution.json` for a terminal diagnostic and `checkpoint.json` for transitions and remaining time. An interrupted supervisor can leave an active marker. Check the process and license on that host before starting any replacement. Automatic adoption of orphaned vendor processes is unsupported.

```json
{"sequence":19,"stage":"transient","iterations":27,"simulation_seconds":0.8,
 "fraction":0.45,"residual":0.0002,"confirmed":true,
 "outputs":{"temperature":{"value":410,"unit":"K"}},
 "resources":{"cpu_percent":180,"threads":3,"ram_bytes":90000000,"gpu_percent":12,"vram_bytes":8192}}
```

The fraction measures completed work. At least three increasing intervals are required for an ETA. The median of up to 16 observed seconds per unit of work times the remaining fraction gives the estimate. The displayed spread uses the empirical lower and upper deciles, with outward rounding. It is descriptive, not a confidence guarantee. A decreasing fraction resets the window. Linux can sample the direct child's thread CPU times, thread count and RSS from procfs. A disappearing thread can invalidate an interval. Provider measurements take precedence. CPU can exceed 100% across cores. GPU, VRAM and Windows metrics require provider reports. Missing measurements stay absent.

## Physical validation

```json
{"physics":[
  {"name":"rated input","source":"control","terms":{"setting":1},"unit":"W","positive":true,"max":1000},
  {"name":"material applicability","source":"response","terms":{"temperature":1},"unit":"K","min":250,"max":600,"persistence":3,"hysteresis":5},
  {"name":"balance","source":"measurement","terms":{"absorbed":1,"losses":-1,"storage_rate":-1},"unit":"W","min":-0.1,"max":0.1}
]}
```

Each rule forms a compensated linear sum of like-unit quantities. Control terms read inputs. Measurement, response and objective terms read declared outputs, including extra quantities needed for checks on scalar requests. Explicit unit strings must agree. Convert units before submission. A control setting cannot stand in for absorbed power. Final values must satisfy every bound. A rule without persistence checks only the final value. A persistence of one is a hard trip. Higher thresholds count confirmed violations, holding the count in the dead band and resetting after reentry by the hysteresis margin. Missing partial observations do not count as evidence. Verify field independence before interpreting measured power or an energy balance.

## Geometry and evidence

A `geometry` policy contains `min_quality` and a map of named `selections`. For each, provide lower and upper bounds for `area_m2` or `volume_m3`, three `centroid_m` intervals, the `material` name and sets of `adjacent` and `boundaries` names. The provider loads a copy, applies the parameters, builds geometry and atomically writes `geometry.json` with `run_id` and the same selection map using observed scalars instead of intervals. Wait for `geometry.ok` matching the run ID. Build the mesh and validate the model. Publish `mesh.json` with `run_id`, `elements`, `model_valid` and `min_quality`. Wait for `mesh.ok` before solving. Reject warnings or invalid solutions according to the model's policy. NTK validates provider evidence, including exact named-set membership, before accepting the export. An uncooperative executable cannot be forced to honor a file handshake.

The optional `export` contract declares a dataset tag and an expression per output. A provider proves the pairing in `export.json` with the current `run_id`, `dataset`, `expressions`, `units` and `sha256` of the exact result bytes including any BOM. The checker rejects stale and mismatched evidence. An old profile without this contract has only private-directory isolation and structural validation. [COMSOL integration](COMSOL_INTEGRATION.md) · [Executable reference provider and negative cases](../scripts/validate-supervision.py)
