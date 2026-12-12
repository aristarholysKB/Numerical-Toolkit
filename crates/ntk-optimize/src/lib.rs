//! Derivative-free local optimization on finite, closed boxes.
#![forbid(unsafe_code)]
pub mod calibration;
mod multivariate;
mod simplex;
use anyhow::{ensure, Result};
pub use multivariate::optimize_box;
use serde::{Deserialize, Serialize};
pub use simplex::nelder_mead;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    GoldenSection,
    Brent,
    NelderMead,
    Powell,
    Lbfgsb,
    DifferentialEvolution,
    CmaEs,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    #[default]
    Minimize,
    Maximize,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub goal: Goal,
    pub seed: u64,
    pub gradient_tol: f64,
    pub f_rel_tol: f64,
    pub x_abs_tol: f64,
    pub x_rel_tol: f64,
    pub max_evaluations: usize,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            goal: Goal::Minimize,
            seed: 42,
            gradient_tol: 1e-6,
            f_rel_tol: 1e-12,
            x_abs_tol: 1e-7,
            x_rel_tol: 1e-9,
            max_evaluations: 500,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Observation {
    pub point: Vec<f64>,
    pub value: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    ArgumentTolerance,
    GradientTolerance,
    FunctionTolerance,
    EvaluationLimit,
    Stagnation,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub method: Method,
    pub goal: Goal,
    pub best: Observation,
    pub stop: Stop,
    pub evaluations: usize,
    pub history: Vec<Observation>,
}

struct Search<F> {
    options: Options,
    eval: F,
    history: Vec<Observation>,
    best: usize,
}
impl<F: FnMut(&[f64]) -> Result<f64>> Search<F> {
    fn new(options: Options, eval: F) -> Result<Self> {
        ensure!(
            options.max_evaluations > 0,
            "max_evaluations must be positive"
        );
        ensure!(
            options.x_abs_tol.is_finite()
                && options.x_abs_tol >= 0.0
                && options.x_rel_tol.is_finite()
                && options.x_rel_tol >= 0.0
                && (options.x_abs_tol > 0.0 || options.x_rel_tol > 0.0),
            "invalid argument tolerances"
        );
        ensure!(
            options.gradient_tol.is_finite()
                && options.gradient_tol >= 0.0
                && options.f_rel_tol.is_finite()
                && options.f_rel_tol >= 0.0,
            "invalid function or gradient tolerance"
        );
        Ok(Self {
            options,
            eval,
            history: vec![],
            best: 0,
        })
    }
    fn score(&self, value: f64) -> f64 {
        match self.options.goal {
            Goal::Minimize => value,
            Goal::Maximize => -value,
        }
    }
    fn eval(&mut self, point: &[f64]) -> Result<Option<f64>> {
        if self.history.len() >= self.options.max_evaluations {
            return Ok(None);
        }
        ensure!(
            point.iter().all(|x| x.is_finite()),
            "nonfinite trial coordinates"
        );
        let value = (self.eval)(point)?;
        ensure!(value.is_finite(), "nonfinite objective at {point:?}");
        let score = self.score(value);
        if self.history.is_empty() || score < self.score(self.history[self.best].value) {
            self.best = self.history.len();
        }
        self.history.push(Observation {
            point: point.to_vec(),
            value,
        });
        Ok(Some(score))
    }
    fn report(self, method: Method, stop: Stop) -> Report {
        Report {
            method,
            goal: self.options.goal,
            best: self.history[self.best].clone(),
            stop,
            evaluations: self.history.len(),
            history: self.history,
        }
    }
    fn tol(&self, x: f64) -> f64 {
        self.options.x_abs_tol + self.options.x_rel_tol * x.abs()
    }
}
fn valid_bounds([a, b]: [f64; 2]) -> bool {
    a.is_finite() && b.is_finite() && a < b && (b - a).is_finite()
}

/// Golden-section steps with optional safeguarded inverse parabolic interpolation.
/// The closed interval's endpoints count towards the budget. Interior localization
/// assumes a unimodal objective. Maximization uses the negative score internally.
pub fn bounded<F: FnMut(&[f64]) -> Result<f64>>(
    method: Method,
    bounds: [f64; 2],
    options: Options,
    eval: F,
) -> Result<Report> {
    ensure!(
        matches!(method, Method::GoldenSection | Method::Brent),
        "use nelder_mead for a simplex search"
    );
    ensure!(valid_bounds(bounds), "invalid finite interval");
    let [mut a, mut b] = bounds;
    let mut s = Search::new(options, eval)?;
    macro_rules! evaluate {
        ($x:expr) => {
            match s.eval(&[$x])? {
                Some(f) => f,
                None => return Ok(s.report(method, Stop::EvaluationLimit)),
            }
        };
    }
    evaluate!(a);
    evaluate!(b);
    const GOLD: f64 = 0.3819660112501051;
    let mut x = a + GOLD * (b - a);
    if x <= a || x >= b {
        return Ok(s.report(method, Stop::Stagnation));
    }
    let mut fx = evaluate!(x);
    let (mut w, mut v, mut fw, mut fv) = (x, x, fx, fx);
    let (mut e, mut d) = (0.0_f64, 0.0_f64);
    let stop = loop {
        let mid = a + 0.5 * (b - a);
        let tol = s.tol(x);
        if b - a <= tol {
            break Stop::ArgumentTolerance;
        }
        let step_floor = (tol * 0.125)
            .max(f64::EPSILON * x.abs())
            .max(f64::from_bits(1));
        let mut parabola = false;
        if method == Method::Brent && e.abs() > step_floor && x != w && x != v && w != v {
            let r = (x - w) * (fx - fv);
            let q = (x - v) * (fx - fw);
            let mut p = (x - v) * q - (x - w) * r;
            let denom = 2.0 * (q - r);
            if denom > 0.0 {
                p = -p;
            }
            let delta = p / denom.abs();
            if delta.is_finite() && delta.abs() < 0.5 * e.abs() && a < x + delta && x + delta < b {
                e = d;
                d = if (x + delta - a).min(b - (x + delta)) < 2.0 * step_floor {
                    step_floor.copysign(mid - x)
                } else {
                    delta
                };
                parabola = true;
            }
        }
        if !parabola {
            e = if x < mid { b - x } else { a - x };
            d = GOLD * e;
        }
        let u = x + if d.abs() >= step_floor {
            d
        } else {
            step_floor.copysign(d)
        };
        if u == x || !(a < u && u < b) {
            break Stop::Stagnation;
        }
        let fu = evaluate!(u);
        if fu <= fx {
            if u < x {
                b = x;
            } else {
                a = x;
            }
            (v, fv) = (w, fw);
            (w, fw) = (x, fx);
            (x, fx) = (u, fu);
        } else {
            if u < x {
                a = u;
            } else {
                b = u;
            }
            if fu <= fw || w == x {
                (v, fv) = (w, fw);
                (w, fw) = (u, fu);
            } else if fu <= fv || v == x || v == w {
                (v, fv) = (u, fu);
            }
        }
    };
    Ok(s.report(method, stop))
}
pub mod pareto;
