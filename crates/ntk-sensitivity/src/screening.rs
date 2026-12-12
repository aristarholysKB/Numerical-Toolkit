//! Sensitivity diagnostics for independent factors.
use super::{check_box, check_budget, risk::quantile, Sobol};
use anyhow::{ensure, Result};
use rand::{rngs::StdRng, Rng, SeedableRng};
use serde::Serialize;

#[derive(Serialize)]
pub struct Interval {
    pub first_order: [f64; 2],
    pub total_order: [f64; 2],
    pub interaction: [f64; 2],
}

impl Sobol {
    /// Resample the same row indices in the A, B and every hybrid block.
    pub fn bootstrap(&self, y: &[f64], repeats: usize, seed: u64) -> Result<Vec<Interval>> {
        ensure!(
            (32..=4096).contains(&repeats)
                && self.n >= 8
                && y.len().saturating_mul(repeats) <= 50_000_000,
            "bootstrap requires 8+ base rows, 32..4096 replicates and at most 50 million responses"
        );
        self.analyze(y)?;
        let mut rng = StdRng::seed_from_u64(seed);
        let mut results = vec![[Vec::new(), Vec::new(), Vec::new()]; self.dim];
        let mut response = Vec::with_capacity(y.len());
        let mut ids = vec![0; self.n];
        for _ in 0..repeats {
            for id in &mut ids {
                *id = rng.gen_range(0..self.n);
            }
            response.clear();
            for block in y.chunks_exact(self.n) {
                response.extend(ids.iter().map(|&i| block[i]));
            }
            for (bins, index) in results.iter_mut().zip(self.analyze(&response)?) {
                bins[0].push(index.first_order);
                bins[1].push(index.total_order);
                bins[2].push(index.total_order - index.first_order);
            }
        }
        let ci = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            [quantile(&v, 0.025), quantile(&v, 0.975)]
        };
        Ok(results
            .into_iter()
            .map(|[a, b, c]| Interval {
                first_order: ci(a),
                total_order: ci(b),
                interaction: ci(c),
            })
            .collect())
    }
}

pub struct Local {
    points: Vec<Vec<f64>>,
}

#[derive(Serialize)]
pub struct Gradient {
    pub derivative: f64,
    pub normalized: Option<f64>,
}

impl Local {
    pub fn new(bounds: &[[f64; 2]], center: &[f64], step: f64, budget: usize) -> Result<Self> {
        check_box(bounds)?;
        ensure!(
            bounds.len() == center.len() && step > 0. && step <= 0.5,
            "invalid local sensitivity settings"
        );
        check_budget(1, 1 + 2 * center.len(), budget)?;
        let mut points = vec![center.to_vec()];
        for (i, &[lo, hi]) in bounds.iter().enumerate() {
            let h = step * (hi - lo);
            let mut a = center.to_vec();
            let mut b = center.to_vec();
            a[i] -= h;
            b[i] += h;
            ensure!(
                a[i] >= lo && b[i] <= hi && a[i] < center[i] && b[i] > center[i],
                "local stencil outside domain or unresolved"
            );
            points.extend([a, b]);
        }
        Ok(Self { points })
    }
    pub fn points(&self) -> &[Vec<f64>] {
        &self.points
    }
    pub fn analyze(&self, y: &[f64]) -> Result<Vec<Gradient>> {
        ensure!(
            y.len() == self.points.len() && y.iter().all(|v| v.is_finite()),
            "invalid local responses"
        );
        y[1..]
            .chunks_exact(2)
            .enumerate()
            .map(|(i, pair)| {
                let derivative =
                    (pair[1] - pair[0]) / (self.points[2 * i + 2][i] - self.points[2 * i + 1][i]);
                let normalized = (y[0] != 0.).then(|| derivative * self.points[0][i] / y[0]);
                ensure!(
                    derivative.is_finite() && normalized.is_none_or(f64::is_finite),
                    "sensitivity overflow"
                );
                Ok(Gradient {
                    derivative,
                    normalized,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn product_has_interactions_and_unit_elasticity() -> Result<()> {
        let limits = [[0., 1.]; 2];
        let product = |rows: &[Vec<f64>]| rows.iter().map(|x| x[0] * x[1]).collect::<Vec<_>>();
        let local = Local::new(&limits, &[0.4, 0.6], 1e-4, 5)?;
        for g in local.analyze(&product(local.points()))? {
            assert!((g.normalized.unwrap() - 1.).abs() < 1e-10);
        }
        let plan = Sobol::new(&limits, 2048, 8192)?;
        let values = product(plan.points());
        let estimates = plan.analyze(&values)?;
        let intervals = plan.bootstrap(&values, 64, 42)?;
        for (index, ci) in estimates.into_iter().zip(intervals) {
            assert!((index.total_order - index.first_order - 1. / 7.).abs() < 0.005);
            assert!(ci.interaction[0] < 1. / 7. && ci.interaction[1] > 1. / 7.);
        }
        Ok(())
    }
}
