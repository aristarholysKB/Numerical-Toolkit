//! Cost-limited local marking on a conforming scalar line mesh.
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    pub bounds: [f64; 2],
    pub degree: usize,
    /// L2 norm of the strong residual and the combined face jump norm.
    pub residual: f64,
    pub jump: f64,
    pub dual_weight: Option<f64>,
    pub smooth: Option<bool>,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    H,
    P,
    Hp,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Indicator {
    Residual,
    Goal,
    Learned { model_id: String, scores: Vec<f64> },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    pub split: bool,
    pub max_degree: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refinement {
    pub cells: Vec<Cell>,
    pub mode: Mode,
    pub indicator: Indicator,
    pub capabilities: Capabilities,
    pub max_dofs: usize,
    pub bulk_fraction: f64,
}

#[derive(Serialize)]
pub struct Element {
    pub bounds: [f64; 2],
    pub degree: usize,
    pub parent: usize,
}

#[derive(Serialize)]
pub struct Mark {
    pub parent: usize,
    pub action: Mode,
    pub added_dofs: usize,
}

#[derive(Serialize)]
pub struct Adapted {
    pub elements: Vec<Element>,
    pub marked: Vec<Mark>,
    pub original_dofs: usize,
    pub dofs: usize,
    pub indicators: Vec<f64>,
    pub captured_fraction: f64,
    pub target_reached: bool,
}

/// Providers supply nonnegative local scores. Geometry, capability and budget checks stay in NTK.
pub trait MeshIndicator {
    fn scores(&self, cells: &[Cell]) -> Result<Vec<f64>>;
}

impl MeshIndicator for Indicator {
    fn scores(&self, cells: &[Cell]) -> Result<Vec<f64>> {
        if let Self::Learned { model_id, scores } = self {
            ensure!(
                !model_id.trim().is_empty(),
                "missing learned model identity"
            );
            return Ok(scores.clone());
        }
        cells
            .iter()
            .map(|c| {
                let h = (c.bounds[1] - c.bounds[0]) / c.degree as f64;
                let eta = (h * c.residual).hypot((0.5 * h).sqrt() * c.jump);
                Ok(if matches!(self, Self::Goal) {
                    eta * c
                        .dual_weight
                        .context("goal marking requires dual weights")?
                        .abs()
                } else {
                    eta
                })
            })
            .collect()
    }
}

impl Refinement {
    pub fn run(&self) -> Result<Adapted> {
        self.apply(&self.indicator)
    }
    pub fn apply(&self, provider: &dyn MeshIndicator) -> Result<Adapted> {
        let cap = &self.capabilities;
        ensure!(
            !self.cells.is_empty()
                && self.cells.len() <= 1_000_000
                && self.bulk_fraction > 0.
                && self.bulk_fraction <= 1.
                && (1..=64).contains(&cap.max_degree)
                && self
                    .cells
                    .windows(2)
                    .all(|p| p[0].bounds[1] == p[1].bounds[0]),
            "invalid line topology or limits"
        );
        ensure!(
            self.cells.iter().all(|c| {
                let [a, b] = c.bounds;
                a < b
                    && (b - a).is_finite()
                    && (1..=cap.max_degree).contains(&c.degree)
                    && c.residual >= 0.
                    && c.residual.is_finite()
                    && c.jump >= 0.
                    && c.jump.is_finite()
            }),
            "invalid cell geometry, degree or residual"
        );
        ensure!(
            self.mode != Mode::H || cap.split,
            "h refinement unavailable"
        );
        ensure!(
            self.mode != Mode::P || self.cells.iter().any(|c| c.degree < cap.max_degree),
            "p refinement unavailable"
        );
        let original_dofs = 1 + self.cells.iter().map(|c| c.degree).sum::<usize>();
        ensure!(
            original_dofs <= self.max_dofs,
            "mesh already exceeds the degree-of-freedom limit"
        );
        let indicators = provider.scores(&self.cells)?;
        ensure!(
            indicators.len() == self.cells.len()
                && indicators.iter().all(|v| v.is_finite() && *v >= 0.),
            "invalid mesh scores"
        );
        let scale = indicators.iter().copied().fold(0., f64::max);
        let mut total = 0.;
        let mut ranks = vec![];
        for (i, c) in self.cells.iter().enumerate() {
            let mass = if scale == 0. {
                0.
            } else {
                (indicators[i] / scale).powi(2)
            };
            total += mass;
            let p = c.degree < cap.max_degree;
            let mid = c.bounds[0] + (c.bounds[1] - c.bounds[0]) * 0.5;
            let h = cap.split && mid > c.bounds[0] && mid < c.bounds[1];
            let action = match self.mode {
                Mode::Hp
                    if p && (c
                        .smooth
                        .context("hp marking requires regularity evidence")?
                        || !h) =>
                {
                    Mode::P
                }
                Mode::Hp | Mode::H if h => Mode::H,
                Mode::P if p => Mode::P,
                _ => continue,
            };
            let added_dofs = if action == Mode::H { c.degree } else { 1 };
            ranks.push((
                mass / added_dofs as f64,
                mass,
                Mark {
                    action,
                    added_dofs,
                    parent: i,
                },
            ));
        }
        ranks.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut captured = 0.;
        let mut dofs = original_dofs;
        let mut actions = vec![None; self.cells.len()];
        let mut marked = vec![];
        for (_, mass, m) in ranks {
            if captured >= self.bulk_fraction * total {
                break;
            }
            if mass == 0. || dofs + m.added_dofs > self.max_dofs {
                continue;
            }
            captured += mass;
            dofs += m.added_dofs;
            actions[m.parent] = Some(m.action);
            marked.push(m);
        }
        let mut elements = vec![];
        for (parent, c) in self.cells.iter().enumerate() {
            if actions[parent] == Some(Mode::H) {
                let [a, b] = c.bounds;
                let mid = a + (b - a) * 0.5;
                for bounds in [[a, mid], [mid, b]] {
                    elements.push(Element {
                        bounds,
                        degree: c.degree,
                        parent,
                    });
                }
            } else {
                elements.push(Element {
                    bounds: c.bounds,
                    degree: c.degree + usize::from(actions[parent] == Some(Mode::P)),
                    parent,
                });
            }
        }
        let captured_fraction = if total > 0. {
            (captured / total).min(1.)
        } else {
            1.
        };
        Ok(Adapted {
            elements,
            marked,
            original_dofs,
            dofs,
            indicators,
            captured_fraction,
            target_reached: captured_fraction + 1e-12 >= self.bulk_fraction,
        })
    }
}

/// Uniform piecewise-linear Galerkin solution of -u'' = pi² sin(pi x), zero end values.
/// Two-point Gauss integration of the load, tridiagonal elimination, then the integral of u_h.
pub fn poisson_integral(elements: usize) -> Result<f64> {
    ensure!(
        (2..=1_000_000).contains(&elements),
        "invalid Poisson grid size"
    );
    let h = 1. / elements as f64;
    let pi = std::f64::consts::PI;
    let mut load = vec![0.; elements + 1];
    let mut diagonal = vec![2.; elements + 1];
    for i in 0..elements {
        for sign in [-1., 1.] {
            let t = 0.5 * (1. + sign / 3_f64.sqrt());
            let f = 0.5 * h * h * pi * pi * (pi * h * (i as f64 + t)).sin();
            load[i] += f * (1. - t);
            load[i + 1] += f * t;
        }
    }
    load[0] = 0.;
    load[elements] = 0.;
    for i in 2..elements {
        let w = 1. / diagonal[i - 1];
        diagonal[i] -= w;
        load[i] += w * load[i - 1];
    }
    for i in (1..elements).rev() {
        load[i] = (load[i] + load[i + 1]) / diagonal[i];
    }
    Ok(load.iter().sum::<f64>() * h)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p1_poisson_has_second_order_integral() -> Result<()> {
        let mut input = [[0.; 2]; 3];
        for (k, n) in [64, 32, 16].into_iter().enumerate() {
            input[k] = [1. / n as f64, poisson_integral(n)?];
        }
        let r = crate::richardson(input, 1.25)?;
        assert!((r.observed_order - 2.).abs() < 0.01);
        assert!((r.extrapolated - 2. / std::f64::consts::PI).abs() < 1e-7);
        Ok(())
    }
    #[test]
    fn hp_never_exceeds_budget_or_degree() -> Result<()> {
        let c = Cell {
            bounds: [0., 0.5],
            degree: 1,
            residual: 1.,
            jump: 0.,
            dual_weight: None,
            smooth: Some(true),
        };
        let plan = Refinement {
            cells: vec![
                c,
                Cell {
                    bounds: [0.5, 1.],
                    smooth: Some(false),
                    ..c
                },
            ],
            mode: Mode::Hp,
            indicator: Indicator::Residual,
            capabilities: Capabilities {
                split: true,
                max_degree: 2,
            },
            max_dofs: 5,
            bulk_fraction: 1.,
        };
        let r = plan.run()?;
        assert!(
            r.target_reached && r.dofs == 5 && r.elements.len() == 3 && r.elements[0].degree == 2
        );
        assert_eq!(r.elements[1].bounds, [0.5, 0.75]);
        Ok(())
    }
}
