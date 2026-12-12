# Unified experiments in NTK 2.0.0

This development build accepts `kind = "workflow"` through the study command, desktop and SDK. The example runs offline and needs no solver installation. From the extracted 2.0.0 kit, run

```sh
./ntk-cli study --job examples/studies/workflow.json --workspace runs
```

On Windows use `.\ntk-cli.exe`. In the desktop app select **Unified workflow** and review the job before running it. The sample minimizes x² and (x − 2)² on [0, 2] subject to 0.25 ≤ x ≤ 1.75. Its 16 calls pay for four Morris responses, eight initial training points, two adaptive measurements and two confirmations. The search uses 48 model queries and uncertainty propagation uses another 32. Interpret the acceptance flag together with the diagnostics.

## Input contract

Supply `problem`, `seed`, `budget` and `stages`. Unknown fields fail parsing. Use finite numbers and explicit, matching units. Keys in the scalar `parameters` map define coordinate names. Each entry has `bounds` and `unit`. The `observables` map associates output names with unit strings. Use `"1"` for dimensionless quantities. Each objective names one output and a goal of `minimize` or `maximize`. Each constraint needs an output, a positive scale and at least one of `lower` or `upper`. Violation is the sum of distances outside the limits divided by their respective scales.

| Evaluator | Domain and responses |
|---|---|
| `schaffer` | Parameter `x` with any subset of `f1`, `f2` and `position` |
| `sphere` | One or more dimensionless inputs, response `y` equal to the sum of squares |
| `external` | Pass a [solver profile](SOLVER_CONNECT.md). Declare every input and a subset of its outputs. Names and units must match exactly. |

An external run may specify `problem.fidelity` and a separate `stages.confirmation.fidelity`. Use the existing level schema with a name and a map of positive physical settings to values and units. NTK verifies profile bindings before evaluation. The provider must establish that tighter controls increase accuracy. An omitted confirmation level reuses the primary level. A cache hit at that level is a replay, with no independent measurement. Inspect `cache_hits` and use distinct, validated settings for a high-fidelity check.

## Optional stages

Omit an unwanted stage. Input integrity, finite bounds, profile compatibility, resource limits and cancellation always apply. Design points can be generated without running a solver. A workflow with an empty `stages` object performs preflight only.

| Field in `stages` | Effect |
|---|---|
| `validation` | Set optional `max_cv_rmse`, `max_abs_error` and `require_feasible`. Thresholds must be nonnegative and have the corresponding stages enabled. |
| `sensitivity` | Request at least two four-level Morris trajectories. Each takes d + 1 responses for d parameters. All objectives reuse the same probes. |
| `design` | Number of initial points. Add explicit named coordinates through top-level `points`. |
| `evaluate` | Evaluate the combined design. Supply prior rows in top-level `observations` with `point`, `outputs` and optional positive `seconds`. |
| `surrogate` | Fit one cross-validated model for each observable. Requires at least four distinct evaluated or supplied rows. The final training set is limited to 4,096 rows. |
| `adaptive` | Count of measured additions. Cycle through objectives, rank a fresh 128-point Latin hypercube with feasibility and the requested acquisition, then refit. Requires surrogate fitting. |
| `optimization` | Upper bound on optimizer evaluations. With a surrogate, these are predictions. Otherwise they use the evaluator directly. |
| `uncertainty` | Number of independent uniform draws over the full box. Report mean, variance, 95th percentile, upper-tail CVaR and sample maximum by objective. Constraints do not truncate the input law. |
| `confirmation` | Check `count` distinct candidates from the predicted search front, or the measured front when no model search ran. Select the middle for one point or spread ranks across the first objective for several. |
| `reporting` | Supply a local [project](PROJECTS.md) name. The record stores the numerical job once with recursive reporting disabled. The reply includes its ID, output directory and artifact hashes. |

`budget.max_evaluations` bounds requests including cache hits. The planner reserves worst-case counts before launching the first external process. Up to 100,000 calls are supported per run. `max_wall_ms` controls the numerical run and passes a deadline to the batch solver. Long computations check cancellation at loop boundaries. Rendering is outside this deadline. `max_workers` between 1 and 64 caps the prediction pool. Solver requests run serially. For distributed batches see [workers](CLUSTER.md).

