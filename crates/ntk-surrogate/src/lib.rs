//! Gaussian process regression, hierarchy selection and uncertainty calibration.
#![forbid(unsafe_code)]
pub mod acquisition;
pub mod bayes;
pub mod covariance;
use anyhow::{ensure, Context, Result};
pub use covariance::Covariance;
use nalgebra::{linalg::Cholesky, DMatrix, DVector, Dyn};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Kernel {
    pub length_scales: Vec<f64>,
    pub signal_variance: f64,
    #[serde(default)]
    pub noise_variance: f64,
    /// None selects ordinary Kriging with a generalized least-squares intercept.
    pub mean: Option<f64>,
}
impl Kernel {
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.length_scales.is_empty()
                && self.length_scales.iter().all(|x| x.is_finite() && *x > 0.0),
            "positive finite length scale required for every coordinate"
        );
        ensure!(
            self.signal_variance.is_finite()
                && self.signal_variance > 0.0
                && self.noise_variance.is_finite()
                && self.noise_variance >= 0.0
                && (self.signal_variance + self.noise_variance).is_finite(),
            "invalid signal/noise variances"
        );
        ensure!(self.mean.is_none_or(f64::is_finite), "mean must be finite");
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub point: Vec<f64>,
    pub value: f64,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Prediction {
    pub mean: f64,
    pub std_dev: f64,
}
#[derive(Default, Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trend {
    #[default]
    Constant,
    Linear,
    Quadratic,
}

