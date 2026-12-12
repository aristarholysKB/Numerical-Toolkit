# Adaptive engine benchmarks

For the 2.0.0 analytic functions, independent interval checks, sparse and ill-conditioned equations and prescribed engineering fields, see the [scientific benchmark suite](SCIENTIFIC_BENCHMARKS.md). The following results describe the earlier adaptive engine.

The analytic suite uses the same training coordinates and independent test coordinates for every eligible method. It covers ten scalar functions (linear through oscillatory, noisy and multiscale), plus Rosenbrock, Branin, Hartmann 3, Ackley and Rastrigin. Training sizes are 3, 5, 10, 20, 50, 100, 500 and 1,000. Seeds 18 and 130 produce two designs per size. Each test set contains 49 off-grid coordinates. Multidimensional runs also reserve 24 calibration observations. The noisy scalar test scores the latent target. The separate interval ablation scores fresh noisy observations.

NRMSE is RMSE divided by the range of the held-out truth. R² uses the held-out mean. CSV rows record absolute errors, coverage and mean width where available, model choice, corrections, training/calibration/test calls, wall time and process high-water RSS on Linux. An eligible scalar run times validation, selection and final fit together. Prediction time includes the 49 queries and two endpoint table values. Times are single-process wall measurements on a shared machine and include scheduling noise. No licensed solver calls were made. [All analytic runs](../benchmarks/adaptive-1.3/analytic.csv)

## Equal sample sizes

At 20 points the table gives medians across functions and both seeds. The range in the last column runs from the smallest to the largest case NRMSE. Multidimensional methods use the same normalized training design; the raw scores from different functions stay in the CSV.

| Scope | Method | NRMSE | Fit ms | Prediction ms | Peak KiB | NRMSE range |
|---|---|---:|---:|---:|---:|---|
| 1D | linear | 0.019245 | 0.044 | 0.003 | 1608 | 4.6e-17–0.31 |
| 1D | polynomial | 0.059108 | 0.061 | 0.002 | 1612 | 8.9e-17–0.37 |
| 1D | pchip | 0.0076774 | 0.041 | 0.004 | 1600 | 5.6e-17–0.31 |
| 1D | spline | 0.007361 | 0.044 | 0.004 | 1610 | 5.6e-17–0.36 |
| 1D | rbf | 0.011302 | 0.147 | 0.009 | 1622 | 2e-05–0.86 |
| 1D | gp | 0.0026714 | 0.966 | 0.044 | 1636 | 1.1e-06–0.29 |
| 1D | hgp | 0.022479 | 0.295 | 0.084 | 1654 | 6.2e-05–1.3 |
| 1D | ahgp | 0.003397 | 3.983 | 0.046 | 1684 | 5.2e-06–0.35 |
| 1D | auto | 0.0026714 | 4.012 | 0.003 | 1684 | 4.6e-17–0.29 |
| 2D/3D | gp | 0.165 | 0.132 | 0.042 | 1612 | 0.035–1.7 |
| 2D/3D | ahgp12 | 0.10109 | 1.199 | 0.075 | 1624 | 0.038–0.31 |
| 2D/3D | ahgp13 | 0.10278 | 1.177 | 0.044 | 1646 | 0.035–0.26 |

Of 1,680 comparisons, 1,450 completed and 230 exceeded the declared dense-work budget. Lightweight scalar methods also ran at 500 and 1,000 points. Ordinary GP and classical interpolators can outperform a cascade. The selector can choose a model with a worse independent error than a competing candidate. Interior validation cannot characterize extrapolation.

## Ablations

Each row below summarizes nine matched experiments with 20 training, 24 calibration and 61 test observations, using three seeds and three targets. Coverage is a fraction. The normalized and raw global GP controls use physically equivalent priors. Fixed depths force zero, one or two cross-fitted corrections. The legacy and new selectors choose depth using training data. [Full ablation results](../benchmarks/adaptive-1.3/ablation.csv)

| Variant | Median NRMSE | Nominal coverage | Calibrated coverage | Median fit ms |
|---|---:|---:|---:|---:|
| raw_gp | 0.0968 | 0.000 | — | 0.019 |
| global | 0.0968 | 0.000 | 0.967 | 0.127 |
| legacy_selection | 0.0497 | 0.918 | 0.951 | 1.201 |
| cascade_selection | 0.0748 | 0.836 | 0.934 | 1.083 |
| fixed_kernel_residual | 0.0968 | 0.000 | 0.967 | 0.251 |
| fixed_cascade_0 | 0.0609 | 0.869 | 0.951 | 0.169 |
| fixed_cascade_1 | 0.0904 | 0.656 | 0.967 | 0.484 |
| fixed_cascade_2 | 0.1258 | 0.705 | 1.000 | 1.268 |
| hard_local | 0.1527 | 0.000 | 0.918 | 0.107 |
| smooth_local | 0.1528 | 0.000 | 0.918 | 0.109 |

Forced corrections increased median error in this panel. The fixed, very small nugget made several nominal bands overconfident. Split calibration widened them. Smoothing the local transition improved continuity, with comparable median accuracy to the hard split.

## Archived data and fidelity

The identical 1.2 default configuration reproduces the archived heater RMSE of approximately 0.030073 and busbar RMSE of approximately 0.061828. Source-built 1.2 and 1.3 binaries were each timed three times using the same two held-out datasets. The JSON includes elapsed training/prediction time, peak RSS, selected models and observation counts. The five-point tungsten regression separately reproduces 255.284858357 °C cross-validated RMSE. The data support no general speedup claim. [Paired archive measurements](../benchmarks/adaptive-1.3/archival.json) · [Baseline audit](../benchmarks/adaptive-1.3/BASELINE.md)

The synthetic fidelity experiment used 41 low-, 15 middle- and nine high-fidelity observations. At seed 18 the correlated hierarchy obtained 0.000827 RMSE versus 0.019062 for a high-only model on 61 independent points. The constant low-level control triggered the independent fallback for the middle level. In the equal-call active-design experiment six extra proposals incurred 20 cost units for each policy. These runs establish neither universal transfer benefit nor a cost saving. [Per-seed fidelity and active-design results](../benchmarks/adaptive-1.3/fidelity-active.json)

## Reproduction on Linux

Build the baseline `measure` example in a separate directory containing the source from `v1.2.0`. Pass its absolute path as `BASELINE_MEASURE`. Use the same toolchain, lockfiles, release flags and machine for both revisions.

```sh
cargo build --release --locked -p ntk-surrogate --example measure -p ntk-studies --example measure_curve
cargo build --release --locked -p ntk-cli
examples="${CARGO_TARGET_DIR:-target}/release/examples"
python3 scripts/benchmark-adaptive.py --examples "$examples" --baseline "$BASELINE_MEASURE" --output analytic.csv
python3 scripts/ablate-cascade.py --binary "$examples/measure" --baseline "$BASELINE_MEASURE" --output ablation.csv
python3 scripts/validate-adaptive-studies.py "${CARGO_TARGET_DIR:-target}/release/ntk-cli" --output fidelity-active.json
```
