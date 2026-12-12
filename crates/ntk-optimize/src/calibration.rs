//! Box-constrained least squares in normalized coordinates. Jacobian rank is data-only.
use anyhow::{ensure, Context, Result};
use nalgebra::{DMatrix, DVector};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha12Rng;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    pub bounds: [f64; 2],
    pub initial: f64,
    /// Mean and standard deviation of an independent Gaussian regularizer.
    pub prior: Option<[f64; 2]>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    GaussNewton,
    LevenbergMarquardt,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Sampling {
    pub burn_in: usize,
    pub draws: usize,
    pub seed: u64,
    pub step: f64,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub method: Method,
    pub max_iterations: usize,
    pub tolerance: f64,
    pub max_evaluations: usize,
    pub posterior: Option<Sampling>,
}

#[derive(Serialize)]
pub struct Diagnostics {
    pub rank: usize,
    pub singular_values: Vec<f64>,
    pub condition_number: Option<f64>,
    pub correlation: Option<Vec<Vec<f64>>>,
    pub linearized_95: Option<Vec<[f64; 2]>>,
    pub active_bounds: Vec<bool>,
}

#[derive(Serialize)]
pub struct Posterior {
    pub draws: Vec<Vec<f64>>,
    pub central_95: Vec<[f64; 2]>,
    pub acceptance: f64,
}

#[derive(Serialize)]
pub struct Report {
    pub estimates: Vec<f64>,
    pub evaluations: usize,
    pub objective_history: Vec<f64>,
    pub stop: &'static str,
    pub diagnostics: Diagnostics,
    pub posterior: Option<Posterior>,
}

fn physical(params: &[Parameter], x: &DVector<f64>) -> Vec<f64> {
    params
        .iter()
        .zip(x)
        .map(|(p, &z)| {
            let [a, b] = p.bounds;
            ((b - a).mul_add(z, a)).clamp(a, b)
        })
        .collect()
}

fn diagnose(j: DMatrix<f64>, params: &[Parameter], x: &DVector<f64>) -> Result<Diagnostics> {
    let d = params.len();
    let svd = j.svd(false, true);
    let s = svd.singular_values.as_slice();
    let rank = svd.rank(s[0] * 1e-10);
    let active_bounds = x
        .iter()
        .map(|z| *z <= 1e-10 || *z >= 1. - 1e-10)
        .collect::<Vec<_>>();
    let mut report = Diagnostics {
        rank,
        singular_values: s.to_vec(),
        condition_number: None,
        correlation: None,
        linearized_95: None,
        active_bounds,
    };
    if rank < d {
        return Ok(report);
    }
    report.condition_number = Some(s[0] / s[d - 1]);
    let vt = svd.v_t.context("missing singular vectors")?;
    let inverse = DMatrix::from_fn(d, d, |i, j| vt[(i, j)] / s[i]);
    let cov = inverse.transpose() * inverse;
    let sd = cov.diagonal().map(f64::sqrt);
    ensure!(
        sd.iter().all(|v| v.is_finite() && *v > 0.),
        "unresolved covariance"
    );
    report.correlation = Some(
        (0..d)
            .map(|i| {
                (0..d)
                    .map(|k| (cov[(i, k)] / sd[i] / sd[k]).clamp(-1., 1.))
                    .collect()
            })
            .collect(),
    );
    if !report.active_bounds.contains(&true) && params.iter().all(|p| p.prior.is_none()) {
        let mut intervals = vec![];
        for ((p, z), sigma) in params.iter().zip(physical(params, x)).zip(sd.iter()) {
            let width = 1.959963984540054 * sigma * (p.bounds[1] - p.bounds[0]);
            ensure!((z.abs() + width).is_finite(), "interval overflow");
            intervals.push([z - width, z + width]);
        }
        report.linearized_95 = Some(intervals);
    }
    Ok(report)
}

