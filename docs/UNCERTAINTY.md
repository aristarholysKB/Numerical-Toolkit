# Uncertainty, sensitivity and robust design

Run the offline examples from a 1.5 development kit.

```sh
./ntk-cli study --job examples/studies/uncertainty.json
./ntk-cli study --job examples/studies/screening.json
```

Use the same JSON with the SDK's `study` call. The first example compares fixed settings `a=1` and `a=0.5` in the analytical model `a(x + y + xy) + (1 − a)²`. It minimizes upper-tail loss subject to at most 10% of samples exceeding 2. Both alternatives see the same inputs. The second example uses `a=1` and estimates factor indices. Analytical examples make zero external calls.

## Select a model

| Model | Required data |
|---|---|
| `{"kind":"interaction"}` | Analytical fixture with independent x and y, optional a |
| `{"kind":"external","quantity":"T"}` | A solver profile supplied separately. Input names must match the stochastic inputs and controls together. Each result must pass the profile's acceptance rules. |
| `{"kind":"surrogate","samples":[...],"options":{"methods":["global"]}}` | AHGP training records with `point` in sorted input name order and scalar `value`. Check the sampling domain against the training domain. Unbounded input laws can extrapolate. |

An external response and an AHGP prediction are different sources. The report separates evaluations, actual calls and verified cache hits. The total budget includes each requested point for every alternative. A failed evaluation aborts the study so that no failed value silently disappears from the input distribution.

## Propagation and optimization

The `propagate` analysis uses independent marginal laws. Each item in `inputs` specifies `kind` and these parameters.

| Law | Parameters |
|---|---|
| `uniform` | `lower`, `upper` |
| `triangular` | `lower`, `mode`, `upper` |
| `normal` | `mean`, `std_dev` |
| `lognormal` | `log_mean`, `log_std_dev` of the natural logarithm |
| `exponential` | `rate` |

Choose `random` for Monte Carlo, `latin_hypercube` for stratified marginals or `sobol` for deterministic quasi-Monte Carlo. The first two accept a seed and default to 42. For Sobol use a power-of-two draw count and omit the seed. Propagation centers each dyadic cell by adding 1/(2N) to the Joe–Kuo coordinates. This avoids an infinite normal quantile at the origin. Input probabilities are bounded away from 0 and 1 by 2⁻⁵³. Normal quantiles use bisection on the erfc tail.

Minimize over a finite list of `alternatives`, each containing the same fixed control names. Omit alternatives for propagation alone. `objective` accepts `mean`, `{"mean_variance":{"penalty":0.2}}`, `worst_case`, `quantile` or `cvar`. The variance penalty must have appropriate inverse response units. The sample quantile interpolates at (N−1)p. CVaR averages the largest N(1−p) losses using fractional weight on the last one. The worst case is the observed maximum. `upper` defines a strict exceedance. `max_violation_probability` rejects an alternative if the empirical fraction is too high. If none qualify the study returns no selection and an incomplete status. Sampled constraints cannot certify rare-event safety.

`input_variance` is the population variance of response means across draws. `surrogate_std_dev` gives each conditional model uncertainty separately. `numerical_error_bound` is optional user-supplied evidence from a discretization study. It is carried separately and does not change the empirical risks.

## Sensitivity

The `local` analysis takes `bounds`, interior `center` and `step` as a fraction of each input range. Central differences estimate partial derivatives. Elasticity is xᵢ ∂f/∂xᵢ divided by f, undefined at zero response. `morris` takes `bounds`, `trajectories`, even `levels` and `seed`. Effects are range-normalized.

The `sobol` analysis requires `independent: true` and uniform input boxes. It reuses the Jansen first-order and total estimators. Their difference estimates the combined interactions involving each factor. These differences overlap across factors. Small negative estimates from finite samples remain visible. Cost is (d+2)N responses. Optional `bootstrap` specifies 32 to 4096 replicates. The same row draws index A, B and every hybrid block. The 2.5% and 97.5% percentiles measure empirical stability. Quasi-random rows are dependent, so these are heuristic intervals. They have no guaranteed frequentist coverage for deterministic QMC.

## Experimental polynomial chaos

`pce: true` fits degree-two Legendre polynomials for 1 to 8 independent uniform inputs with (d+1)(d+2) to 16,384 draws. In t = 2u−1 the orthonormal columns are 1, all √3 tᵢ, all √5 (3tᵢ²−1)/2, then 3tᵢtⱼ for increasing i and j<i. Coefficients use SVD least squares with relative rank cutoff 1e-12. NTK rejects a deficient design. The constant term and sum of squared nonconstant coefficients estimate the mean and variance. Fit RMSE measures training residuals. Use held-out checks for discontinuous, high-order or localized responses.

## Fidelity recommendation

`fidelity_gp` retains separate sample sets and the existing autoregressive discrepancy model. Set the same nonempty `physics_id` at every level to bind the observable, units, boundary conditions and input meaning. Legacy unlabelled sets still require operator review. The report counts exact colocations and rejects mixed identities. Weak correlation or lack of validation improvement disables transfer. The new `next` field maximizes discrepancy variance times the squared downstream transfer gain per level cost across unseen point–level pairs. It is null if no positive eligible gain remains. This is a local variance proxy. Recheck with the selected solver and fidelity-specific cache key.

## Analytical comparison

For x+y+xy with independent unit uniforms, exact mean is 5/4 and variance is 55/144. Each method used 256 points. Randomized methods used eight seeds. The table shows median absolute errors for randomized methods and a single deterministic result for Sobol.

| Design | Mean error | Variance error |
|---|---:|---:|
| Monte Carlo | 0.025444 | 0.017774 |
| Latin hypercube | 0.001385 | 0.006312 |
| Centered Sobol | 0.000003815 | 0.00002125 |

The degree-two basis represents this analytical function exactly. All fitted mean and variance errors were below 4e-13. On 4,096 Jansen evaluations the two first-order estimates were 0.49102 and 0.49048 versus 27/55. Total estimates were 0.50898 and 0.50899 versus 28/55. Run `python3 scripts/validate-uncertainty.py target/release/ntk-cli --output results.json` to reproduce the [observations and resampling intervals](../benchmarks/uncertainty-1.5/results.json).