impl Trend {
    fn basis(self, x: &[f64]) -> Vec<f64> {
        let mut h = vec![1.0];
        if matches!(self, Self::Linear | Self::Quadratic) {
            h.extend_from_slice(x);
        }
        if matches!(self, Self::Quadratic) {
            for (i, &v) in x.iter().enumerate() {
                h.extend(x[i..].iter().map(|w| v * w));
            }
        }
        h
    }
}
struct Regression {
    weights: DMatrix<f64>,
    information: Cholesky<f64, Dyn>,
    beta: DVector<f64>,
}
pub struct GaussianProcess {
    kernel: Kernel,
    shape: Covariance,
    trend: Trend,
    samples: Vec<Sample>,
    factor: Cholesky<f64, Dyn>,
    alpha: DVector<f64>,
    regression: Option<Regression>,
    nll: f64,
    pub jitter: f64,
    pub pivot_ratio: f64,
}
impl GaussianProcess {
    pub fn fit(samples: &[Sample], kernel: Kernel) -> Result<Self> {
        Self::fit_with(samples, kernel, Covariance::Rbf, Trend::Constant)
    }
    pub fn fit_with(
        samples: &[Sample],
        kernel: Kernel,
        shape: Covariance,
        trend: Trend,
    ) -> Result<Self> {
        kernel.validate()?;
        shape.validate()?;
        ensure!(!samples.is_empty(), "empty training set");
        for s in samples {
            Self::check_sample(s, &kernel)?;
        }
        if kernel.noise_variance == 0.0 {
            let mut locations = std::collections::BTreeSet::new();
            for s in samples {
                ensure!(
                    locations.insert(
                        s.point
                            .iter()
                            .map(|&x| if x == 0.0 { 0 } else { x.to_bits() })
                            .collect::<Vec<_>>()
                    ),
                    "duplicate noiseless training points"
                );
            }
        }
        let n = samples.len();
        ensure!(
            n.saturating_mul(n).saturating_mul(16) <= 512 * 1024 * 1024,
            "dense GP covariance and its factor exceed the 512 MiB workspace limit"
        );
        let k = DMatrix::from_fn(n, n, |i, j| {
            // Cholesky reads only the lower triangle. Every supported covariance is symmetric.
            if i < j {
                return 0.;
            }
            kernel.signal_variance
                * shape.eval(&samples[i].point, &samples[j].point, &kernel.length_scales)
                + if i == j { kernel.noise_variance } else { 0.0 }
        });
        ensure!(k.iter().all(|v| v.is_finite()), "nonfinite covariance");
        // Scale regularization to the largest prior diagonal. Try the original system first.
        let magnitude = k.diagonal().amax();
        ensure!(
            magnitude > 0.0,
            "zero prior covariance; choose a different kernel or positive noise"
        );
        let mut jitter = 0.0;
        let mut matrix = k;
        loop {
            if let Some(factor) = matrix.clone().cholesky() {
                let pivots = factor.l_dirty().diagonal();
                let ratio = pivots.min() / pivots.max();
                if ratio > f64::EPSILON.sqrt() || jitter >= 1e-8 * magnitude {
                    return Self::from_factor(
                        samples.to_owned(),
                        kernel,
                        shape,
                        trend,
                        factor,
                        jitter,
                    );
                }
            }
            let next = if jitter == 0.0 {
                32.0 * f64::EPSILON * magnitude
            } else {
                jitter * 10.0
            };
            ensure!(
                next > jitter && next <= 1e-6 * magnitude,
                "covariance remains singular after bounded jitter"
            );
            for i in 0..n {
                matrix[(i, i)] += next - jitter;
            }
            jitter = next;
        }
    }
    fn check_sample(s: &Sample, k: &Kernel) -> Result<()> {
        ensure!(
            s.point.len() == k.length_scales.len()
                && s.value.is_finite()
                && s.point.iter().all(|v| v.is_finite()),
            "invalid training row or dimension"
        );
        Ok(())
    }
    fn from_factor(
        samples: Vec<Sample>,
        kernel: Kernel,
        shape: Covariance,
        trend: Trend,
        factor: Cholesky<f64, Dyn>,
        jitter: f64,
    ) -> Result<Self> {
        let y = DVector::from_iterator(samples.len(), samples.iter().map(|s| s.value));
        let (residual, regression) = if let Some(mu) = kernel.mean {
            (y.add_scalar(-mu), None)
        } else {
            let rows: Vec<_> = samples.iter().map(|s| trend.basis(&s.point)).collect();
            ensure!(
                rows.len() >= rows[0].len(),
                "insufficient samples for trend"
            );
            let h = DMatrix::from_fn(rows.len(), rows[0].len(), |i, j| rows[i][j]);
            let weights = factor.solve(&h);
            let information = (h.transpose() * &weights)
                .cholesky()
                .context("rank deficient mean basis")?;
            let beta = information.solve(&(weights.transpose() * &y));
            (
                y - h * &beta,
                Some(Regression {
                    weights,
                    information,
                    beta,
                }),
            )
        };
        let alpha = factor.solve(&residual);
        let nll = 0.5 * residual.dot(&alpha)
            + factor
                .l_dirty()
                .diagonal()
                .iter()
                .map(|v| v.ln())
                .sum::<f64>();
        ensure!(
            nll.is_finite() && alpha.iter().all(|v| v.is_finite()),
            "ill-conditioned GP fit"
        );
        Ok(Self {
            kernel,
            shape,
            trend,
            samples,
            pivot_ratio: factor.l_dirty().diagonal().min() / factor.l_dirty().diagonal().max(),
            jitter,
            factor,
            alpha,
            regression,
            nll,
        })
    }
    /// Profile negative log likelihood, excluding the constant n/2 log(2π).
    pub fn negative_log_likelihood(&self) -> f64 {
        self.nll
    }
    pub fn intercept(&self) -> f64 {
        self.regression
            .as_ref()
            .map_or_else(|| self.kernel.mean.unwrap(), |r| r.beta[0])
    }
    fn cov(&self, a: &[f64], b: &[f64]) -> f64 {
        self.kernel.signal_variance * self.shape.eval(a, b, &self.kernel.length_scales)
    }
    fn cross(&self, x: &[f64]) -> Result<DVector<f64>> {
        ensure!(
            x.len() == self.kernel.length_scales.len() && x.iter().all(|v| v.is_finite()),
            "invalid query or dimension"
        );
        Ok(DVector::from_iterator(
            self.samples.len(),
            self.samples.iter().map(|s| self.cov(x, &s.point)),
        ))
    }
    /// Extend the existing covariance factor at fixed hyperparameters and refit the mean.
    pub fn appended(&self, s: Sample) -> Result<Self> {
        Self::check_sample(&s, &self.kernel)?;
        ensure!(
            self.kernel.noise_variance > 0.0 || self.samples.iter().all(|r| r.point != s.point),
            "duplicate noiseless training points"
        );
        let n = self.samples.len();
        ensure!(
            (n + 1).saturating_pow(2).saturating_mul(16) <= 512 * 1024 * 1024,
            "dense GP update exceeds workspace budget"
        );
        let k = self.cross(&s.point)?;
        let diag = self.cov(&s.point, &s.point) + self.kernel.noise_variance + self.jitter;
        let schur = diag - k.dot(&self.factor.solve(&k));
        if !schur.is_finite() || schur <= diag.abs() * f64::EPSILON * n as f64 * 32. {
            // Raising diagonal jitter changes every pivot. Refit instead of reusing a stale factor.
            let mut rows = self.samples.clone();
            rows.push(s);
            return Self::fit_with(&rows, self.kernel.clone(), self.shape.clone(), self.trend);
        }
        let column = k.insert_row(n, diag);
        let factor = self.factor.insert_column(n, column);
        let mut samples = self.samples.clone();
        samples.push(s);
        Self::from_factor(
            samples,
            self.kernel.clone(),
            self.shape.clone(),
            self.trend,
            factor,
            self.jitter,
        )
    }
    /// Latent predictive variance includes uncertainty in the GLS trend.
    pub fn predict(&self, x: &[f64]) -> Result<Prediction> {
        let mut k = self.cross(x)?;
        self.posterior(x, &mut k)
    }

