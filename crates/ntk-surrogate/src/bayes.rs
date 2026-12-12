//! Sequential expected improvement on a fixed, reproducible candidate set.
use super::{GaussianProcess, Kernel, Prediction, Sample};
use anyhow::{ensure, Result};
use ntk_optimize::Goal;
use ntk_sampling::{design, uniform, Design};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub initial: usize,
    pub evaluations: usize,
    pub candidates: usize,
    /// RBF range in normalized input coordinates.
    pub length_scale: f64,
    #[serde(default)]
    pub goal: Goal,
}
pub struct Candidates {
    unit: Vec<Vec<f64>>,
    points: Vec<Vec<f64>>,
}
impl Candidates {
    pub fn points(&self) -> &[Vec<f64>] {
        &self.points
    }
    pub fn new(bounds: &[[f64; 2]], o: &Options) -> Result<Self> {
        ensure!(
            2 <= o.initial && o.initial <= o.evaluations && o.evaluations <= o.candidates,
            "require 2 <= initial <= evaluations <= candidates"
        );
        ensure!(
            o.length_scale.is_finite() && o.length_scale > 0.0,
            "length_scale must be positive"
        );
        ensure!(
            !bounds.is_empty()
                && bounds
                    .iter()
                    .all(|[a, b]| a.is_finite() && b.is_finite() && a < b && (b - a).is_finite()),
            "invalid parameter bounds"
        );
        let unit = if bounds.len() == 1 {
            uniform([0.0, 1.0], o.candidates)?
                .into_iter()
                .map(|x| vec![x])
                .collect()
        } else {
            design(
                Design::Sobol,
                &vec![[0., 1.]; bounds.len()],
                o.candidates,
                None,
            )?
        };
        let points: Vec<Vec<_>> = unit
            .iter()
            .map(|p| {
                p.iter()
                    .zip(bounds)
                    .map(|(x, [a, b])| (a + x * (b - a)).clamp(*a, *b))
                    .collect()
            })
            .collect();
        let unique: std::collections::BTreeSet<Vec<u64>> = points
            .iter()
            .map(|p| {
                p.iter()
                    .map(|x| if *x == 0.0 { 0 } else { x.to_bits() })
                    .collect()
            })
            .collect();
        ensure!(
            unique.len() == points.len(),
            "candidate spacing below coordinate resolution"
        );
        Ok(Self { unit, points })
    }
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub best: Sample,
    pub evaluations: usize,
    pub candidates: usize,
    pub history: Vec<Sample>,
}
/// Expected gain on the signed (maximization) scale.
pub fn improvement(mu: f64, std: f64, best: f64) -> f64 {
    let gain = mu - best;
    if std == 0.0 {
        return gain.max(0.0);
    }
    let z = gain / std;
    (gain * (0.5 * libm::erfc(-z / std::f64::consts::SQRT_2))
        + std * (-0.5 * z * z).exp() / (2.0 * std::f64::consts::PI).sqrt())
    .max(0.0)
}
/// Expected reduction in the smallest absolute target residual, E[(d-|Y-target|)+].
pub fn target_improvement(mu: f64, std: f64, target: f64, d: f64) -> f64 {
    let centered = mu - target;
    (improvement(centered, std, -d) - 2. * improvement(centered, std, 0.)
        + improvement(centered, std, d))
    .clamp(0., d)
}
fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum()
}
/// With a cheap-model prior at every candidate the GP models high minus prior.
/// All reported objective values come from the high-fidelity callback.
pub fn search(
    grid: &Candidates,
    o: &Options,
    prior: Option<&[f64]>,
    mut eval: impl FnMut(&[f64]) -> Result<f64>,
    mut check: impl FnMut() -> Result<()>,
) -> Result<Report> {
    ensure!(
        grid.points.len() == o.candidates
            && o.initial >= 2
            && o.initial <= o.evaluations
            && o.evaluations <= o.candidates
            && o.length_scale.is_finite()
            && o.length_scale > 0.0,
        "invalid design or budget"
    );
    let n = grid.points.len();
    ensure!(
        prior.is_none_or(|v| v.len() == n && v.iter().all(|x| x.is_finite())),
        "invalid low-fidelity prior"
    );
    let baseline = |i: usize| prior.map_or(0., |p| p[i]);
    let sign = match o.goal {
        Goal::Minimize => -1.,
        Goal::Maximize => 1.,
    };
    let mut history: Vec<Sample> = Vec::new();
    let mut residuals: Vec<Sample> = Vec::new();
    let mut best = 0;
    let mut used = vec![false; n];
    let mut nearest = vec![f64::INFINITY; n];
    for step in 0..o.evaluations {
        check()?;
        let model = if step >= o.initial {
            let anchor = residuals
                .iter()
                .map(|s| s.value)
                .fold(f64::INFINITY, f64::min);
            let scale = residuals
                .iter()
                .map(|s| s.value - anchor)
                .fold(0., f64::max);
            ensure!(scale.is_finite(), "objective range exceeds numeric limits");
            // Constant residuals provide no scale. Use measured output spread, or one output unit.
            let scale = if scale > 0.0 {
                scale
            } else {
                let lo = history
                    .iter()
                    .map(|s| s.value)
                    .fold(f64::INFINITY, f64::min);
                let hi = history
                    .iter()
                    .map(|s| s.value)
                    .fold(f64::NEG_INFINITY, f64::max);
                if hi > lo {
                    hi - lo
                } else {
                    1.0
                }
            };
            let rows = residuals
                .iter()
                .map(|s| Sample {
                    point: s.point.clone(),
                    value: (s.value - anchor) / scale,
                })
                .collect::<Vec<_>>();
            let gp = GaussianProcess::fit(
                &rows,
                Kernel {
                    length_scales: vec![o.length_scale; grid.unit[0].len()],
                    signal_variance: 1.0,
                    noise_variance: 1e-10,
                    mean: None,
                },
            )?;
            Some((gp, anchor, scale))
        } else {
            None
        };
        let mut next = None;
        for i in 0..n {
            if used[i] {
                continue;
            }
            if i % 64 == 0 {
                check()?;
            }
            let score = if let Some((gp, anchor, scale)) = &model {
                let Prediction { mean, std_dev } = gp.predict(&grid.unit[i])?;
                improvement(
                    sign * (baseline(i) + anchor + scale * mean),
                    scale * std_dev,
                    sign * history[best].value,
                )
            } else if step == 0 {
                sign * baseline(i)
            } else {
                nearest[i]
            };
            ensure!(score.is_finite(), "nonfinite acquisition score");
            if next.is_none_or(|(_, v)| score > v) {
                next = Some((i, score));
            }
        }
        let i = next.expect("budget does not exceed number of candidates").0;
        let value = eval(&grid.points[i])?;
        ensure!(
            value.is_finite() && (value - baseline(i)).is_finite(),
            "nonfinite objective or discrepancy"
        );
        if history.is_empty() || sign * value > sign * history[best].value {
            best = step;
        }
        used[i] = true;
        for (j, p) in grid.unit.iter().enumerate() {
            nearest[j] = nearest[j].min(distance(p, &grid.unit[i]));
        }
        history.push(Sample {
            point: grid.points[i].clone(),
            value,
        });
        residuals.push(Sample {
            point: grid.unit[i].clone(),
            value: value - baseline(i),
        });
    }
    Ok(Report {
        best: history[best].clone(),
        evaluations: history.len(),
        candidates: n,
        history,
    })
}
