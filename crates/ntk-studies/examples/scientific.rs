//! Fixed-budget analytic optimization panel. Emit JSON lines for the Python statistics driver.
use anyhow::{ensure, Result};
use ntk_optimize::{
    optimize_box,
    pareto::{nsga2, Objective, Problem, Variable},
    Goal, Method, Options,
};
use ntk_sampling::{design, Design};
use serde_json::json;
use std::{collections::BTreeMap, f64::consts::PI};

const SEEDS: [u64; 8] = [17, 91, 130, 513, 610, 811, 934, 1337];
const N: usize = 256;

// A unit box allows an identical initial design across functions. Map to physical domains here.
fn objective(name: &str, u: &[f64]) -> f64 {
    let x = |i: usize| 10. * u[i] - 5.;
    match name {
        "sphere" => x(0).powi(2) + x(1).powi(2),
        "rosenbrock" => {
            let (a, b) = (4. * u[0] - 2., 4. * u[1] - 2.);
            (1. - a).powi(2) + 100. * (b - a * a).powi(2)
        }
        "rastrigin" => {
            20. + (0..2)
                .map(|i| x(i).powi(2) - 10. * (2. * PI * x(i)).cos())
                .sum::<f64>()
        }
        "ackley" => {
            -20. * (-0.2 * ((x(0).powi(2) + x(1).powi(2)) / 2.).sqrt()).exp()
                - (((2. * PI * x(0)).cos() + (2. * PI * x(1)).cos()) / 2.).exp()
                + 20.
                + std::f64::consts::E
        }
        "griewank" => {
            let (a, b) = (120. * x(0), 120. * x(1));
            1. + (a * a + b * b) / 4000. - a.cos() * (b / 2_f64.sqrt()).cos()
        }
        "branin" => {
            let (a, b) = (15. * u[0] - 5., 15. * u[1]);
            (b - 5.1 * a * a / (4. * PI * PI) + 5. * a / PI - 6.).powi(2)
                + 10. * (1. - 1. / (8. * PI)) * a.cos()
                + 10.
        }
        "hartmann3" => {
            let a = [
                [3., 10., 30.],
                [0.1, 10., 35.],
                [3., 10., 30.],
                [0.1, 10., 35.],
            ];
            let p = [
                [0.3689, 0.117, 0.2673],
                [0.4699, 0.4387, 0.747],
                [0.1091, 0.8732, 0.5547],
                [0.03815, 0.5743, 0.8828],
            ];
            -[1., 1.2, 3., 3.2]
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    c * (-(0..3)
                        .map(|j| a[i][j] * (u[j] - p[i][j]).powi(2))
                        .sum::<f64>())
                    .exp()
                })
                .sum::<f64>()
        }
        "levy" => {
            let (a, b) = (1. + (2. * x(0) - 1.) / 4., 1. + (2. * x(1) - 1.) / 4.);
            (PI * a).sin().powi(2)
                + (a - 1.).powi(2) * (1. + 10. * (PI * a + 1.).sin().powi(2))
                + (b - 1.).powi(2) * (1. + (2. * PI * b).sin().powi(2))
        }
        _ => unreachable!(),
    }
}

fn arc(name: &str, u: f64) -> [f64; 2] {
    let (s, c) = (PI * u / 2.).sin_cos();
    match name {
        "zdt1" => [u, 1. - u.sqrt()],
        "dtlz2" => [c, s],
        "wfg4" => [2. * s, 4. * c],
        _ => unreachable!(),
    }
}