    /// Ordered, bounded-workspace predictions with one covariance vector per batch.
    pub fn predict_batch(&self, queries: &[Vec<f64>]) -> Result<Vec<Prediction>> {
        let mut k = DVector::zeros(self.samples.len());
        queries
            .iter()
            .map(|x| {
                ensure!(
                    x.len() == self.kernel.length_scales.len() && x.iter().all(|v| v.is_finite()),
                    "invalid query or dimension"
                );
                for (entry, sample) in k.iter_mut().zip(&self.samples) {
                    *entry = self.cov(x, &sample.point);
                }
                self.posterior(x, &mut k)
            })
            .collect()
    }

    fn posterior(&self, x: &[f64], k: &mut DVector<f64>) -> Result<Prediction> {
        let prior = self.cov(x, x);
        let (mu, trend) = if let Some(r) = &self.regression {
            let h = DVector::from_vec(self.trend.basis(x));
            let delta = &h - r.weights.tr_mul(k);
            (h.dot(&r.beta), delta.dot(&r.information.solve(&delta)))
        } else {
            (self.kernel.mean.unwrap(), 0.0)
        };
        let mean = mu + k.dot(&self.alpha);
        // kᵀ K⁻¹ k = ||L⁻¹ k||². Avoid the second triangular solve and reuse the buffer.
        ensure!(
            self.factor.l_dirty().solve_lower_triangular_mut(k),
            "singular prediction factor"
        );
        let explained = k.norm_squared();
        let variance = prior - explained + trend;
        let tolerance =
            64.0 * self.samples.len() as f64 * f64::EPSILON * prior.max(explained.abs());
        ensure!(
            variance.is_finite() && variance >= -tolerance && mean.is_finite(),
            "ill-conditioned posterior"
        );
        Ok(Prediction {
            mean,
            std_dev: variance.max(0.0).sqrt(),
        })
    }
}
pub mod expression;
pub mod fidelity;
pub mod hierarchy;
pub mod normalized;
