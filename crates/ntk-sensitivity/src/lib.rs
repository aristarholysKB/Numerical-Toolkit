//! Global sensitivity designs on boxes with independent uniform inputs.
#![forbid(unsafe_code)]
pub mod risk;
pub mod screening;
use anyhow::{ensure, Result};
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use serde::Serialize;

fn check_box(bounds: &[[f64; 2]]) -> Result<()> {
    ensure!(
        !bounds.is_empty()
            && bounds
                .iter()
                .all(|[a, b]| a.is_finite() && b.is_finite() && a < b && (b - a).is_finite()),
        "invalid sensitivity bounds"
    );
    Ok(())
}
fn check_budget(count: usize, steps: usize, budget: usize) -> Result<usize> {
    let n = count.checked_mul(steps).filter(|n| *n <= budget);
    n.ok_or_else(|| {
        anyhow::anyhow!(
            "sensitivity design requires {count} × {steps} evaluations, budget {budget}"
        )
    })
}
fn scale(unit: &[f64], bounds: &[[f64; 2]]) -> Vec<f64> {
    unit.iter()
        .zip(bounds)
        .map(|(x, [a, b])| (a + x * (b - a)).clamp(*a, *b))
        .collect()
}
pub struct Morris {
    points: Vec<Vec<f64>>,
    changes: Vec<(usize, f64)>,
    dim: usize,
    trajectories: usize,
}
#[derive(Debug, Serialize)]
pub struct Effect {
    pub mu: f64,
    pub mu_star: f64,
    pub sigma: f64,
}
impl Morris {
    pub fn new(
        bounds: &[[f64; 2]],
        trajectories: usize,
        levels: usize,
        seed: u64,
        budget: usize,
    ) -> Result<Self> {
        check_box(bounds)?;
        ensure!(
            trajectories >= 2 && levels >= 4 && levels.is_multiple_of(2) && levels <= 1 << 26,
            "need two trajectories and an even grid size in [4, 2^26]"
        );
        let dim = bounds.len();
        let size = check_budget(trajectories, dim + 1, budget)?;
        let mut points = Vec::new();
        points.try_reserve_exact(size)?;
        let mut changes = Vec::new();
        let mut rng = StdRng::seed_from_u64(seed);
        let half = levels / 2;
        let mut order: Vec<_> = (0..dim).collect();
        for _ in 0..trajectories {
            let mut here = Vec::with_capacity(dim);
            let mut there = Vec::with_capacity(dim);
            for _ in 0..dim {
                let base = rng.gen_range(0..half);
                let mut a = base as f64 / (levels - 1) as f64;
                let mut b = (base + half) as f64 / (levels - 1) as f64;
                if rng.gen_bool(0.5) {
                    std::mem::swap(&mut a, &mut b);
                }
                here.push(a);
                there.push(b);
            }
            order.shuffle(&mut rng);
            points.push(scale(&here, bounds));
            for &j in &order {
                let previous = points.last().unwrap()[j];
                here[j] = there[j];
                let p = scale(&here, bounds);
                let delta = (p[j] - previous) / (bounds[j][1] - bounds[j][0]);
                ensure!(
                    delta.is_finite() && delta != 0.0,
                    "Morris step below coordinate resolution"
                );
                changes.push((j, delta));
                points.push(p);
            }
        }
        Ok(Self {
            points,
            changes,
            dim,
            trajectories,
        })
    }
    pub fn points(&self) -> &[Vec<f64>] {
        &self.points
    }
    pub fn analyze(&self, values: &[f64]) -> Result<Vec<Effect>> {
        ensure!(
            values.len() == self.points.len() && values.iter().all(|x| x.is_finite()),
            "invalid Morris response vector"
        );
        let mut rows = vec![Vec::with_capacity(self.trajectories); self.dim];
        for (t, path) in values.chunks_exact(self.dim + 1).enumerate() {
            for (s, pair) in path.windows(2).enumerate() {
                let (j, delta) = self.changes[t * self.dim + s];
                rows[j].push((pair[1] - pair[0]) / delta);
            }
        }
        rows.iter()
            .map(|v| {
                let n = v.len() as f64;
                let mu = v.iter().map(|y| y / n).sum::<f64>();
                let mu_star = v.iter().map(|y| y.abs() / n).sum::<f64>();
                let sigma = (v.iter().map(|y| (y - mu).powi(2) / (n - 1.)).sum::<f64>()).sqrt();
                ensure!(
                    [mu, mu_star, sigma].iter().all(|v| v.is_finite()),
                    "nonfinite Morris effect"
                );
                Ok(Effect { mu, mu_star, sigma })
            })
            .collect()
    }
}
pub struct Sobol {
    points: Vec<Vec<f64>>,
    n: usize,
    dim: usize,
}
#[derive(Debug, Serialize)]
pub struct Index {
    pub first_order: f64,
    pub total_order: f64,
}
impl Sobol {
    /// Joint 2d-dimensional QMC design, followed by A, B and each A-with-B-column block.
    pub fn new(bounds: &[[f64; 2]], base_points: usize, budget: usize) -> Result<Self> {
        check_box(bounds)?;
        let d = bounds.len();
        ensure!(
            d <= 50 && base_points >= 2 && base_points.is_power_of_two(),
            "Sobol indices require at most 50 factors and a power-of-two base count >= 2"
        );
        let size = check_budget(base_points, d + 2, budget)?;
        let mut points = Vec::new();
        points.try_reserve_exact(size)?;
        let full = ntk_sampling::design(
            ntk_sampling::Design::Sobol,
            &[bounds, bounds].concat(),
            base_points,
            None,
        )?;
        points.extend(full.iter().map(|p| p[..d].to_vec()));
        points.extend(full.iter().map(|p| p[d..].to_vec()));
        for j in 0..d {
            points.extend(full.iter().map(|p| {
                let mut ab = p[..d].to_vec();
                ab[j] = p[j + d];
                ab
            }));
        }
        Ok(Self {
            points,
            n: base_points,
            dim: d,
        })
    }
    pub fn points(&self) -> &[Vec<f64>] {
        &self.points
    }
    /// Jansen first-order and total estimators, using the pooled population variance.
    pub fn analyze(&self, y: &[f64]) -> Result<Vec<Index>> {
        ensure!(
            y.len() == self.points.len() && y.iter().all(|v| v.is_finite()),
            "invalid Sobol response vector"
        );
        let n = self.n;
        let base = &y[..2 * n];
        // Center before scaling so indices are insensitive to large offsets or small output units.
        let origin = base[0];
        let scale = y.iter().map(|v| (v - origin).abs()).fold(0., f64::max);
        ensure!(
            scale.is_finite() && scale > 0.0,
            "constant output or nonfinite response range"
        );
        let z: Vec<_> = y.iter().map(|v| (v - origin) / scale).collect();
        let base = &z[..2 * n];
        let mean = base.iter().sum::<f64>() / (2 * n) as f64;
        let var = base.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (2 * n) as f64;
        ensure!(
            var.is_finite() && var > 0.0,
            "zero variance in Sobol base sample"
        );
        (0..self.dim)
            .map(|i| {
                let hybrid = &z[(2 + i) * n..(3 + i) * n];
                let jansen = |v: &[f64]| {
                    v.iter()
                        .zip(hybrid)
                        .map(|(a, b)| (a - b).powi(2))
                        .sum::<f64>()
                        / (2. * n as f64 * var)
                };
                let first_order = 1. - jansen(&base[n..]);
                let total_order = jansen(&base[..n]);
                ensure!(
                    first_order.is_finite() && total_order.is_finite(),
                    "nonfinite Sobol index"
                );
                Ok(Index {
                    first_order,
                    total_order,
                })
            })
            .collect()
    }
}