// WFG4 uses normalised coordinates z_i/(2i), k=2 position and four distance variables.
fn multimodal(y: f64) -> f64 {
    let t = (y - 0.35).abs() / (2. * ((0.35 - y).floor() + 0.35));
    (1. + (122. * PI * (0.5 - t)).cos() + 40. * t * t) / 12.
}
fn pair(name: &str, x: &[f64]) -> [f64; 2] {
    match name {
        "zdt1" => {
            let g = 1. + 9. * x[1..].iter().sum::<f64>() / (x.len() - 1) as f64;
            [x[0], g * (1. - (x[0] / g).sqrt())]
        }
        "dtlz2" => {
            let g = 1. + x[1..].iter().map(|v| (v - 0.5).powi(2)).sum::<f64>();
            arc(name, x[0]).map(|v| v * g)
        }
        "wfg4" => {
            let p = (multimodal(x[0]) + multimodal(x[1])) / 2.;
            let d = x[2..].iter().map(|&v| multimodal(v)).sum::<f64>() / (x.len() - 2) as f64;
            arc(name, p).map(|v| v + d)
        }
        _ => unreachable!(),
    }
}
fn metrics(name: &str, mut rows: Vec<[f64; 2]>) -> Result<serde_json::Value> {
    ensure!(
        !rows.is_empty() && rows.iter().flatten().all(|v| v.is_finite()),
        "invalid front"
    );
    let igd = (0..=1000)
        .map(|i| {
            let [a, b] = arc(name, i as f64 / 1000.);
            rows.iter()
                .map(|[x, y]| (a - x).hypot(b - y))
                .fold(f64::INFINITY, f64::min)
        })
        .sum::<f64>()
        / 1001.;
    rows.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut ceiling = 11.;
    let mut hv = 0.;
    for [x, y] in rows {
        if x < 4. && y < ceiling {
            hv += (4. - x) * (ceiling - y);
            ceiling = y;
        }
    }
    Ok(json!({"igd":igd,"hypervolume":hv}))
}
fn main() -> Result<()> {
    let domain = Problem {
        variables: (0..6)
            .map(|i| {
                (
                    format!("x{i}"),
                    Variable {
                        bounds: [0., 1.],
                        integer: false,
                    },
                )
            })
            .collect(),
        objectives: ["a", "b"]
            .map(|output| Objective {
                output: output.into(),
                goal: Goal::Minimize,
            })
            .into(),
        constraints: vec![],
    };
    for seed in SEEDS {
        for name in [
            "sphere",
            "rosenbrock",
            "rastrigin",
            "ackley",
            "griewank",
            "branin",
            "hartmann3",
            "levy",
        ] {
            let dim = if name == "hartmann3" { 3 } else { 2 };
            let bounds = vec![[0., 1.]; dim];
            let random = design(Design::Random, &bounds, N, Some(seed))?;
            let result = optimize_box(
                Method::DifferentialEvolution,
                &bounds,
                &random[0],
                Options {
                    seed,
                    max_evaluations: N,
                    ..Default::default()
                },
                |x| Ok(objective(name, x)),
            )?;
            ensure!(result.evaluations == N, "unexpected early stop");
            let best = random
                .iter()
                .map(|p| objective(name, p))
                .fold(f64::INFINITY, f64::min);
            let optimum = match name {
                "branin" => 0.39788735772973816,
                "hartmann3" => -3.86278214782076,
                _ => 0.,
            };
            ensure!(
                result.best.value >= optimum - 1e-10 && best >= optimum - 1e-10,
                "below known minimum"
            );
            println!(
                "{}",
                json!({"function":name,"seed":seed,"evaluations":N,
                "random":{"absolute_error":(best-optimum).abs()},
                "differential_evolution":{"absolute_error":(result.best.value-optimum).abs()}})
            );
        }
        for name in ["zdt1", "dtlz2", "wfg4"] {
            let result = nsga2(&domain, 32, N, seed, |p| {
                let [a, b] = pair(name, &p.values().copied().collect::<Vec<_>>());
                Ok(BTreeMap::from([("a".into(), a), ("b".into(), b)]))
            })?;
            ensure!(result.evaluations == N, "unexpected population budget");
            let front = result
                .front
                .iter()
                .map(|r| [r.outputs["a"], r.outputs["b"]])
                .collect();
            let baseline = design(Design::Random, &[[0., 1.]; 6], N, Some(seed))?
                .iter()
                .map(|x| {
                    let [a, b] = pair(name, x);
                    domain.assess(
                        BTreeMap::new(),
                        BTreeMap::from([("a".into(), a), ("b".into(), b)]),
                    )
                })
                .collect::<Result<Vec<_>>>()?;
            let baseline = domain
                .front(&baseline)?
                .into_iter()
                .map(|r| [r.outputs["a"], r.outputs["b"]])
                .collect();
            println!(
                "{}",
                json!({"function":name,"seed":seed,"evaluations":N,
                "random":metrics(name,baseline)?,"nsga2":metrics(name,front)?})
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_minima_and_exact_fronts() {
        for name in ["sphere", "rastrigin", "ackley", "griewank"] {
            assert!(objective(name, &[0.5; 2]).abs() < 1e-13);
        }
        assert!(objective("levy", &[0.55; 2]) < 1e-13);
        assert!(objective("rosenbrock", &[0.75; 2]) < 1e-13);
        assert!(
            (objective("branin", &[(PI + 5.) / 15., 2.275 / 15.]) - 0.39788735772973816).abs()
                < 1e-12
        );
        assert!(
            (objective("hartmann3", &[0.114614, 0.555649, 0.852547]) + 3.86278214782076).abs()
                < 1e-8
        );
        assert_eq!(pair("zdt1", &[0.; 6]), [0., 1.]);
        assert_eq!(pair("dtlz2", &[0.5; 6]), arc("dtlz2", 0.5));
        assert_eq!(pair("wfg4", &[0.35; 6]), [0., 4.]);
    }
}
