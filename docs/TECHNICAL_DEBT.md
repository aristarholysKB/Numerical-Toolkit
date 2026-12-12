# Engineering debt and acceptance gates

| Area | Risk | Closure evidence |
|---|---|---|
| Process lifecycle | Program exit or an incomplete export can lose a long solve. A solver save requires an explicit provider handshake. | Cancellation, timeout, malformed data, incompatible recovery and replay tests on isolated runs |
| Vendor semantics | Named selections, dataset binding, solver revision, licensing and filesystem permission depend on the installation. | [Workstation checks](VALIDATION_EXTERNAL.md) with a copied model on each supported installation |
| Cache identity | Adding serialized defaults invalidates existing request hashes. | Omit absent options and compare old profiles with saved pre-change identities |
| Statistical calibration | Small folds can underestimate uncertainty and dense searches scale poorly. | Matched held-out errors, interval coverage, repeated timing and memory measurements by sample count |
| Resource control | Slots only coordinate processes sharing one workspace. Native thread hints can be ignored. | Cross-process limits, physical host telemetry and oversubscription tests on both operating systems |
| Reproducible optimization | Receipt replay depends on the proposal algorithm and RNG stream remaining identical. | Pin algorithm/seed to the record and reject divergent requests. Check split-run equivalence. |
| Distributed trust | Local SQLite and file locks alone cannot coordinate untrusted workers. | Authenticated encrypted transport, leases and idempotent result commits before remote execution |
| Robust design | Chance constraints and worst cases are empirical. The paired row bootstrap describes sensitivity to sampling on one Sobol net. | Run independent validation designs and randomized digital shifts, with separate physical and numerical uncertainty. |
| Model validity | A fit or a converged solver can still violate physical bounds. | Keep validation evidence and distinguish predictions, measured outputs and commanded settings |

## 2.0.0 follow-up

| Area | Remaining work | Evidence needed |
|---|---|---|
| Strategy | Heuristics rely on user hints and elapsed costs. The automatic global GP can badly underestimate uncertainty. | Repeat the [coverage panel](SCIENTIFIC_BENCHMARKS.md) on independent designs, including scaled targets, before promoting new selection rules. |
| Confirmation | Thresholds apply across measured quantities in their respective units. A repeated evaluation may reuse a cached response. | Per-output tolerances and independently verified finer controls on a real model |
| Resources | Workflow solver requests are sequential. CPU prediction quotas and estimated GP memory do not cap aggregate external RSS. | Process-tree limits and measured host and accelerator memory on supported OS installations |
| Restart | Optimizer, project and solver recovery have different scopes. An incomplete unified workflow has no whole-pipeline resume journal. | Forced interruption at each stage with verified request and artifact replay |
| Scientific scope | Current multiobjective tests cover one member of each suite. Most engineering fields are prescribed profiles. | Additional problem instances, transient convergence in time and independent higher-dimensional FEM solves |
