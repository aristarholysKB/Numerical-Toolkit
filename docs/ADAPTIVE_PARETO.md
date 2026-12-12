# Verified adaptive optimization

Run `ntk-cli study --job examples/studies/adaptive-pareto.json`. For an external run remove `benchmark`, define continuous variables and named objectives and constraints, and pass `--profile PATH --workspace DIR`. A profile supplying the same names must return all responses in one consistent run. For an external memory budget set `limits.memory_mib` in the Linux profile.

## What counts as evidence

Start with a seeded Latin hypercube. The driver fits one AHGP hierarchy per required response. Each round generates a surrogate NSGA-II population and adds a Latin exploration design. It removes repeats and candidates too close to observations in unit-box Euclidean distance. The default separation is 1e-8. Objectives take turns driving scalar acquisition. The cost model interpolates cold time by inverse distance. A hit contributes its original timing to the cost model, with a 1 ms floor. Each attempt separately records actual elapsed time. The analytical fixture uses synthetic work `1 + |x|`.

Each round records the predicted Pareto front before verification, validation RMSE, peak candidate uncertainty and possible improvement. Only a successful solver response, verified cache record or explicit analytic fixture can enter `observations`. NTK checks constraints on these actual outputs and recomputes `confirmed_front` over every observation. An interrupted or failed attempt has a wall cost and produces no observation. A repeat with identical inputs and cache provenance can reuse completed evaluations.

## Acquisition and limits

`recommend` and `adaptive_pareto` accept `curvature`, `local_error` and `{"hybrid":{"weights":[1,1,1,1],"alpha":1,"epsilon":1e-8}}` alongside existing EI, PI, confidence bounds, variance and distance. The experimental hybrid computes

`score = dot(normalized_weights, normalized_components) × P(feasible) / (cost + epsilon)^alpha`.

The terms are posterior standard deviation, sum of absolute second derivatives in unit coordinates (1% centered differences with the center moved inside each boundary), absolute out-of-fold error at the nearest training point, and expected improvement over the best feasible observation. Scale each term by its pool maximum, treating a zero maximum as zero. Divide nonnegative weights by their positive sum. If every utility vanishes, use distance. Constraint probabilities use separate Matérn GPs under an independence assumption. Zeroing a weight suppresses that term. Setting `alpha` to zero removes cost weighting. This rule is experimental. It does not estimate hypervolume improvement.

`max_evaluations` counts verification requests including cache hits. The first failed request stops the job. `max_concurrent_jobs` must permit one verification. The driver is sequential. `max_wall_ms` checks a monotonic deadline between operations and caps the child timeout. A dense factorization or process cleanup may finish later. `max_memory_mib` checks a planning estimate for dense factors, candidate storage and any child reservation. Linux enforces the child address-space limit with prlimit. This estimate cannot bound total process RSS or every model retained by an ensemble. Use an OS limit for a hard aggregate cap.

After a feasible observation, optional `target_accuracy`, `target_uncertainty` and `target_improvement` bound the rotating objective's cross-validation RMSE, maximum candidate standard deviation and maximum candidate EI in response units. They describe the sampled pool and current objective. They give no bound on global Pareto error. Inspect all objectives before accepting the design.

## Disjoint root searches

For `operating_point`, list sorted disjoint closed intervals in `excluded`, for example `[[3,4],[8,9]]`. Observations in these regions are ineligible. A sign change across a gap cannot form a bracket. Inspect `intervals` and choose `interval_index` when several remain. After a valid bracket is selected, Brent–Dekker controls every new point. It requires continuity within the bracket and verified signs. A short bracket and a confirmed residual are reported separately.

## Equal-budget experiment

Run `python3 scripts/benchmark-adaptive-pareto.py target/release/ntk-cli --output runs.json`. The constrained Schaffer problem has a known feasible arc for x in [0.25, 1.75]. Each of eight seeds shares six initial points across policies, then adds four verifications. Hypervolume uses reference (5, 5). IGD averages the Euclidean distance from 1,001 equally spaced parameter values on the exact arc to the nearest verified response pair. The table shows medians.

| Policy | Hypervolume ↑ | IGD ↓ | Synthetic work ↓ |
|---|---:|---:|---:|
| EI per cost | 21.0980 | 0.24695 | 18.34 |
| Distance per cost | 21.3691 | 0.15371 | 19.22 |
| Hybrid | 21.1383 | 0.23249 | 18.45 |
| Hybrid without cost | 21.3010 | 0.19546 | 19.56 |

Distance covers this simple arc best. Cost weighting reduced median synthetic work for the hybrid and worsened its coverage. No FEM timings were used. [Coordinates, component ablations and bootstrap intervals](../benchmarks/adaptive-1.4.2/schaffer.json)
