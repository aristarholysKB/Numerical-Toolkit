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