fn sample(
    params: &[Parameter],
    start: &DVector<f64>,
    initial_loss: f64,
    settings: &Sampling,
    mut loss: impl FnMut(&DVector<f64>) -> Result<f64>,
) -> Result<Posterior> {
    let mut rng = ChaCha12Rng::seed_from_u64(settings.seed);
    let mut draws = Vec::with_capacity(settings.draws);
    let mut accepted = 0;
    let mut x = start.clone();
    let mut current = initial_loss;
    for i in 0..settings.burn_in + settings.draws {
        let candidate = x.map(|v| v + rng.gen_range(-settings.step..=settings.step));
        if candidate.iter().all(|v| (0. ..=1.).contains(v)) {
            let proposed = loss(&candidate)?;
            if rng.gen::<f64>().ln() < (current - proposed) * 0.5 {
                accepted += 1;
                x = candidate;
                current = proposed;
            }
        }
        if i >= settings.burn_in {
            draws.push(physical(params, &x));
        }
    }
    let central_95 = (0..params.len())
        .map(|i| {
            let mut column = draws.iter().map(|p| p[i]).collect::<Vec<_>>();
            column.sort_by(f64::total_cmp);
            let k = column.len() / 40;
            [column[k], column[column.len() - 1 - k]]
        })
        .collect();
    Ok(Posterior {
        draws,
        central_95,
        acceptance: accepted as f64 / (settings.burn_in + settings.draws) as f64,
    })
}

