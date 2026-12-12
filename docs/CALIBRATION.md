# Inverse problems and expression discovery

Run `ntk-cli study --job examples/studies/calibrate.json` for time series or `ntk-cli study --job examples/studies/discover.json` for a scalar table. The SDK accepts the same study requests.

## Forward calculation and data

The cooling fixture computes T(t) = ambient + (initial − ambient) exp(−rate t) and its time derivative `slope`. It includes a missing value, two observables with different measurement precision and a withheld intermediate temperature.

For a user solver, set `model` to `{"kind":"external","time_input":"t","fixed":{"load":10}}` and pass a reviewed `--profile`. The profile must declare all fitted parameters, the time input and all fixed controls exactly once. Use names and numerical units from that profile. For example, a heat-transfer model might fit a film coefficient and thermal conductivity, hold geometry and power fixed, and return sensor temperatures and boundary heat flux. Each forward calculation requests all observable outputs at each listed time. The provider must compute the physical state at that time from consistent initial and boundary conditions. This contract works with an evaluator that can sample any time independently. It can be expensive for transient solvers that rerun their entire history.

Use strictly increasing `times`. Each measurement supplies `time`, `output`, `value` and positive `sigma`. A null value skips a missing observation. `holdout: true` excludes that measurement from fitting and posterior updates. Linear, `pchip` and `natural_cubic` curves align simulation and observation grids within the simulation domain. Extrapolation is rejected. Check interpolation error by refining the time grid. A small training error alone cannot establish time accuracy.

## Estimation and diagnostics

Coordinates are normalized to their finite bounds. Each data residual is (prediction − measurement)/sigma. The loss is the sum of their squares plus optional per-parameter penalties ((parameter − prior mean)/prior standard deviation)². Supply `prior: [mean, standard_deviation]` to specify diagonal Tikhonov regularization, equivalent to a Gaussian prior under independent Gaussian measurement errors.

Derivatives use a 1e-5 step in normalized coordinates with endpoints clipped to the box. Gauss–Newton uses SVD least squares and backtracking. Levenberg–Marquardt adds diagonal damping scaled by Jacobian column norms. Both project the trial point into its bounds and accept only descent. The completion flag requires the projected gradient criterion. Inspect `fit.stop` and `objective_history` for budget exhaustion, rejected steps and stagnation. `max_evaluations` bounds whole forward calculations, including differences, optional posterior samples and a final evaluation for residuals. The report counts external calls and hits separately. The nested fit count excludes the final check.

Rank and conditioning use the weighted data Jacobian without prior or damping rows. Singular values below 1e-10 of the maximum are treated as unresolved. With full rank, the inverse information matrix provides local correlations. The reported linearized 95% intervals assume known independent standard deviations. They are omitted for active bounds or regularization. Rank loss also removes the correlation matrix. Global uniqueness does not follow from local rank. A positive held-out minus training weighted RMSE gap may signal overfitting, grid error or model discrepancy. Inspect the signed standardized residuals by channel and time.

To sample the bounded posterior add `"posterior":{"draws":4000,"burn_in":1000,"seed":17,"step":0.001}` to `settings` and increase the budget. The seeded random-walk Metropolis chain begins at the fitted mode, perturbs all normalized coordinates uniformly by ±step, rejects out-of-domain proposals, and accepts using the difference in negative half-loss. Parameters without a Gaussian prior use a uniform box prior. Check the acceptance fraction, trace, effective sample size and agreement across independent seeds before interpreting central intervals. A single chain can miss other modes.

## Small symbolic search

`discover` uses increasing scalar coordinates and response pairs. It enumerates subsets of 1, x, x², x³ and x⁴. Setting `symbolic: true` permits 1/x on domains excluding zero and exp(x) and log(x) for dimensionless arguments, with log restricted to positive x. Supply SI exponents in length, mass, time, current, temperature, amount, luminous intensity order. Each coefficient gets the output dimension minus its term's dimension. An optional list of permitted coefficient dimensions eliminates incompatible terms. Units must already be consistent. Exponents alone cannot distinguish offsets such as Kelvin and Celsius.

The complexity counts each addition and assigns costs 1 to constants and x, k to xᵏ, 2 to the reciprocal and 3 to exp and log. Column-scaled SVD fits the coefficients. Deficient designs and near-unit leverage are rejected. Leave-one-out residuals equal the ordinary residual divided by one minus its leverage. The report lists the nondominated frontier of complexity and validation RMSE. The selected index is the simplest member within `error_tolerance` of the best score. Positivity and nondecreasing constraints are checked on 257 domain points. They do not prove behavior between points or outside the interval. Use separate data to assess the selected expression.

## Reproduction

Run `python3 scripts/validate-calibration.py target/release/ntk-cli --scipy --output results.json`. The optional SciPy panel is an independent least-squares reference. Python is unnecessary to run the studies. [Recorded cases](../benchmarks/calibration-1.6/results.json) · [Portable build](PORTABLE_BUILD.md)

For one withheld intermediate temperature, absolute error at 36 forward evaluations was 0.720000 for linear interpolation, 0.067449 for PCHIP and 0.002632 for a natural cubic spline. All had the same training weighted RMSE of 2.79e-10. This comparison concerns one smooth cooling curve.

With heteroscedastic noise and eight matched seeds, both methods took a median of 36 forward evaluations and reached median absolute rate error 0.001185 under a cap of 256. The largest absolute parameter difference from the independent SciPy fit was 1.20e-7. The reference uses tighter termination thresholds and the same ceiling on residual evaluations, including numerical differentiation. No runtime comparison is implied.
