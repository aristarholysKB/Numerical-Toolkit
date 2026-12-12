//! Cross-validated autoregressive discrepancy models for an ordered sequence of fidelities.
use crate::{
    normalized::{Fitted, Scale},
    Covariance, Prediction, Sample, Trend,
};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    pub name: String,
    pub cost: f64,
    pub physics_id: Option<String>,
    pub samples: Vec<Sample>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub levels: Vec<Level>,
    pub queries: Vec<Vec<f64>>,
    pub min_correlation: Option<f64>,
}
#[derive(Serialize)]
pub struct Decision {
    pub name: String,
    pub observations: usize,
    pub shared_with_previous: usize,
    pub rho: f64,
    pub correlation: Option<f64>,
    pub independent_cv_rmse: Option<f64>,
    pub transfer_cv_rmse: Option<f64>,
    pub transfer: bool,
}
#[derive(Serialize)]
pub struct Estimate {
    pub point: Vec<f64>,
    pub prediction: Prediction,
    pub proposed_fidelity: String,
}
#[derive(Serialize)]
pub struct Recommendation {
    pub point: Vec<f64>,
    pub fidelity: String,
    pub variance_per_cost: f64,
}
#[derive(Serialize)]
pub struct Report {
    pub next: Option<Recommendation>,
    pub levels: Vec<Decision>,
    pub predictions: Vec<Estimate>,
}
struct Stage {
    rho: f64,
    delta: Fitted,
}
fn gp(rows: &[Sample]) -> Result<Fitted> {
    Fitted::fit(rows, &Covariance::Matern52, Trend::Constant, false, 0.4)
}
fn prediction(stages: &[Stage], x: &[f64]) -> Result<Prediction> {
    let mut p = Prediction {
        mean: 0.,
        std_dev: 0.,
    };
    for s in stages {
        let v = s.delta.predict(x)?;
        p.mean = s.rho.mul_add(p.mean, v.mean);
        p.std_dev = s.rho.abs().mul_add(p.std_dev, v.std_dev);
        ensure!(
            p.mean.is_finite() && p.std_dev.is_finite(),
            "fidelity prediction exceeds numeric range"
        );
    }
    Ok(p)
}
fn correction(rows: &[Sample], previous: &[f64]) -> Result<(Stage, f64)> {
    let low: Vec<_> = rows
        .iter()
        .zip(previous)
        .map(|(r, &y)| Sample {
            point: r.point.clone(),
            value: y,
        })
        .collect();
    let (a, b) = (Scale::fit(&low)?, Scale::fit(rows)?);
    let mut xx = 0.;
    let mut yy = 0.;
    let mut xy = 0.;
    for (&x, r) in previous.iter().zip(rows) {
        let u = a.response(x);
        let v = b.response(r.value);
        xx += u * u;
        yy += v * v;
        xy += u * v;
    }
    ensure!(xx > 0. && yy > 0., "degenerate cross-fidelity correlation");
    let rho = (xy / xx) * (b.response_scale / a.response_scale);
    let corr = (xy / (xx.sqrt() * yy.sqrt())).clamp(-1., 1.);
    ensure!(
        rho.is_finite() && corr.is_finite(),
        "cross-fidelity regression exceeds numeric range"
    );
    let residual: Vec<_> = rows
        .iter()
        .zip(previous)
        .map(|(s, &x)| Sample {
            point: s.point.clone(),
            value: (-rho).mul_add(x, s.value),
        })
        .collect();
    Ok((
        Stage {
            rho,
            delta: gp(&residual)?,
        },
        corr,
    ))
}
fn rmse(errors: &[f64]) -> Result<f64> {
    ensure!(
        errors.iter().all(|e| e.is_finite()),
        "nonfinite validation error"
    );
    let max = errors.iter().copied().map(f64::abs).fold(0., f64::max);
    Ok(if max == 0. {
        0.
    } else {
        max * (errors
            .iter()
            .map(|e| (e / max).powi(2) / errors.len() as f64)
            .sum::<f64>())
        .sqrt()
    })
}
impl Job {
    pub fn run(&self, check: impl Fn() -> Result<()>) -> Result<Report> {
        ensure!(
            self.levels.len() >= 2 && !self.queries.is_empty(),
            "need multiple fidelity levels and queries"
        );
        let identity = &self.levels[0].physics_id;
        ensure!(
            identity.as_ref().is_none_or(|id| !id.trim().is_empty())
                && self.levels.iter().all(|l| l.physics_id == *identity),
            "fidelity physics_id must agree at all levels"
        );
        let minimum = self.min_correlation.unwrap_or(0.25);
        ensure!(
            (0.0..=1.0).contains(&minimum),
            "invalid minimum absolute correlation"
        );
        let mut stages = Vec::new();
        let mut levels = Vec::new();
        let mut names = BTreeSet::new();
        for level in &self.levels {
            check()?;
            let rows = &level.samples;
            let unique: BTreeSet<Vec<u64>> = rows
                .iter()
                .map(|s| {
                    s.point
                        .iter()
                        .map(|x| if *x == 0. { 0 } else { x.to_bits() })
                        .collect()
                })
                .collect();
            ensure!(
                !level.name.trim().is_empty()
                    && names.insert(&level.name)
                    && level.cost.is_finite()
                    && level.cost > 0.
                    && rows.len() >= 3
                    && unique.len() == rows.len(),
                "invalid fidelity level, cost or duplicate observations"
            );
            let mut selected = Stage {
                rho: 0.,
                delta: gp(rows)?,
            };
            let mut decision = Decision {
                name: level.name.clone(),
                observations: rows.len(),
                shared_with_previous: if stages.is_empty() {
                    0
                } else {
                    let previous = &self.levels[stages.len() - 1].samples;
                    rows.iter()
                        .filter(|s| previous.iter().any(|r| r.point == s.point))
                        .count()
                },
                rho: 0.,
                correlation: None,
                independent_cv_rmse: None,
                transfer_cv_rmse: None,
                transfer: false,
            };
            if !stages.is_empty() {
                let lower = rows
                    .iter()
                    .map(|s| prediction(&stages, &s.point).map(|p| p.mean))
                    .collect::<Result<Vec<_>>>()?;
                let folds = rows.len().min(4);
                let mut errors = Vec::new();
                let mut transfer_errors = Vec::new();
                for i in 0..folds {
                    check()?;
                    let indices: Vec<_> = (0..rows.len()).filter(|j| j % folds != i).collect();
                    let train = indices.iter().map(|&j| rows[j].clone()).collect::<Vec<_>>();
                    let low = indices.iter().map(|&j| lower[j]).collect::<Vec<_>>();
                    let independent = gp(&train)?;
                    let candidate = correction(&train, &low).ok();
                    for j in (i..rows.len()).step_by(folds) {
                        let s = &rows[j];
                        errors.push(independent.predict(&s.point)?.mean - s.value);
                        if let Some((c, _)) = &candidate {
                            transfer_errors.push(
                                c.rho.mul_add(lower[j], c.delta.predict(&s.point)?.mean) - s.value,
                            );
                        }
                    }
                }
                let base_err = rmse(&errors)?;
                decision.independent_cv_rmse = Some(base_err);
                if transfer_errors.len() == rows.len() {
                    decision.transfer_cv_rmse = Some(rmse(&transfer_errors)?);
                }
                if let Ok((c, corr)) = correction(rows, &lower) {
                    decision.correlation = Some(corr);
                    if corr.abs() >= minimum
                        && decision
                            .transfer_cv_rmse
                            .is_some_and(|e| e < base_err * 0.99)
                    {
                        decision.rho = c.rho;
                        decision.transfer = true;
                        selected = c;
                    }
                }
            }
            stages.push(selected);
            levels.push(decision);
        }
        let mut next: Option<Recommendation> = None;
        let mut predictions = vec![];
        for x in &self.queries {
            check()?;
            let mut gain = 1.;
            let mut best = None;
            for (s, l) in stages.iter().zip(&self.levels).rev() {
                let scale = gain * s.delta.predict(x)?.std_dev;
                let score = scale * scale / l.cost;
                ensure!(score.is_finite(), "cost-adjusted variance exceeds range");
                if best.as_ref().is_none_or(|(v, _)| score > *v) {
                    best = Some((score, l.name.clone()));
                }
                if score > 0.
                    && next.as_ref().is_none_or(|n| score > n.variance_per_cost)
                    && !l.samples.iter().any(|r| r.point == *x)
                {
                    next = Some(Recommendation {
                        point: x.clone(),
                        fidelity: l.name.clone(),
                        variance_per_cost: score,
                    });
                }
                gain *= s.rho.abs();
            }
            predictions.push(Estimate {
                point: x.clone(),
                prediction: prediction(&stages, x)?,
                proposed_fidelity: best.unwrap().1,
            });
        }
        Ok(Report {
            next,
            levels,
            predictions,
        })
    }
}
