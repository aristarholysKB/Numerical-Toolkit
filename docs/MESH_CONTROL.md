# Grid convergence and local refinement

Run `ntk-cli study --job examples/studies/mesh-convergence.json` for a manufactured Poisson problem. Use `ntk-cli study --job examples/studies/refine-mesh.json` to split one element and raise the degree on another. Both run locally through the CLI or SDK.

## A sequence of comparable grids

Supply at least four levels with strictly decreasing characteristic `spacing` and increasing `dofs`. Set `similar_grids` only after checking geometric similarity, consistent boundary data, materials, finite-element family, observable definition and negligible algebraic and time errors. Each accepted window uses two overlapping Richardson triples. The driver requires a common spacing ratio of at least 1.1, consistent signs, decreasing differences above roundoff, and observed orders agreeing within `order_tolerance`. Inspect the per-window diagnostics for oscillation or unreliable order. Failure of a window does not prevent later convergence on finer grids.

On a valid triple, write Q₁, Q₂, Q₃ from fine to coarse, r=h₂/h₁=h₃/h₂ and p=log((Q₃−Q₂)/(Q₂−Q₁))/log(r). The extrapolated limit is Q₁−(Q₂−Q₁)/(rᵖ−1). The absolute Grid Convergence Index multiplies the absolute correction by the safety factor. Compare this indicator to `tolerance` in observable units. This is a model-based diagnostic. It cannot certify the underlying physical problem.

| Source kind | How to supply levels |
|---|---|
| `poisson` | Set spacing to 1/(dofs−1). Solve −u″=π²sin(πx) on [0,1] with zero Dirichlet ends using continuous linear elements, two-point Gauss load quadrature and tridiagonal elimination. Integrate the computed solution. Cost is the element count. |
| `recorded` | Set a shared `physics_id` for the family, and include a `value` and positive `cost` per level. |
| `external` | Set the mesh parameter `input`, observable `output`, optional constants `fixed` and an installed solver profile. Provide distinct `control` values in profile units. Verify that the requested spacings and counts describe the meshes actually built. Cold cost is elapsed seconds from the source run, including for a cache hit. |

`minimize: dofs` stops at the first qualifying level. `minimize: cost` compares every eligible level within `max_dofs` and selects the cheapest. If no level satisfies the checks and tolerance, the result is incomplete.

## A local action on a scalar line mesh

The `refine_mesh` study consumes contiguous elements with closed bounds, polynomial degree p, strong residual norm R and combined face flux jump norm J. For length h use η²=(h/p)²R² + h J²/(2p). The `goal` policy multiplies η by the magnitude of an externally computed `dual_weight`. It is an indicator for targeting refinement. To estimate an actual goal error, supply a validated enriched adjoint and check the new solution.

Mode `h` bisects an element. Mode `p` raises its degree by one. Mode `hp` prefers p when the supplied smoothness flag is true, subject to `capabilities.max_degree` and `capabilities.split`. These capabilities are explicit provider assertions. NTK returns a new ordered element list and parent map. External meshing, hanging-node constraints and multidimensional conformity require provider support.

Each element permits one action per pass. Sort by squared indicator per additional scalar nodal degree of freedom. Mark until the requested `bulk_fraction` of squared indicator mass is covered or no legal action fits. The count 1+Σp includes both endpoints. An incomplete result retains the bounded mesh and reports the captured fraction. Re-solve and recompute indicators before another pass.

## Optional learned scores

A Rust provider can implement `ntk_convergence::mesh::MeshIndicator`. The file interface accepts `{"kind":"learned","model_id":"...","scores":[...]}`. Supply one finite, nonnegative score per element in the exact mesh order. Preserve the model digest, input mesh, features and preprocessing in the experiment. Learned scores cannot change geometry directly or bypass capability and count checks.

The design review covered three distinct approaches. No third-party implementation, weights or datasets were incorporated.

| Approach | Relevance and source review |
|---|---|
| [AMBER](https://arxiv.org/abs/2505.23663) | Iterative resolution prediction could supply a target size field. No license was identified in the [repository root](https://github.com/NiklasFreymuth/AMBER). Obtain terms before any reuse. |
| [ASMR++](https://github.com/NiklasFreymuth/ASMRplusplus) | Message-passing agents make local splitting decisions with spatial rewards. The repository lists MIT. A score adapter would still require an independent error check. |
| [G-Adaptivity](https://github.com/JRowbottomGit/g-adaptivity) | Optimized graph-based mesh relocation changes node positions. The repository lists Apache-2.0. Relocation requires topology and element-quality checks beyond this splitter. |

## Matched reference checks

The example stopped at 65 nodal degrees of freedom. The computed integral differed from 2/π by 1.27834e-4. The estimated absolute GCI was 1.59741e-4, below the requested 2e-4. The next finer level was unnecessary.

The independent marking benchmark uses twelve held-out one-dimensional sine mixtures. For constant-coefficient 1D Poisson with exact loads the piecewise-linear Galerkin solution is the nodal interpolant. An independent Python reference evaluates its L² error with 64 midpoint samples per element. A five-neighbor regressor trained on 24 other fields estimates local interpolation error from residual, jump and midpoint forcing. Each adaptive method splits four of eight intervals. All methods finish with 13 nodal degrees of freedom. The full-mass target deliberately remains unmet to test budget handling.

| Marking | Median L² error |
|---|---:|
| Uniform | 0.02159 |
| Residual | 0.02464 |
| Prescribed goal weight | 0.03191 |
| Five-neighbor score | 0.01957 |

The intervals overlap. The goal-weighted baseline prioritizes one end of the line, so global L² error is only a secondary metric. This experiment evaluates a small independent predictor. It makes no performance claim about the reviewed publications or production FEM solvers. [Raw runs, selected elements and bootstrap intervals](../benchmarks/mesh-1.8/results.json) · [Verification script](../scripts/validate-mesh.py)
