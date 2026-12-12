# Fidelity, sampling and mesh adaptation

A fidelity level describes numerical settings for a physical evaluation. Supply a name, named positive controls with explicit units, and optionally a positive expected cost in seconds. A profile binds these controls to solver parameter names. A mesh size, time step, iterative tolerance or model-specific positive setting can use this contract. A solver profile defines the physical meaning and units. NTK checks units exactly and preserves the complete request in its identity and execution record.

```json
{"fidelity_controls":{"element_size":{"parameter":"h","unit":"mm"}}}
```

Pass this field in a version 1 profile. A CLI evaluation can then add `--fidelity '{"name":"fine","settings":{"element_size":{"value":0.5,"unit":"mm"}}}'`. A COMSOL driver passes `h` with units in the parameter list. A MAPDL deck can use `{{fidelity:h}}` in the model's declared unit system. The generic driver receives the JSON request. A profile can bind multiple controls. Different fidelity settings produce distinct cache keys. [Solver profiles](SOLVER_CONNECT.md)

## Multilevel response model

```sh
./ntk-cli study --job examples/studies/fidelity-gp.json
./ntk-cli study --job examples/studies/convergence.json
```

The experimental `fidelity_gp` study accepts ordered levels with unique names, positive relative costs and separate observations. At each higher level fit `fⱼ(x) = ρⱼ fⱼ₋₁(x) + δⱼ(x)`. Estimate the slope by centered regression against lower-level predictions at the current training coordinates. A Matérn 5/2 GP fits the discrepancy. Compare transfer with an independent high-level GP in up to four held-out folds, re-estimating the slope from each training fold. Transfer requires the specified minimum absolute correlation (default 0.25) and at least 1% improvement in held-out RMSE. Degenerate lower predictions fall back to the independent fit. The report gives the fitted slope, correlation, both CV errors and the decision per level.

The variance treatment uses a conservative sum of component standard deviations. The suggested next fidelity ranks squared component uncertainty propagated to the highest level per unit cost. It is a heuristic at a requested location. Confirm its benefit using independent high-fidelity evaluations. [Kennedy and O’Hagan](https://doi.org/10.1093/biomet/87.1.1) · [Synthetic transfer experiments](../benchmarks/adaptive-1.3/fidelity-active.json)

The `convergence` study handles ordered grid spacings or time steps with a common refinement ratio. It computes the observed order, Richardson limit and fine-level Grid Convergence Index. It rejects oscillatory, constant or non-contracting differences. A fourth setting permits an overlapping-triple order check. Similar geometry, asymptotic power-law behavior and sufficiently small iterative error are engineering prerequisites. Keep discretization estimates, solver residuals, surrogate uncertainty and model-form error separate in a report. [GCI reporting procedure](https://doi.org/10.1115/1.2960953)

## Choosing the next physical evaluation

```sh
./ntk-cli study --job examples/studies/recommend.json
```

The `recommend` study fits the objective and returns a ranked batch from an explicit candidate list or generated Sobol/LHS design. It makes zero external solver calls. Submit selected proposals through the usual solver interface, append verified observations and repeat within the study budget. Choose expected improvement, probability of improvement, upper confidence bound for maximization, lower confidence bound for minimization, maximum variance or space filling. `beta` controls the confidence-bound exploration term. Use `options.methods` to choose a global GP or AHGP.

Each constraint can specify a lower bound, an upper bound or both and its measured samples. Independent constraint GPs estimate the joint feasibility probability by multiplication. EI and PI use the best observed jointly feasible objective. With no jointly feasible incumbent they prioritize feasibility. The adjusted utility multiplies by feasibility and divides by the positive candidate cost. Signed confidence bounds first shift by a common pool minimum. Supply `min_distance` for Euclidean separation in the bounds-normalized coordinates. A physical `trust_box` restricts the candidate pool for local refinement. Candidate costs, independence and trust-box choice are assumptions to validate for a particular solver. [Efficient global optimization](https://doi.org/10.1023/A:1008306431147) · [Constrained Bayesian optimization](https://proceedings.mlr.press/v32/gardner14.html)

## Mesh exchange

The `MeshAdapter` trait accepts an input artifact (path, format, SHA-256, length unit), geometry parameters, target size and an element budget. The `adapt_line_mesh` study implements a CPU-only reference provider for scalar, linear, one-dimensional elements. It verifies the input digest, preserves the domain and writes a new content-addressed artifact under `workspace/meshes`.

An `ntk-line-v1` file contains strictly increasing `nodes` and one finite nonnegative dimensionless `indicator` per element in the `indicators` array. Runs with indicators below 0.25 use twice the target spacing. Runs above 1 use half the target spacing. Intermediate runs use the requested spacing. Boundaries between bands are preserved. Each group's previous largest indicator is propagated as provenance. A subsequent solve supplies fresh indicators. The report gives node and element counts, scalar degrees of freedom, minimum/maximum lengths and their ratio before and after adaptation. A SHA mismatch or an unsatisfied element budget fails the job.

```sh
./ntk-cli study --workspace examples/approx --job examples/studies/line-mesh.json
```

Register the resulting file as a profile resource to bind a solver result to that mesh. The example is specific to a line with fixed geometry. Three-dimensional element quality, boundary labels, PlasmaMesh and learned mesh generators require dedicated providers. [Rust mesh contract](https://github.com/AristarhK/Numerical-Toolkit/blob/38ad1d4efb0002a9f030df4d27c2d21a61f4b845/crates/ntk-core/src/mesh.rs)