/// The callback returns signed data residuals divided by known measurement standard deviations.
pub fn calibrate(
    params: &[Parameter],
    settings: &Settings,
    mut residuals: impl FnMut(&[f64]) -> Result<Vec<f64>>,
) -> Result<Report> {
    let d = params.len();
    ensure!(
        (1..=64).contains(&d)
            && params.iter().all(|p| {
                let [a, b] = p.bounds;
                a < b
                    && (b - a).is_finite()
                    && p.initial >= a
                    && p.initial <= b
                    && p.prior
                        .is_none_or(|[m, s]| m.is_finite() && s > 0. && s.is_finite())
            }),
        "invalid calibration parameters"
    );
    let reserve = if let Some(s) = &settings.posterior {
        ensure!(
            (40..=100_000).contains(&s.draws)
                && s.burn_in <= 100_000
                && s.step > 0.
                && s.step <= 1.,
            "invalid posterior settings"
        );
        s.draws + s.burn_in
    } else {
        0
    };
    ensure!(
        settings.max_iterations > 0
            && settings.tolerance > 0.
            && settings.tolerance < 1.
            && (1 + 2 * d + reserve..=1_000_000).contains(&settings.max_evaluations),
        "invalid settings or insufficient diagnostic and posterior budget"
    );
    let mut x = DVector::from_iterator(
        d,
        params
            .iter()
            .map(|p| (p.initial - p.bounds[0]) / (p.bounds[1] - p.bounds[0])),
    );
    let mut count = 0;
    let mut rows = None;
    let mut evaluate = |z: &DVector<f64>| -> Result<DVector<f64>> {
        let p = physical(params, z);
        let mut r = residuals(&p)?;
        ensure!(
            !r.is_empty() && *rows.get_or_insert(r.len()) == r.len(),
            "missing or changing observation count"
        );
        for (spec, &v) in params.iter().zip(&p) {
            r.push(spec.prior.map_or(0., |[m, s]| (v - m) / s));
        }
        let vector = DVector::from_vec(r);
        ensure!(
            vector.norm_squared().is_finite(),
            "nonfinite weighted residual"
        );
        Ok(vector)
    };
    let mut r = evaluate(&x)?;
    count += 1;
    let n = r.len() - d;
    let mut history = vec![r.norm_squared()];
    let mut lambda: f64 = match settings.method {
        Method::GaussNewton => 0.,
        Method::LevenbergMarquardt => 1e-3,
    };
    let limit = settings.max_evaluations - reserve;
    let (stop, jacobian) = loop {
        let mut j = DMatrix::zeros(r.len() + d, d);
        for col in 0..d {
            let mut left = x.clone();
            let mut right = x.clone();
            left[col] = (x[col] - 1e-5).max(0.);
            right[col] = (x[col] + 1e-5).min(1.);
            let physical_span = physical(params, &right)[col] - physical(params, &left)[col];
            ensure!(
                physical_span > 0.,
                "parameter perturbation below numerical resolution"
            );
            let slope = (evaluate(&right)? - evaluate(&left)?) / (right[col] - left[col]);
            count += 2;
            ensure!(slope.iter().all(|v| v.is_finite()), "nonfinite Jacobian");
            j.column_mut(col).rows_mut(0, r.len()).copy_from(&slope);
        }
        let data = j.rows(0, n).into_owned();
        let mut rhs = DVector::zeros(j.nrows());
        rhs.rows_mut(0, r.len()).copy_from(&(-&r));
        let gradient = -(j.transpose() * &rhs);
        let mut projected = 0_f64;
        for i in 0..d {
            if (x[i] == 0. && gradient[i] > 0.) || (x[i] == 1. && gradient[i] < 0.) {
                j.column_mut(i).fill(0.);
            } else {
                projected = projected.max(gradient[i].abs() / j.column(i).norm().max(1.));
            }
        }
        if projected <= settings.tolerance {
            break ("gradient_tolerance", data);
        }
        if history.len() > settings.max_iterations {
            break ("max_iterations", data);
        }
        let mut accepted = false;
        let mut short = false;
        for attempt in 0..16 {
            if count + 1 + 2 * d > limit {
                break;
            }
            for k in 0..d {
                j[(r.len() + k, k)] = lambda.sqrt() * j.column(k).rows(0, r.len()).norm().max(1.);
            }
            let svd = j.clone().svd(true, true);
            let scale = svd.singular_values[0];
            let delta = svd.solve(&rhs, scale * 1e-12).map_err(anyhow::Error::msg)?;
            ensure!(delta.iter().all(|v| v.is_finite()), "invalid update");
            let alpha = if lambda == 0. {
                0.5_f64.powi(attempt)
            } else {
                1.
            };
            let candidate = (&x + delta * alpha).map(|v| v.clamp(0., 1.));
            short = (&candidate - &x).amax() <= settings.tolerance;
            let residual = evaluate(&candidate)?;
            count += 1;
            let loss = residual.norm_squared();
            if loss < r.norm_squared() {
                history.push(loss);
                x = candidate;
                r = residual;
                lambda *= 0.3;
                accepted = true;
                break;
            }
            lambda *= 10.;
        }
        if !accepted {
            break (
                if count + 1 + 2 * d > limit {
                    "max_evaluations"
                } else if short {
                    "step_stagnation"
                } else {
                    "no_descent"
                },
                data,
            );
        }
    };
    let diagnostics = diagnose(jacobian, params, &x)?;
    let posterior = settings
        .posterior
        .as_ref()
        .map(|s| {
            sample(params, &x, r.norm_squared(), s, |z| {
                count += 1;
                Ok(evaluate(z)?.norm_squared())
            })
        })
        .transpose()?;
    Ok(Report {
        estimates: physical(params, &x),
        evaluations: count,
        objective_history: history,
        stop,
        diagnostics,
        posterior,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn settings(method: Method) -> Settings {
        Settings {
            method,
            tolerance: 1e-8,
            max_iterations: 50,
            max_evaluations: 400,
            posterior: None,
        }
    }
    #[test]
    fn bounded_and_singular() -> Result<()> {
        let p = Parameter {
            bounds: [0., 3.],
            initial: 0.1,
            prior: None,
        };
        for method in [Method::GaussNewton, Method::LevenbergMarquardt] {
            let fit = calibrate(&[p], &settings(method), |v| Ok(vec![v[0] - 5.]))?;
            assert_eq!(fit.estimates, [3.]);
            assert!(fit.diagnostics.linearized_95.is_none());
            let fit = calibrate(&[p, p], &settings(method), |v| {
                Ok(vec![v[0] + v[1] - 3.; 2])
            })?;
            assert_eq!(fit.diagnostics.rank, 1);
            assert!(fit.diagnostics.correlation.is_none());
            assert!((fit.estimates.iter().sum::<f64>() - 3.).abs() < 1e-8);
        }
        Ok(())
    }
    #[test]
    fn regularization_and_sampling() -> Result<()> {
        let param = Parameter {
            bounds: [-4., 4.],
            initial: -2.,
            prior: Some([0., 1.]),
        };
        let mut options = settings(Method::LevenbergMarquardt);
        options.posterior = Some(Sampling {
            draws: 5000,
            burn_in: 500,
            seed: 42,
            step: 0.25,
        });
        options.max_evaluations = 6000;
        let fit = calibrate(&[param], &options, |p| Ok(vec![p[0] - 2.]))?;
        assert!((fit.estimates[0] - 1.).abs() < 1e-7);
        let draws = fit.posterior.unwrap().draws;
        let mean = draws.iter().map(|v| v[0]).sum::<f64>() / draws.len() as f64;
        assert!((mean - 1.).abs() < 0.08 && fit.evaluations <= options.max_evaluations);
        Ok(())
    }
}
