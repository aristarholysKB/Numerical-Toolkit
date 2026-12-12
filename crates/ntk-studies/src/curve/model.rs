use anyhow::{ensure, Result};
use ntk_interpolation::{Approximation, Fit, Interpolant, Method};
use ntk_surrogate::{
    expression::Expression,
    hierarchy::{Choice, FittedArchitecture, Hierarchy, Method as HMethod, Options},
    normalized::Fitted,
    Covariance, Sample, Trend,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Algorithm {
    #[default]
    Auto,
    Linear,
    Polynomial,
    Spline,
    Pchip,
    Rbf,
    Gp,
    Hgp,
    Ahgp,
}
pub const METHODS: [Algorithm; 8] = [
    Algorithm::Linear,
    Algorithm::Polynomial,
    Algorithm::Pchip,
    Algorithm::Spline,
    Algorithm::Rbf,
    Algorithm::Gp,
    Algorithm::Hgp,
    Algorithm::Ahgp,
];

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Formula {
    /// Each row is `[left,right,c0,c1,c2,c3]`. The local variable t ranges from 0 to 1.
    Piecewise {
        segments: Vec<[f64; 6]>,
    },
    Polynomial {
        domain: [f64; 2],
        coefficients: Vec<f64>,
    },
    Rbf {
        domain: [f64; 2],
        centers: Vec<f64>,
        coefficients: Vec<f64>,
        shape: f64,
    },
    Gaussian {
        posterior: Box<Expression>,
    },
}
impl Formula {
    pub fn evaluate(&self, x: f64) -> Result<f64> {
        ensure!(x.is_finite(), "nonfinite query");
        let value = match self {
            Self::Piecewise { segments } => {
                ensure!(!segments.is_empty(), "empty piecewise formula");
                let i = segments
                    .partition_point(|s| s[1] < x)
                    .min(segments.len() - 1);
                let [a, b, c0, c1, c2, c3] = segments[i];
                ensure!(a < b, "invalid interval");
                let t = (x - a) / (b - a);
                if t < 0. {
                    c1.mul_add(t, c0)
                } else if t > 1. {
                    (c1 + 2. * c2 + 3. * c3).mul_add(t - 1., c0 + c1 + c2 + c3)
                } else {
                    c3.mul_add(t, c2).mul_add(t, c1).mul_add(t, c0)
                }
            }
            Self::Polynomial {
                domain: [lo, hi],
                coefficients,
            } => {
                let t = 2. * ((x - lo) / (hi - lo)) - 1.;
                coefficients
                    .iter()
                    .rev()
                    .fold(0.0_f64, |acc, c| acc.mul_add(t, *c))
            }
            Self::Rbf {
                domain: [lo, hi],
                centers,
                coefficients,
                shape,
            } => {
                ensure!(
                    centers.len() == coefficients.len(),
                    "invalid RBF representation"
                );
                let t = 2. * ((x - lo) / (hi - lo)) - 1.;
                centers
                    .iter()
                    .zip(coefficients)
                    .map(|(c, a)| a * (-((t - c) * shape).powi(2)).exp())
                    .sum()
            }
            Self::Gaussian { posterior } => posterior.evaluate(&[x])?,
        };
        ensure!(value.is_finite(), "function value exceeds numeric range");
        Ok(value)
    }
}

pub(super) enum FitResult {
    Classic(Formula),
    Gp(Box<Fitted>),
    Hierarchy(Box<FittedArchitecture>),
}
impl FitResult {
    pub(super) fn predict(&self, x: f64) -> Result<(f64, Option<f64>)> {
        let p = match self {
            Self::Classic(f) => return Ok((f.evaluate(x)?, None)),
            Self::Gp(g) => g.predict(&[x])?,
            Self::Hierarchy(h) => h.predict(&[x])?,
        };
        Ok((p.mean, Some(p.std_dev)))
    }
    pub(super) fn corrections(&self) -> usize {
        match self {
            Self::Hierarchy(h) => h.selected.corrections,
            _ => 0,
        }
    }
    pub(super) fn into_formula(self) -> Formula {
        let posterior = match self {
            Self::Classic(f) => return f,
            Self::Gp(g) => g.expression(),
            Self::Hierarchy(h) => h.expression(),
        };
        Formula::Gaussian {
            posterior: Box::new(posterior),
        }
    }
}

pub(super) fn fit(nodes: &[[f64; 2]], method: Algorithm, cancel: &AtomicBool) -> Result<FitResult> {
    use Algorithm::*;
    ensure!(!cancel.load(Ordering::Relaxed), "fit cancelled");
    match method {
        Linear | Pchip | Spline => {
            let m = match method {
                Linear => Method::Linear,
                Pchip => Method::Pchip,
                _ => Method::NaturalCubic,
            };
            Ok(FitResult::Classic(Formula::Piecewise {
                segments: Interpolant::new(nodes, m)?.segments()?,
            }))
        }
        Polynomial | Rbf => {
            let shape = 1.5;
            let basis = if method == Polynomial {
                Fit::Polynomial {
                    degree: 2.min(nodes.len() - 1),
                }
            } else {
                Fit::GaussianRbf {
                    shape,
                    regularization: 1e-8,
                }
            };
            let model = Approximation::new(nodes, basis)?;
            let domain = [nodes[0][0], nodes[nodes.len() - 1][0]];
            let coefficients = model.coefficients().to_vec();
            Ok(FitResult::Classic(if method == Polynomial {
                Formula::Polynomial {
                    domain,
                    coefficients,
                }
            } else {
                Formula::Rbf {
                    domain,
                    centers: model.centers().to_vec(),
                    coefficients,
                    shape,
                }
            }))
        }
        Gp | Hgp | Ahgp => {
            let rows: Vec<_> = nodes
                .iter()
                .map(|&[x, value]| Sample {
                    point: vec![x],
                    value,
                })
                .collect();
            if method == Gp {
                return Ok(FitResult::Gp(Box::new(Fitted::fit(
                    &rows,
                    &Covariance::Rbf,
                    Trend::Constant,
                    true,
                    0.4,
                )?)));
            }
            let options = Options {
                methods: vec![HMethod::Global, HMethod::Cascade, HMethod::SmoothLocal],
                folds: 3,
                max_depth: 2,
                ..Default::default()
            };
            let model = if method == Hgp {
                Hierarchy::fixed(
                    &rows,
                    Choice {
                        method: HMethod::Multiscale,
                        corrections: 1,
                    },
                    &options,
                )?
            } else {
                Hierarchy::fit(&rows, &[], &options, || {
                    ensure!(!cancel.load(Ordering::Relaxed), "fit cancelled");
                    Ok(())
                })?
                .into_fitted()
            };
            Ok(FitResult::Hierarchy(Box::new(model)))
        }
        Auto => anyhow::bail!("auto requires validation before fitting"),
    }
}