## Inspecting or overriding a strategy

The report records choices, reasons, ordered inputs, worker limits, seed and the worst-case reservation. The strategy is deterministic for fixed inputs, worker availability, solver output and recorded costs. Changing external runtimes can affect cost-based proposals.

| Decision | Default used by the planner |
|---|---|
| Initial design | Unshifted Sobol for at least eight points and up to sixteen parameters. Otherwise use seeded Latin hypercube. |
| Scalar optimization | Use stratified screening for constraints, non-smooth responses, positive noise or fewer than four evaluations. Smooth scalar intervals use Brent. Larger smooth boxes use L-BFGS-B when differentiability is declared and the budget covers at least 2d + 2 calls. Otherwise use Powell. |
| Multiple objectives | NSGA-II with population min(32, budget). At least four evaluations are required. |
| Response model | A local GP for rough data with at least sixteen samples. Otherwise use a global GP. |
| Acquisition | A hybrid weighted by estimated cost when expected runtime is at least one second. Otherwise use maximum variance for rough responses and expected improvement for smooth ones. |
| Parallel predictions | Use the smallest of available CPUs, the requested worker limit (default eight) and the number of risk draws. |

Built-in functions default to smooth. External responses need an explicit smoothness declaration for smooth search. The derivative flag indicates suitability for numerical differentiation. No analytic gradient crosses the solver protocol. A positive noise hint changes method choice. It does not fit a noise law. For example, append the following top-level field to select a seeded design and force distance-based proposals.

```json
"strategy": {
  "expected_seconds": 30,
  "smooth": true,
  "derivatives": false,
  "noise": 0.02,
  "design": "latin_hypercube",
  "model": "global",
  "acquisition": "space_filling",
  "optimizer": "nsga2"
}
```

Manual methods must be compatible with the objective count and constraints. The five optimizer values are `brent`, `powell`, `lbfgsb`, `nsga2` and `screening`. For paired multi-fidelity training use the specialized `fidelity_gp` study. The random stream offsets relative to the seed are 0 for the design, 1 for Morris, 2 plus the zero-based adaptive round, 5,000 for optimization and 5,001 for risk draws. Addition wraps at 64 bits. Sobol uses its canonical unshifted sequence.

## Results and limitations

`observations` holds training and supplied responses. `measured_front` also considers direct search results. `predicted_front` only contains model proposals. A point enters `confirmed_front` after evaluation and a fresh feasibility check. A threshold violation, an infeasible confirmation or too few distinct candidates sets `accepted` to false. Check `accepted` before deploying a setting. Numerical values remain available for diagnosis after a failed acceptance check.

The optional RMSE gate applies to every fitted response in its own units. The confirmation gate takes the maximum absolute difference across objectives at each requested point. Select these common thresholds only for comparable scales. Inspect individual errors for mixed units. These checks cover measured points and cross-validation folds. They cannot certify the entire design space. Monte Carlo summaries of predicted means exclude posterior uncertainty. Use [the dedicated uncertainty study](UNCERTAINTY.md) for additional distributions and diagnostics.

## Migrating from 1.x

Existing study kinds, solver profiles, C entry points, Python `study` calls and archive readers remain supported. There is no mandatory conversion. To combine several operations, create a new workflow with the original variable bounds and units, copy the objectives and constraints, and import verified rows in `observations`. Keep the 1.x job for replay. To match a direct NSGA-II run, choose the original population via the planner's limit, subtract 5,000 from the previous random seed modulo 2⁶⁴ and disable surrogate stages. Use the original `nsga2` job for a custom population or generation checkpoint.

The [replay check](../scripts/validate-workflow.py) compared the 1.9.0 standalone NSGA-II runner to direct workflow optimization over eight seeds. Both used the same bounds, constraints, population of 32 and 48 calls. All ordered fronts were identical. IGD uses the Euclidean distance in objective space to the nearest returned point, averaged over 1,001 equally spaced feasible x values. The reported interval resamples the eight seed results 4,000 times. [Measurements](../benchmarks/workflow-2.0/results.json)
