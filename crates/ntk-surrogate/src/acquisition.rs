//! Rank a finite pool without invoking a solver. Independent scalar constraints model feasibility.
use crate::{
    bayes::improvement,
    hierarchy::{Hierarchy, Options},
    normalized::Fitted,
    Covariance, Sample, Trend,
};
use anyhow::{ensure, Context, Result};
use ntk_optimize::Goal;
use ntk_sampling::{design, Design};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Acquisition {
    #[default]
    ExpectedImprovement,
    ProbabilityOfImprovement,
    UpperConfidenceBound,
    LowerConfidenceBound,
    MaxVariance,
    SpaceFilling,
    Curvature,
    LocalError,
    /// Weights for standard deviation, curvature, local cross-validation error and EI.
    Hybrid {
        weights: [f64; 4],
        alpha: f64,
        epsilon: f64,
    },
}
impl Acquisition {
    pub fn validate(self) -> Result<()> {
        if let Self::Hybrid {
            weights,
            alpha,
            epsilon,
        } = self
        {
            ensure!(weights.iter().all(|w| w.is_finite() && *w >= 0.)
                && weights.iter().sum::<f64>().is_finite() && weights.iter().any(|w| *w > 0.)
                && alpha.is_finite() && alpha >= 0. && epsilon.is_finite() && epsilon > 0.,
                "hybrid requires nonnegative weights with positive sum, nonnegative alpha and positive epsilon");
        }
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub point: Vec<f64>,
    pub cost: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constraint {
    pub samples: Vec<Sample>,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub samples: Vec<Sample>,
    pub bounds: Vec<[f64; 2]>,
    #[serde(default)]
    pub candidates: Vec<Candidate>,
    pub design: Option<Design>,
    pub candidate_count: Option<usize>,
    pub seed: Option<u64>,
    #[serde(default)]
    pub constraints: Vec<Constraint>,
    #[serde(default)]
    pub acquisition: Acquisition,
    #[serde(default)]
    pub goal: Goal,
    pub beta: Option<f64>,
    pub batch: Option<usize>,
    pub min_distance: Option<f64>,
    pub trust_box: Option<Vec<[f64; 2]>>,
    pub options: Option<Options>,
}
#[derive(Clone, Serialize)]
pub struct Proposal {
    pub point: Vec<f64>,
    pub mean: f64,
    pub std_dev: f64,
    pub feasibility: f64,
    pub cost: f64,
    pub utility_per_cost: f64,
}
fn inside(point: &[f64], bounds: &[[f64; 2]]) -> bool {
    point.len() == bounds.len()
        && point
            .iter()
            .zip(bounds)
            .all(|(x, [lo, hi])| x >= lo && x <= hi)
}
fn probability(z: f64) -> f64 {
    0.5 * libm::erfc(-z / std::f64::consts::SQRT_2)
}
fn within(value: f64, lower: Option<f64>, upper: Option<f64>) -> bool {
    lower.is_none_or(|x| value >= x) && upper.is_none_or(|x| value <= x)
}
fn curvature(gp: &Hierarchy, point: &[f64], bounds: &[[f64; 2]]) -> Result<f64> {
    let mut x = point.to_vec();
    let mut total = 0.;
    for (i, &[lo, hi]) in bounds.iter().enumerate() {
        let h = 0.01 * (hi - lo);
        ensure!(
            h > 0. && lo + h > lo && hi - h < hi,
            "coordinate range too narrow for curvature"
        );
        let center = point[i].clamp(lo + h, hi - h);
        let mut sample = |v| -> Result<_> {
            x[i] = v;
            Ok(gp.predict(&x)?.mean)
        };
        let a = sample((center - h).max(lo))?;
        let b = sample(center)?;
        let c = sample((center + h).min(hi))?;
        x[i] = point[i];
        total += ((a - b) + (c - b)).abs() / 0.01_f64.powi(2);
    }
    ensure!(total.is_finite(), "curvature overflow");
    Ok(total)
}

fn normalize_hybrid(scored: &mut [(Proposal, f64)], terms: &[[f64; 4]], weights: [f64; 4]) {
    let maxima: [f64; 4] = std::array::from_fn(|i| terms.iter().map(|t| t[i]).fold(0., f64::max));
    let sum = weights.iter().sum::<f64>();
    for ((_, utility), t) in scored.iter_mut().zip(terms) {
        *utility = (0..4)
            .filter(|&i| maxima[i] > 0.)
            .map(|i| (weights[i] / sum) * (t[i] / maxima[i]))
            .sum();
    }
}
impl Request {
    pub fn recommend(&self, check: impl Fn() -> Result<()>) -> Result<Vec<Proposal>> {
        self.rank(None, check)
    }

    /// Reuse a model fitted to this request's samples and hierarchy options.
    pub fn rank(
        &self,
        fitted: Option<&Hierarchy>,
        check: impl Fn() -> Result<()>,
    ) -> Result<Vec<Proposal>> {
        self.acquisition.validate()?;
        ensure!(
            !self.bounds.is_empty()
                && self
                    .bounds
                    .iter()
                    .all(|[l, h]| l < h && (h - l).is_finite()),
            "invalid design bounds"
        );
        ensure!(
            self.samples.iter().all(|s| inside(&s.point, &self.bounds)),
            "training point outside design bounds"
        );
        let (batch, beta, separation) = (
            self.batch.unwrap_or(1),
            self.beta.unwrap_or(2.),
            self.min_distance.unwrap_or(0.),
        );
        ensure!(
            (1..=1024).contains(&batch)
                && beta.is_finite()
                && beta >= 0.
                && separation.is_finite()
                && separation >= 0.,
            "invalid acquisition settings"
        );
        let trust = self.trust_box.as_deref().unwrap_or(&self.bounds);
        ensure!(
            trust.len() == self.bounds.len()
                && trust
                    .iter()
                    .zip(&self.bounds)
                    .all(|([a, b], [lo, hi])| a < b && a >= lo && b <= hi),
            "invalid trust box"
        );
        let generated;
        let pool = if self.candidates.is_empty() {
            let count = self
                .candidate_count
                .context("candidate_count required for generated designs")?;
            ensure!((1..=1_000_000).contains(&count), "invalid candidate_count");
            generated = design(
                self.design.unwrap_or(Design::Sobol),
                trust,
                count,
                self.seed,
            )?
            .into_iter()
            .map(|point| Candidate { point, cost: 1. })
            .collect::<Vec<_>>();
            &generated
        } else {
            ensure!(
                self.design.is_none() && self.candidate_count.is_none(),
                "choose explicit candidates or a generated design"
            );
            &self.candidates
        };
        let default = Options {
            methods: vec![crate::hierarchy::Method::Global],
            ..Default::default()
        };
        let options = self.options.as_ref().unwrap_or(&default);
        let owned;
        let objective = match fitted {
            Some(model) => model,
            None => {
                owned = Hierarchy::fit(&self.samples, &[], options, &check)?;
                &owned
            }
        };
        let residuals = if matches!(self.acquisition, Acquisition::LocalError)
            || matches!(self.acquisition,Acquisition::Hybrid {weights,..} if weights[2] > 0.)
        {
            let predictions = objective.validation_predictions(&self.samples, &[], options)?;
            predictions
                .into_iter()
                .zip(&self.samples)
                .map(|(p, s)| (s.value - p).abs())
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let mut models = Vec::new();
        for c in &self.constraints {
            check()?;
            ensure!(
                (c.lower.is_some() || c.upper.is_some())
                    && c.lower.is_none_or(f64::is_finite)
                    && c.upper.is_none_or(f64::is_finite)
                    && c.lower.unwrap_or(f64::NEG_INFINITY) <= c.upper.unwrap_or(f64::INFINITY)
                    && c.samples.iter().all(|s| inside(&s.point, &self.bounds)),
                "invalid constraint observations or limits"
            );
            models.push(Fitted::fit(
                &c.samples,
                &Covariance::Matern52,
                Trend::Constant,
                true,
                0.4,
            )?);
        }
        let sign = match self.acquisition {
            Acquisition::UpperConfidenceBound => 1.,
            Acquisition::LowerConfidenceBound => -1.,
            _ if matches!(self.goal, Goal::Maximize) => 1.,
            _ => -1.,
        };
        let incumbent = self
            .samples
            .iter()
            .filter(|row| {
                self.constraints.iter().all(|c| {
                    c.samples
                        .iter()
                        .any(|v| v.point == row.point && within(v.value, c.lower, c.upper))
                })
            })
            .map(|r| sign * r.value)
            .reduce(f64::max);
        let distance = |x: &[f64], y: &[f64]| {
            x.iter()
                .zip(y)
                .zip(&self.bounds)
                .map(|((a, b), [lo, hi])| ((a - b) / (hi - lo)).powi(2))
                .sum::<f64>()
                .sqrt()
        };
        let mut scored = Vec::new();
        let mut terms = Vec::new();
        let mut seen = BTreeSet::new();
        for c in pool {
            check()?;
            ensure!(
                inside(&c.point, &self.bounds) && c.cost.is_finite() && c.cost > 0.,
                "invalid candidate or cost"
            );
            let key: Vec<_> = c
                .point
                .iter()
                .map(|v| if *v == 0. { 0 } else { v.to_bits() })
                .collect();
            ensure!(seen.insert(key), "duplicate candidate");
            if !inside(&c.point, trust) {
                continue;
            }
            let (nearest_id, nearest) = self
                .samples
                .iter()
                .map(|s| distance(&s.point, &c.point))
                .enumerate()
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .context("empty training set")?;
            if nearest == 0. || nearest < separation {
                continue;
            }
            let p = objective.predict(&c.point)?;
            let mut feasibility = 1.;
            for (gp, limit) in models.iter().zip(&self.constraints) {
                let v = gp.predict(&c.point)?;
                feasibility *= if v.std_dev == 0. {
                    f64::from(within(v.mean, limit.lower, limit.upper))
                } else {
                    let lo = limit
                        .lower
                        .map_or(0., |l| probability((l - v.mean) / v.std_dev));
                    let hi = limit
                        .upper
                        .map_or(1., |h| probability((h - v.mean) / v.std_dev));
                    (hi - lo).clamp(0., 1.)
                };
            }
            let utility = match (incumbent, self.acquisition) {
                (_, Acquisition::LocalError) => residuals[nearest_id],
                (_, Acquisition::Curvature) => curvature(objective, &c.point, &self.bounds)?,
                (_, Acquisition::Hybrid { weights, .. }) => {
                    let bend = if weights[1] > 0. {
                        curvature(objective, &c.point, &self.bounds)?
                    } else {
                        0.
                    };
                    let error = residuals.get(nearest_id).copied().unwrap_or(0.);
                    let ei =
                        incumbent.map_or(0., |best| improvement(sign * p.mean, p.std_dev, best));
                    ensure!(
                        ei.is_finite() && error.is_finite(),
                        "non-finite hybrid component"
                    );
                    terms.push([p.std_dev, bend, error, ei]);
                    0.
                }
                (_, Acquisition::SpaceFilling) => nearest,
                (_, Acquisition::MaxVariance) => p.std_dev.powi(2),
                (None, _) => 1.,
                (Some(best), Acquisition::ExpectedImprovement) => {
                    improvement(sign * p.mean, p.std_dev, best)
                }
                (Some(best), Acquisition::ProbabilityOfImprovement) => {
                    if p.std_dev == 0. {
                        f64::from(sign * p.mean > best)
                    } else {
                        probability((sign * p.mean - best) / p.std_dev)
                    }
                }
                (Some(_), _) => sign * p.mean + beta * p.std_dev,
            };
            ensure!(utility.is_finite(), "acquisition exceeds numeric range");
            scored.push((
                Proposal {
                    point: c.point.clone(),
                    mean: p.mean,
                    std_dev: p.std_dev,
                    feasibility,
                    cost: c.cost,
                    utility_per_cost: 0.,
                },
                utility,
            ));
        }
        if let Acquisition::Hybrid { weights, .. } = self.acquisition {
            normalize_hybrid(&mut scored, &terms, weights);
            if scored.iter().all(|(_, value)| *value == 0.) {
                for (p, utility) in &mut scored {
                    *utility = self
                        .samples
                        .iter()
                        .map(|s| distance(&s.point, &p.point))
                        .fold(f64::INFINITY, f64::min);
                }
            }
        }
        // Confidence bounds are signed. Shift by a common pool lower bound before dividing by cost.
        let floor = if matches!(
            self.acquisition,
            Acquisition::LowerConfidenceBound | Acquisition::UpperConfidenceBound
        ) && incumbent.is_some()
        {
            scored
                .iter()
                .map(|(_, u)| *u)
                .reduce(f64::min)
                .unwrap_or(0.)
        } else {
            0.
        };
        let mut proposals = Vec::new();
        while !scored.is_empty() && proposals.len() < batch {
            check()?;
            for (p, utility) in &mut scored {
                if matches!(self.acquisition, Acquisition::SpaceFilling) {
                    if let Some(last) = proposals.last() {
                        let last: &Proposal = last;
                        *utility = utility.min(distance(&last.point, &p.point));
                    }
                }
                let denominator = match self.acquisition {
                    Acquisition::Hybrid { alpha, epsilon, .. } => (p.cost + epsilon).powf(alpha),
                    _ => p.cost,
                };
                ensure!(
                    denominator > 0. && denominator.is_finite(),
                    "cost outside numeric range"
                );
                p.utility_per_cost = (*utility - floor) * p.feasibility / denominator;
                ensure!(
                    p.utility_per_cost.is_finite(),
                    "nonfinite cost-adjusted acquisition"
                );
            }
            let best = scored
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| b.0.utility_per_cost.total_cmp(&a.0.utility_per_cost))
                .unwrap()
                .0;
            let (selected, _) = scored.remove(best);
            scored.retain(|(p, _)| distance(&selected.point, &p.point) >= separation);
            proposals.push(selected);
        }
        Ok(proposals)
    }
}
