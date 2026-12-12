//! Common evaluation path for input uncertainty, robust alternatives and factor screening.
use super::*;
use ntk_sampling::{design, Design};
use ntk_sensitivity::{
    risk::{self, Distribution, Objective},
    screening::Local,
    Morris, Sobol,
};
use ntk_surrogate::{
    hierarchy::{Hierarchy, Options as Fit},
    Sample,
};

type Point = BTreeMap<String, f64>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    model: Model,
    max_evaluations: usize,
    analysis: Analysis,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Model {
    External {
        quantity: String,
    },
    Surrogate {
        samples: Vec<Sample>,
        #[serde(default)]
        options: Fit,
    },
    Interaction,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Analysis {
    Propagate(Box<Propagation>),
    Local {
        bounds: BTreeMap<String, [f64; 2]>,
        center: Point,
        step: f64,
    },
    Morris {
        bounds: BTreeMap<String, [f64; 2]>,
        trajectories: usize,
        levels: usize,
        seed: u64,
    },
    Sobol {
        bounds: BTreeMap<String, [f64; 2]>,
        independent: bool,
        base_points: usize,
        bootstrap: Option<usize>,
        seed: Option<u64>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Propagation {
    inputs: BTreeMap<String, Distribution>,
    alternatives: Option<BTreeMap<String, Point>>,
    method: Design,
    draws: usize,
    seed: Option<u64>,
    probability: f64,
    upper: Option<f64>,
    max_violation_probability: Option<f64>,
    numerical_error_bound: Option<f64>,
    #[serde(default)]
    objective: Objective,
    #[serde(default)]
    pce: bool,
}

struct Evaluator<'a> {
    names: Vec<String>,
    solver: Option<BatchSolver>,
    gp: Option<Hierarchy>,
    model: &'a Model,
    cancel: Arc<AtomicBool>,
    count: usize,
    hits: usize,
}

impl Evaluator<'_> {
    fn measure(&mut self, points: &[Vec<f64>]) -> Result<(Vec<f64>, Option<Vec<f64>>)> {
        let mut y = Vec::with_capacity(points.len());
        let mut deviations = self.gp.as_ref().map(|_| Vec::with_capacity(points.len()));
        for x in points {
            ensure!(
                !self.cancel.load(Ordering::Relaxed),
                "uncertainty study cancelled"
            );
            let value = match self.model {
                Model::External { quantity } => {
                    let s = self.solver.as_mut().context("missing solver")?;
                    let mut request =
                        s.request(self.names.iter().cloned().zip(x.iter().copied()).collect())?;
                    request.requested_outputs = vec![quantity.clone()];
                    let result = s.evaluate(&request)?;
                    self.hits +=
                        usize::from(result.metadata.get("cache").is_some_and(|v| v == "hit"));
                    result.outputs[quantity].value
                }
                Model::Surrogate { .. } => {
                    let p = self.gp.as_ref().context("missing model")?.predict(x)?;
                    deviations
                        .as_mut()
                        .context("missing deviations")?
                        .push(p.std_dev);
                    p.mean
                }
                Model::Interaction => {
                    let (a, u, v) = if x.len() == 2 {
                        (1., x[0], x[1])
                    } else {
                        (x[0], x[1], x[2])
                    };
                    a * (u + v + u * v) + (1. - a).powi(2)
                }
            };
            ensure!(value.is_finite(), "nonfinite response");
            self.count += 1;
            y.push(value);
        }
        Ok((y, deviations))
    }
}

impl Propagation {
    fn run(&self, e: &mut Evaluator, budget: usize) -> Result<Value> {
        let default = BTreeMap::from([("default".to_owned(), Point::new())]);
        let choices = self.alternatives.as_ref().unwrap_or(&default);
        ensure!(
            !self.inputs.is_empty()
                && !choices.is_empty()
                && self.draws >= 2
                && self.draws.saturating_mul(choices.len()) <= budget
                && self
                    .max_violation_probability
                    .is_none_or(|v| self.upper.is_some() && (0. ..=1.).contains(&v))
                && self.numerical_error_bound.is_none_or(|v| v >= 0.)
                && choices
                    .iter()
                    .all(|(name, controls)| !name.trim().is_empty()
                        && controls.len() + self.inputs.len() == e.names.len()
                        && controls
                            .keys()
                            .all(|k| e.names.contains(k) && !self.inputs.contains_key(k))),
            "invalid input, chance constraint, design keys or evaluation budget"
        );
        risk::summarize(&[0.], self.probability, self.upper, self.objective)?;
        let d = self.inputs.len();
        if self.pce {
            ensure!(
                self.inputs
                    .values()
                    .all(|v| matches!(v, Distribution::Uniform { .. }))
                    && d <= 8
                    && self.draws >= (d + 1) * (d + 2)
                    && self.draws <= 16384,
                "PCE requires independent uniforms, d<=8 and (d+1)(d+2)..16384 rows"
            );
        }
        let sobol = matches!(self.method, Design::Sobol);
        ensure!(
            !sobol || self.draws.is_power_of_two(),
            "Sobol propagation requires a power of two"
        );
        let mut unit = design(self.method, &vec![[0., 1.]; d], self.draws, self.seed)?;
        if sobol {
            for p in unit.iter_mut().flatten() {
                *p += 0.5 / self.draws as f64;
            }
        }
        let stochastic = unit
            .iter()
            .map(|row| {
                self.inputs
                    .iter()
                    .zip(row)
                    .map(|((name, dist), &p)| Ok((name.clone(), dist.transform(p)?)))
                    .collect::<Result<Point>>()
            })
            .collect::<Result<Vec<_>>>()?;
        let mut results = BTreeMap::new();
        let mut best: Option<(&str, f64)> = None;
        for (name, controls) in choices {
            let points = stochastic
                .iter()
                .map(|p| {
                    e.names
                        .iter()
                        .map(|k| p.get(k).unwrap_or_else(|| &controls[k]))
                        .copied()
                        .collect()
                })
                .collect::<Vec<_>>();
            let (y, sd) = e.measure(&points)?;
            let risk = risk::summarize(&y, self.probability, self.upper, self.objective)?;
            let feasible = self
                .max_violation_probability
                .is_none_or(|v| risk.violation_probability.is_some_and(|p| p <= v));
            if feasible && best.is_none_or(|(_, loss)| risk.loss < loss) {
                best = Some((name, risk.loss));
            }
            let expansion = self.pce.then(|| risk::legendre(&unit, &y)).transpose()?;
            results.insert(
                name,
                json!({"controls":controls,"risk":risk,"feasible":feasible,"responses":y,
                "surrogate_std_dev":sd,"pce":expansion}),
            );
        }
        Ok(
            json!({"alternatives":results,"selected":best.map(|p|p.0),"inputs":stochastic,
            "numerical_error_bound":self.numerical_error_bound,"probability":self.probability}),
        )
    }
}

impl Job {
    pub(super) fn run(
        &self,
        workspace: &Path,
        profile: Option<&Path>,
        cancel: Arc<AtomicBool>,
    ) -> Result<(Value, bool)> {
        let mut names: Vec<_> = match &self.analysis {
            Analysis::Propagate(p) => p
                .inputs
                .keys()
                .chain(
                    p.alternatives
                        .iter()
                        .flat_map(|m| m.values().take(1))
                        .flat_map(|c| c.keys()),
                )
                .cloned()
                .collect(),
            Analysis::Local { bounds, .. }
            | Analysis::Sobol { bounds, .. }
            | Analysis::Morris { bounds, .. } => bounds.keys().cloned().collect(),
        };
        names.sort();
        let budget = self.max_evaluations;
        ensure!(
            !names.is_empty()
                && names.iter().all(|k| !k.trim().is_empty())
                && names.windows(2).all(|p| p[0] != p[1])
                && budget > 0
                && budget <= 1_000_000
                && budget.saturating_mul(names.len()) <= 4_000_000,
            "invalid inputs or budget"
        );
        ensure!(
            matches!(self.model, Model::External { .. }) == profile.is_some(),
            "external model requires exactly one solver profile"
        );
        let solver = profile
            .map(|p| BatchSolver::open(p, workspace, cancel.clone()))
            .transpose()?;
        let gp = match &self.model {
            Model::Interaction => {
                ensure!(
                    names == ["x", "y"] || names == ["a", "x", "y"],
                    "interaction requires x, y and optionally a"
                );
                None
            }
            Model::External { quantity } => {
                let s = solver.as_ref().context("missing profile")?;
                ensure!(
                    s.profile().inputs.keys().eq(&names)
                        && s.profile().outputs.contains_key(quantity),
                    "external inputs or output mismatch"
                );
                None
            }
            Model::Surrogate { samples, options } => {
                ensure!(
                    samples.iter().all(|s| s.point.len() == names.len()),
                    "surrogate dimensions must match sorted input names"
                );
                Some(Hierarchy::fit(samples, &[], options, || {
                    ensure!(!cancel.load(Ordering::Relaxed), "study cancelled");
                    Ok(())
                })?)
            }
        };
        let mut e = Evaluator {
            names,
            solver,
            gp,
            model: &self.model,
            cancel,
            count: 0,
            hits: 0,
        };
        let limits = |b: &BTreeMap<String, [f64; 2]>| b.values().copied().collect::<Vec<_>>();
        let mut report = match &self.analysis {
            Analysis::Propagate(p) => p.run(&mut e, budget)?,
            Analysis::Local {
                bounds,
                center,
                step,
            } => {
                ensure!(center.keys().eq(bounds.keys()), "center must match bounds");
                let local = Local::new(
                    &limits(bounds),
                    &center.values().copied().collect::<Vec<_>>(),
                    *step,
                    budget,
                )?;
                let (y, sd) = e.measure(local.points())?;
                json!({"gradients":local.analyze(&y)?,"points":local.points(),"responses":y,"surrogate_std_dev":sd})
            }
            Analysis::Morris {
                bounds,
                trajectories,
                levels,
                seed,
            } => {
                let plan = Morris::new(&limits(bounds), *trajectories, *levels, *seed, budget)?;
                let (y, sd) = e.measure(plan.points())?;
                json!({"effects":plan.analyze(&y)?,"points":plan.points(),"responses":y,"surrogate_std_dev":sd})
            }
            Analysis::Sobol {
                bounds,
                base_points,
                bootstrap,
                seed,
                independent,
            } => {
                ensure!(
                    *independent,
                    "classical Sobol indices require independent factors"
                );
                let plan = Sobol::new(&limits(bounds), *base_points, budget)?;
                ensure!(
                    bootstrap.is_none_or(|n| (32..=4096).contains(&n)
                        && *base_points >= 8
                        && n.saturating_mul(plan.points().len()) <= 50_000_000),
                    "invalid bootstrap settings"
                );
                let (y, sd) = e.measure(plan.points())?;
                let indices = plan.analyze(&y)?;
                let interactions = indices
                    .iter()
                    .map(|i| i.total_order - i.first_order)
                    .collect::<Vec<_>>();
                let ci = bootstrap
                    .map(|n| plan.bootstrap(&y, n, seed.unwrap_or(42)))
                    .transpose()?;
                json!({"indices":indices,"interaction":interactions,"bootstrap_95":ci,
                    "points":plan.points(),"responses":y,"surrogate_std_dev":sd})
            }
        };
        report["names"] = json!(e.names);
        report["evaluations"] = json!(e.count);
        report["cache_hits"] = json!(e.hits);
        report["solver_calls"] = json!(if e.solver.is_some() {
            e.count - e.hits
        } else {
            0
        });
        let complete = report.get("selected").is_none_or(|v| !v.is_null());
        Ok((json!({"kind":"uncertainty","report":report}), complete))
    }
}
