//! Propagate independent input distributions and compare finite sets of loss samples.
use anyhow::{ensure, Result};
use nalgebra::{DMatrix, DVector};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Distribution {
    Uniform { lower: f64, upper: f64 },
    Normal { mean: f64, std_dev: f64 },
    Lognormal { log_mean: f64, log_std_dev: f64 },
    Triangular { lower: f64, mode: f64, upper: f64 },
    Exponential { rate: f64 },
}

fn normal_quantile(p: f64) -> f64 {
    // Bisect the smaller tail to avoid loss of significance close to one.
    let mut lo = 0.;
    let mut hi = 40.;
    for _ in 0..64 {
        let mid = (lo + hi) * 0.5;
        if 0.5 * libm::erfc(mid / std::f64::consts::SQRT_2) > p.min(1. - p) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    if p == 0.5 {
        0.
    } else if p < 0.5 {
        -hi
    } else {
        hi
    }
}

impl Distribution {
    pub fn transform(&self, p: f64) -> Result<f64> {
        ensure!((0. ..=1.).contains(&p), "invalid input probability");
        let p = p.clamp(f64::EPSILON / 2., 1. - f64::EPSILON / 2.);
        let value = match *self {
            Self::Uniform { lower, upper } if lower < upper => lower + p * (upper - lower),
            Self::Normal { mean, std_dev } if std_dev > 0. => mean + std_dev * normal_quantile(p),
            Self::Lognormal {
                log_mean,
                log_std_dev,
            } if log_std_dev > 0. => (log_mean + log_std_dev * normal_quantile(p)).exp(),
            Self::Exponential { rate } if rate > 0. => -(-p).ln_1p() / rate,
            Self::Triangular { lower, mode, upper }
                if lower <= mode && mode <= upper && lower < upper =>
            {
                let width = upper - lower;
                let frac = (mode - lower) / width;
                if p < frac {
                    lower + width * (frac * p).sqrt()
                } else {
                    upper - width * ((1. - frac) * (1. - p)).sqrt()
                }
            }
            _ => anyhow::bail!("invalid distribution parameters"),
        };
        ensure!(value.is_finite(), "distribution transform overflow");
        Ok(value)
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Objective {
    #[default]
    Mean,
    MeanVariance {
        penalty: f64,
    },
    WorstCase,
    Quantile,
    Cvar,
}

#[derive(Serialize)]
pub struct Risk {
    pub mean: f64,
    pub input_variance: f64,
    pub quantile: f64,
    pub cvar: f64,
    pub worst_case: f64,
    pub violation_probability: Option<f64>,
    pub loss: f64,
}

pub(crate) fn quantile(sorted: &[f64], p: f64) -> f64 {
    let t = (sorted.len() - 1) as f64 * p;
    let a = sorted[t.floor() as usize];
    let b = sorted[t.ceil() as usize];
    a * (1. - t.fract()) + b * t.fract()
}

pub fn summarize(
    values: &[f64],
    probability: f64,
    upper: Option<f64>,
    objective: Objective,
) -> Result<Risk> {
    ensure!(
        !values.is_empty()
            && values.iter().all(|v| v.is_finite())
            && (0. ..1.).contains(&probability)
            && upper.is_none_or(f64::is_finite),
        "invalid risk inputs"
    );
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = values.len() as f64;
    let origin = sorted[sorted.len() / 2];
    let mean = origin + values.iter().map(|x| (x - origin) / n).sum::<f64>();
    let input_variance = values.iter().map(|x| (x - mean).powi(2) / n).sum::<f64>();
    let worst_case = sorted[sorted.len() - 1];
    let quantile = quantile(&sorted, probability);
    let mass = n * (1. - probability);
    let cvar = sorted
        .iter()
        .rev()
        .enumerate()
        .take(mass.ceil() as usize)
        .map(|(i, x)| x * ((mass - i as f64).min(1.) / mass))
        .sum::<f64>();
    let violation_probability = upper.map(|u| values.iter().filter(|&&y| y > u).count() as f64 / n);
    let loss = match objective {
        Objective::Mean => mean,
        Objective::MeanVariance { penalty } => {
            ensure!(penalty >= 0., "negative variance penalty");
            mean + penalty * input_variance
        }
        Objective::Quantile => quantile,
        Objective::WorstCase => worst_case,
        Objective::Cvar => cvar,
    };
    ensure!(
        [mean, input_variance, quantile, cvar, loss]
            .into_iter()
            .all(f64::is_finite),
        "risk statistic overflow"
    );
    Ok(Risk {
        mean,
        input_variance,
        quantile,
        cvar,
        worst_case,
        violation_probability,
        loss,
    })
}

#[derive(Serialize)]
pub struct Expansion {
    pub coefficients: Vec<f64>,
    pub mean: f64,
    pub variance: f64,
    pub fit_rmse: f64,
}

/// Total-degree two orthonormal Legendre regression in independent unit coordinates.
pub fn legendre(points: &[Vec<f64>], values: &[f64]) -> Result<Expansion> {
    let d = points.first().map_or(0, Vec::len);
    ensure!(
        (1..=8).contains(&d)
            && points.len() == values.len()
            && points
                .iter()
                .all(|x| x.len() == d && x.iter().all(|v| (0. ..=1.).contains(v)))
            && values.iter().all(|y| y.is_finite()),
        "invalid PCE inputs"
    );
    let terms = (d + 1) * (d + 2) / 2;
    ensure!(
        points.len() >= 2 * terms && points.len() <= 16384,
        "PCE requires twice the term count up to 16384 rows"
    );
    let mut matrix = DMatrix::zeros(points.len(), terms);
    for (r, row) in points.iter().enumerate() {
        matrix[(r, 0)] = 1.;
        let mut col = 1 + 2 * d;
        for (i, u) in row.iter().enumerate() {
            let x = 2. * u - 1.;
            matrix[(r, 1 + i)] = 3_f64.sqrt() * x;
            matrix[(r, 1 + d + i)] = 5_f64.sqrt() * (3. * x * x - 1.) / 2.;
            for v in &row[..i] {
                matrix[(r, col)] = 3. * x * (2. * v - 1.);
                col += 1;
            }
        }
    }
    let svd = matrix.clone().svd(true, true);
    let tol = svd.singular_values[0] * 1e-12;
    ensure!(
        svd.rank(tol) == terms,
        "rank-deficient polynomial chaos design"
    );
    let y = DVector::from_column_slice(values);
    let beta = svd.solve(&y, tol).map_err(anyhow::Error::msg)?;
    let fit_rmse = (&matrix * &beta - y).norm() / (points.len() as f64).sqrt();
    let variance = beta.iter().skip(1).map(|v| v * v).sum::<f64>();
    ensure!(
        variance.is_finite() && fit_rmse.is_finite() && beta[0].is_finite(),
        "PCE overflow"
    );
    Ok(Expansion {
        mean: beta[0],
        coefficients: beta.as_slice().to_vec(),
        variance,
        fit_rmse,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inverse_cdf_and_fractional_tail() -> Result<()> {
        let d = Distribution::Normal {
            mean: 0.,
            std_dev: 1.,
        };
        assert!((d.transform(0.975)? - 1.959963984540054).abs() < 1e-13);
        assert!(d.transform(0.)?.is_finite());
        let r = summarize(&[1., 2., 3., 7.], 0.625, Some(3.), Objective::Cvar)?;
        assert!((r.loss - 17. / 3.).abs() < 1e-14);
        assert_eq!(r.violation_probability, Some(0.25));
        assert_eq!(r.quantile, 2.875);
        Ok(())
    }
    #[test]
    fn legendre_represents_interactions() -> Result<()> {
        let x = ntk_sampling::design(ntk_sampling::Design::Sobol, &[[0., 1.]; 2], 64, None)?;
        let y = x.iter().map(|p| p[0] * p[1]).collect::<Vec<_>>();
        let r = legendre(&x, &y)?;
        assert!(
            (r.mean - 0.25).abs() < 1e-12
                && (r.variance - 7. / 144.).abs() < 1e-12
                && r.fit_rmse < 1e-12
        );
        assert!(legendre(&vec![vec![0.5; 2]; 64], &y).is_err());
        Ok(())
    }
}
