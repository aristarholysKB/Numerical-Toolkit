# Scientific benchmarks for NTK 2.0.0

The [raw results](../benchmarks/workflow-2.0/scientific.json) include seed-level errors, empirical coverage, minima, maxima and 95% bootstrap intervals for the medians. A separate [workflow comparison](../benchmarks/workflow-2.0/results.json) checks identical results between 1.9.0 and 2.0.0. The sample sizes support regression testing. They are small for claims about the superiority of a method.

## Reproduce the panel

Build the release kit from this source revision and set `KIT` to its extracted directory. The verification driver uses Python, NumPy and SciPy. The optimized example uses the same Rust libraries as the application.

```sh
cargo build --release --locked -p ntk-studies --example scientific
cargo test --release --locked -p ntk-studies --example scientific
OPENBLAS_NUM_THREADS=1 python3 scripts/benchmark-scientific.py --kit "$KIT" \
  --example target/release/examples/scientific --output /tmp/scientific.json
python3 scripts/validate-workflow.py --kit "$KIT" --output /tmp/workflow.json
```

With a separately built 1.9.0 executable, append `--baseline-1-9 /path/to/1.9.0/ntk-cli` to the last command. Otherwise it compares with the standalone 1.x job format in the current build.

Recorded on Linux x86-64 with an AMD EPYC 9V74, a four-CPU quota, Rust 1.94.0, release optimization and f64. The driver reports platform and library versions. Wall time covers numerical work and the Rust subprocess. Driver CPU includes SDK execution. Linux child CPU and peak RSS are separate process counters. The child's peak may include interpreter memory inherited at process creation. No GPU ran. For variable costs, worker scaling and other algorithms see [adaptive acquisition](ADAPTIVE_PARETO.md), [cluster measurements](CLUSTER.md), [calibration](CALIBRATION.md) and [earlier numerical checks](BENCHMARKS.md).

## Optimization

Every pair uses 256 objective evaluations. Seeds are 17, 91, 130, 513, 610, 811, 934 and 1337. Medians use all eight runs. The driver resamples seeds with replacement 4,000 times using NumPy seed 261. All 88 comparisons returned finite results. A failed optimizer or a budget mismatch stops the panel. The random baseline uses a uniform design. Differential evolution starts at its first point. Columns below show the absolute difference from the known minimum.

| Function | Domain | Random | Differential evolution |
|---|---|---:|---:|
| Sphere | [−5, 5]² | 0.09092 | 0.00551 |
| Rosenbrock | [−2, 2]² | 0.06743 | 0.06183 |
| Rastrigin | [−5, 5]² | 2.33142 | 1.78592 |
| Ackley | [−5, 5]² | 2.24662 | 0.50102 |
| Griewank | [−600, 600]² | 1.06679 | 0.35336 |
| Branin | [−5, 10] × [0, 15] | 0.07239 | 0.08717 |
| Hartmann 3 | [0, 1]³ | 0.12462 | 0.05336 |
| Levy | [−10, 10]² | 0.12530 | 0.00681 |

Branin favored random sampling at this budget. The Rosenbrock medians are close. Inspect dispersion before choosing a method for any particular application.

The multiobjective tests minimize two outputs over six normalized inputs. NSGA-II uses a population of 32. The baseline uses the nondominated subset of 256 uniform points. IGD is the average nearest Euclidean distance over 1,001 equally spaced parameter values on the analytic front. Hypervolume uses the upper reference point (4, 11) and the dominated union of rectangles. Smaller IGD and larger hypervolume are favorable within a row. WFG4 uses two position coordinates and four distance coordinates with the standard multimodal transformation.

| Problem | Random IGD | NSGA-II IGD | Random volume | NSGA-II volume |
|---|---:|---:|---:|---:|
| ZDT1 | 0.94301 | 0.62592 | 38.78152 | 40.25440 |
| DTLZ2 | 0.11691 | 0.03251 | 42.84310 | 43.16867 |
| WFG4 | 0.33424 | 0.14975 | 32.19393 | 35.20058 |

These are representative members of three problem families. ZDT1 still shows substantial front error at this budget.

## Prediction and uncertainty

