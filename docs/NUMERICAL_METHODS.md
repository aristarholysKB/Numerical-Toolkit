# Numerical methods

The [2.0 experiment runner](WORKFLOW.md) composes existing estimators. Adaptive rounds target successive objectives in order. Predictions are scored separately from measured nondominated candidates. Monte Carlo summaries estimate the marginal response distribution over independent uniform coordinates. A held-out confirmation error is the largest absolute objective discrepancy at one selected point. The [scientific benchmark suite](SCIENTIFIC_BENCHMARKS.md) gives equations, independent reference solves and interval coverage limits.

The [mesh control guide](MESH_CONTROL.md) describes the Poisson reference, GCI applicability, local norms, degree budgets and matched indicator comparison.

The [inverse problem guide](CALIBRATION.md) covers weighted residuals, bounded updates, Tikhonov priors, posterior sampling, Jacobian diagnostics, expression dimensions and leave-one-out scoring.

The [uncertainty guide](UNCERTAINTY.md) gives input transforms, normalized derivatives, interaction estimates, resampling assumptions, robust objectives, polynomial basis order and the multilevel recommendation rule.

The [adaptive Pareto study](ADAPTIVE_PARETO.md) combines cross-validated surrogate predictions, constrained NSGA-II, cost-sensitive sampling and independent confirmation. The same guide describes root searches across disconnected domains.

For physical acceptance, a user supplies like-unit terms with signed dimensionless coefficients. NTK computes their sum with Neumaier compensation and rejects nonfinite values, mismatched units and out-of-range results. An energy balance in watts can combine measured absorbed power, heat loss and storage rate. The user must supply the actual model quantities, their reference convention and an absolute tolerance. The supplied power setting is a separate control. [Physical rules and stopping](RELIABLE_EXECUTION.md)

The curve selector withholds each interior node once, keeps both endpoints in training, and compares RMSE in physical response units. The optional error gate is evaluated on every selected column before export. [Approximation](APPROXIMATION.md)

Version 0.5 methods, including expected improvement, low-cost model adjustment, sensitivity statistics, and quadrature, are described in the [guide](ADVANCED_TOOLKIT.md).

For optimization, sweeps, interpolation, and grid convergence analysis, see [version 0.4](NUMERICAL_ACCELERATION.md). Below are the bisection and Brent–Dekker for root search.


## Bracketing a root

For a continuous function, opposite endpoint signs on a finite interval `[a,b]` imply the existence of a root. Strict monotonicity also guarantees uniqueness. NTK requires finite input, ordered endpoints and a sign change or an exact endpoint root. It compares signs directly to avoid overflow. Both methods retain a measured bracket.

## Tolerances, budget and error bounds

The coordinate criterion is `width ≤ x_abs_tol + x_rel_tol × |x_best|`. The residual criterion is `|f(x)| ≤ f_abs_tol`. Either can end the root search. For the heater, coordinate tolerance is in kW and residual tolerance is in °C. All tolerances must be finite and nonnegative. At least one coordinate tolerance must be positive. With zero residual tolerance, only an exact computed zero satisfies the residual criterion. If the first endpoint already satisfies the residual criterion, no second evaluation or bracket error bound is necessary.

A flat function can have a small residual far from a root. A bracket-based coordinate bound assumes continuity and reliable signs. For its midpoint the bound is half the width. For another reported point the safe bound is its distance to the more distant endpoint.

`max_evaluations` covers both endpoints and each accepted interior evaluation. Repeating `ask` for a pending point leaves the count unchanged. `max_iterations` limits interior steps. The runtime also tracks failed external attempts against its budget. Inspect the stop reason for exhaustion, cancellation or stagnation. Reject nonfinite solver values.

## Bisection

Bisection evaluates the midpoint and retains a half interval whose endpoints have opposite signs. After n halvings the width is W/2ⁿ. When the midpoint rounds to an endpoint, the method reports stagnation unless a convergence criterion has already been reached. Even-multiplicity roots can lack a sign change. Discontinuities can produce a sign change without a root.

## Brent–Dekker

Brent–Dekker uses secant or inverse quadratic interpolation when the measured values and step history permit a safeguarded step. Otherwise it bisects. Smooth simple roots often need fewer evaluations than bisection. The bracket provides a fallback when interpolation is unreliable. Noise and discontinuities can invalidate the physical interpretation of a small residual or a narrow interval. Numerical tests cover smooth reference problems, invalid values and stopping at finite precision.

## Demonstration of the heater

The synthetic solver is given by the formula:

```text
T(P) = 20 + 12P − 0.04P²
f(P) = T(P) − 500
1 ≤ P ≤ 100 kW
```

In this segment, `T'(P) = 12 − 0.08P > 0`, so the root is unique.

```text
P* = (300 − sqrt(42000))/2 ≈ 47.5304923404 kW.
```

Uniform Sweep has a 0.5 kW increments of 199 points, including both borders. The best value on the grid does not have to satisfy root-search tolerances. Comparison of the number of calculations should also show the actual error and residual, otherwise different accuracy requirements are compared.

## Sources

1. R. P. Brent, *Algorithms for Minimization Without Derivatives*, 1973, ch. 4-5; SIAM reprint, DOI [10.1137/1.9781611971229](https://doi.org/10.1137/1.9781611971229).
2. R. L. Burden, J. D. Faires, A. M. Burden, *Numerical Analysis*, 10th ed., 2016, §2.1 (bisection).
3. [SciPy `brentq`](https://docs.scipy.org/doc/scipy/reference/generated/scipy.optimize.brentq.html): an independent public reference implementation to extend comparative verification. SciPy is not a dependency of NTK. Comparison 0.1 is described in [protocol](../benchmarks/reference-scipy.md); it tests three smooth analytical problems.

## Dense posterior evaluation

For positive definite `K = LLᵀ`, the variance reduction satisfies `kᵀK⁻¹k = (L⁻¹k)ᵀ(L⁻¹k)`. A single forward solve suffices for this quadratic form. NTK retains the trend-estimation term, validates the variance against the existing roundoff bound and uses a full regularized refit when the incremental pivot becomes unreliable. [Measurement protocol](HARDWARE.md)