The 48 holdout designs use independent uniform coordinates for 24 fitting observations, 64 calibration observations and 128 final observations. The global GP uses its default fixed RBF length. Forrester with two fidelities also uses 48 cheap observations from 0.5 f(x) + 10(x − 0.5) − 5. Its extra data matter when comparing cost. The noisy sine uses independent Gaussian noise with standard deviation 0.01 + 0.2x. Prediction errors there use the noiseless signal, while both interval columns use fresh noisy observations. Calibration uses held-out absolute residuals and the finite-sample 95% order statistic. The script checks the reported coverage against the returned intervals point by point.

| Case | RMSE | R² | Nominal observation coverage | Calibrated coverage | Calibrated width |
|---|---:|---:|---:|---:|---:|
| Forrester | 0.21957 | 0.99608 | 1.56% | 97.66% | 0.59485 |
| Ishigami | 4.58066 | −0.52920 | 35.16% | 95.31% | 20.31462 |
| Friedman 1 | 3.12935 | 0.59289 | 98.44% | 94.14% | 12.23373 |
| Heteroscedastic sine | 0.15951 | 0.94984 | 0% | 94.53% | 0.72396 |
| Discontinuity | 0.20774 | 0.91866 | 0% | 94.53% | 1.19482 |
| Forrester with two fidelities | 0.16986 | 0.99779 | 1.56% | 98.05% | 0.58176 |

The fixed-kernel model is overconfident in several cases. The negative median R² on Ishigami means a constant test-set mean had lower squared error in at least half the runs. Wide calibrated intervals can restore marginal coverage while leaving a poor predictor. Check interval width and out-of-sample errors before spending a solver budget on model recommendations. This result particularly limits the automatic global GP choice with small designs.

### Fitting the covariance on the same samples

A second pass reused the exact training, calibration and evaluation points on all five single-fidelity cases. It enabled the existing `optimized` method, which tunes covariance parameters by likelihood using training data alone. Together the two passes include 88 fits. No extra response calls were made for the second fit of each dataset. These are medians over the same eight seeds. The table retains interval width because high coverage can result from intervals that are too broad for the application.

| Case | Optimized RMSE | Optimized R² | Nominal coverage | Calibrated coverage | Calibrated width |
|---|---:|---:|---:|---:|---:|
| Forrester | 0.03138 | 0.99995 | 93.36% | 96.09% | 0.09052 |
| Ishigami | 2.79149 | 0.44589 | 88.28% | 94.53% | 13.03355 |
| Friedman 1 | 2.32968 | 0.75715 | 82.81% | 94.53% | 9.60671 |
| Heteroscedastic sine | 0.08282 | 0.98626 | 90.63% | 93.36% | 0.55928 |
| Discontinuity | 0.16840 | 0.94726 | 91.80% | 92.58% | 0.92898 |

Median RMSE fell in all five cases. Coverage still varied by case. The workflow accepts `"strategy": {"model": "optimized"}` for a manual trial. Fitting requires extra factorization work. This comparison holds the response budget fixed and does not measure total adaptive search cost. The default selector remains unchanged pending timing across problem sizes and independent end-to-end trials.

## Linear systems and engineering checks

A fixed-mean GP with eighteen sites and kernel condition number 1.58 × 10¹¹ agreed with the independent NumPy mean to 5.46 × 10⁻¹² on 41 queries. The native one-dimensional Poisson finite element implementation matched SciPy sparse elimination of the same assembled load to 2.23 × 10⁻¹⁶ across five grids. The finest accepted result still differed from the continuum integral 2/π by 0.00012783. Algebraic agreement and discretization accuracy answer different questions.

Nine manufactured field tests exercise the native Simpson quadrature on 17, 33 and 65 nodes. SciPy supplies the nodal reference for steady conduction, the Laplace equation and a single implicit time step for a decaying heat mode. The time-dependent reference is the continuous-space backward Euler step at Δt = 0.1. The finest integral had relative error 9.98 × 10⁻⁵. Other tests integrate a Stefan–Boltzmann radiation law, a uniform axial strain displacement field, three exponential heat-exchange profiles and an exponential skin-loss profile representing induction heating. These test postprocessing of prescribed fields. A general thermal, elasticity or electromagnetic finite element solver is outside their scope. Commercial models require [external validation](VALIDATION_EXTERNAL.md).
