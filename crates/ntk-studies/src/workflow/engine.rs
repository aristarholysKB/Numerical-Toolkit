use super::super::adaptive_pareto::{cost, samples, Observation};
use super::*;
use ntk_sampling::{design, Design};
use ntk_sensitivity::{risk, Morris};
use ntk_surrogate::{acquisition, hierarchy};
use strategy::Plan;
type Models = BTreeMap<String, SurrogateModel>;
type Check<'a> = dyn Fn() -> Result<()> + Sync + 'a;

pub(super) struct ExecutionBackend<'a> {
    spec: &'a Experiment,
    solver: Option<BatchSolver>,
    requests: usize,
    hits: usize,
    check: &'a Check<'a>,
}

fn location(point: &Point) -> Vec<u64> {
    point
        .values()
        .map(|&v| if v == 0. { 0 } else { v.to_bits() })
        .collect()
}

fn predict(models: &Models, point: &Point) -> Result<Point> {
    let x = point.values().copied().collect::<Vec<_>>();
    models
        .iter()
        .map(|(k, m)| Ok((k.clone(), m.predict(&x)?.mean)))
        .collect()
}

fn fit(rows: &[Observation], options: &hierarchy::Options, check: &Check<'_>) -> Result<Models> {
    rows[0]
        .solution
        .outputs
        .keys()
        .map(|k| {
            let model = SurrogateModel::fit(&samples(rows, k), &[], options, check)?;
            Ok((k.clone(), model))
        })
        .collect()
}

fn propose(
    rows: &[Observation],
    models: &Models,
    domain: &Domain,
    plan: &Plan,
    round: usize,
    seed: u64,
    check: &Check<'_>,
) -> Result<(Point, Value)> {
    let bounds = domain
        .variables
        .values()
        .map(|v| v.bounds)
        .collect::<Vec<_>>();
    let objective = &domain.objectives[round % domain.objectives.len()];
    let pool = design(Design::LatinHypercube, &bounds, 128, Some(seed))?;
    let request = acquisition::Request {
        samples: samples(rows, &objective.output),
        bounds: bounds.to_vec(),
        candidates: pool
            .into_iter()
            .map(|point| acquisition::Candidate {
                cost: cost(&point, rows, &bounds),
                point,
            })
            .collect(),
        constraints: domain
            .constraints
            .iter()
            .map(|c| acquisition::Constraint {
                samples: samples(rows, &c.output),
                lower: c.lower,
                upper: c.upper,
            })
            .collect(),
        goal: objective.goal,
        acquisition: plan.acquisition,
        design: None,
        candidate_count: None,
        seed: None,
        batch: None,
        beta: None,
        min_distance: Some(1e-6),
        trust_box: None,
        options: Some(hierarchy::Options {
            methods: vec![plan.model],
            ..Default::default()
        }),
    };
    let proposals = request.rank(Some(&models[&objective.output]), check)?;
    let choice = proposals
        .first()
        .context("no distinct adaptive candidate")?;
    let point = domain
        .variables
        .keys()
        .cloned()
        .zip(choice.point.iter().copied())
        .collect();
    Ok((
        point,
        json!({"objective":objective.output,"trained_on":rows.len(),"proposal":choice}),
    ))
}

fn optimize(
    domain: &Domain,
    method: Optimizer,
    bounds: &[[f64; 2]],
    n: usize,
    seed: u64,
    mut evaluate: impl FnMut(&Point) -> Result<Point>,
) -> Result<(Vec<Solution>, Value)> {
    let obj = &domain.objectives[0];
    let named = |x: &[f64]| {
        domain
            .variables
            .keys()
            .cloned()
            .zip(x.iter().copied())
            .collect::<Point>()
    };
    match method {
        Optimizer::Nsga2 => {
            let r = ntk_optimize::pareto::nsga2(domain, n.min(32), n, seed, evaluate)?;
            Ok((
                r.front,
                json!({"evaluations":r.evaluations,"generations":r.generations}),
            ))
        }
        Optimizer::Screening => {
            let mut rows = vec![];
            for x in design(Design::LatinHypercube, bounds, n, Some(seed))? {
                let p = named(&x);
                let out = evaluate(&p)?;
                rows.push(domain.assess(p, out)?);
            }
            Ok((domain.front(&rows)?, json!({"evaluations":n})))
        }
        _ => {
            let options = Options {
                max_evaluations: n,
                seed,
                goal: obj.goal,
                ..Default::default()
            };
            let mut best = None;
            let eval = |x: &[f64]| {
                let p = named(x);
                let out = evaluate(&p)?;
                let v = out[&obj.output];
                if best.as_ref().is_none_or(|b: &Solution| match obj.goal {
                    ntk_optimize::Goal::Minimize => v < b.outputs[&obj.output],
                    ntk_optimize::Goal::Maximize => v > b.outputs[&obj.output],
                }) {
                    best = Some(domain.assess(p, out)?);
                }
                Ok(v)
            };
            let r = if method == Optimizer::Brent {
                ntk_optimize::bounded(Method::Brent, bounds[0], options, eval)?
            } else {
                let center = bounds
                    .iter()
                    .map(|[a, b]| a + (b - a) * 0.5)
                    .collect::<Vec<_>>();
                let method = if method == Optimizer::Powell {
                    Method::Powell
                } else {
                    Method::Lbfgsb
                };
                ntk_optimize::optimize_box(method, bounds, &center, options, eval)?
            };
            Ok((
                best.into_iter().collect(),
                json!({"evaluations":r.evaluations,"stop":r.stop}),
            ))
        }
    }
}

impl<'a> ExecutionBackend<'a> {
    pub(super) fn new(
        spec: &'a Experiment,
        solver: Option<BatchSolver>,
        check: &'a Check<'a>,
    ) -> Self {
        Self {
            spec,
            solver,
            check,
            requests: 0,
            hits: 0,
        }
    }
    fn measure(
        &mut self,
        domain: &Domain,
        point: Point,
        level: Option<&FidelityLevel>,
    ) -> Result<Observation> {
        (self.check)()?;
        ensure!(
            self.requests < self.spec.budget.max_evaluations,
            "evaluation budget exhausted"
        );
        self.requests += 1;
        let p = &self.spec.problem;
        p.check_point(&point)?;
        let mut seconds = self.spec.strategy.expected_seconds.unwrap_or(1.);
        let mut outputs = match p.evaluator {
            Evaluator::Sphere => Point::from([("y".into(), point.values().map(|x| x * x).sum())]),
            Evaluator::Schaffer => super::super::pareto::schaffer(point["x"]),
            Evaluator::External => {
                let solver = self.solver.as_mut().context("missing profile")?;
                let r = p.request(solver, point.clone(), level.or(p.fidelity.as_ref()))?;
                let value = solver.evaluate(&r)?;
                self.hits += usize::from(value.metadata.get("cache").is_some_and(|s| s == "hit"));
                seconds = value
                    .metadata
                    .get("source_elapsed_ms")
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(value.elapsed_ms)
                    .max(1) as f64
                    / 1000.;
                value
                    .outputs
                    .into_iter()
                    .map(|(k, q)| (k, q.value))
                    .collect()
            }
        };
        outputs.retain(|k, _| p.observables.contains_key(k));
        ensure!(
            outputs.keys().eq(p.observables.keys()),
            "incomplete workflow response"
        );
        Ok(Observation {
            solution: domain.assess(point, outputs)?,
            cold_seconds: seconds,
        })
    }

    pub(super) fn execute(
        &mut self,
        domain: &Domain,
        plan: &Plan,
        progress: &dyn Fn(&str),
    ) -> Result<(Value, bool)> {
        let e = self.spec;
        let (p, s, seed, check) = (&e.problem, &e.stages, e.seed, self.check);
        let bounds = p.parameters.values().map(|p| p.bounds).collect::<Vec<_>>();
        let mut report = json!({"strategy":plan,"seed":seed,"parameter_order":p.parameters.keys().collect::<Vec<_>>()});
        let mut rows = e
            .observations
            .iter()
            .map(|d| {
                Ok(Observation {
                    solution: domain.assess(d.point.clone(), d.outputs.clone())?,
                    cold_seconds: d.seconds.unwrap_or(1.),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut points = e.points.clone();
        if let Some(n) = s.design {
            let random = !matches!(plan.design, Design::Sobol);
            points.extend(
                design(plan.design, &bounds, n, random.then_some(seed))?
                    .iter()
                    .map(|x| p.point(x)),
            );
        }
        // Reject data leakage before any external requests, including Morris probes.
        if s.surrogate {
            let mut distinct = std::collections::BTreeSet::new();
            for point in rows
                .iter()
                .map(|r| &r.solution.point)
                .chain(points.iter().filter(|_| s.evaluate))
            {
                ensure!(distinct.insert(location(point)), "duplicate training point");
            }
        }
        let mut accepted = true;
        if let Some(t) = s.sensitivity {
            progress("Screening inputs with Morris trajectories");
            let m = Morris::new(
                &bounds,
                t,
                4,
                seed.wrapping_add(1),
                e.budget.max_evaluations,
            )?;
            let responses = m
                .points()
                .iter()
                .map(|x| self.measure(domain, p.point(x), None))
                .collect::<Result<Vec<_>>>()?;
            for o in &p.objectives {
                let values = responses
                    .iter()
                    .map(|r| r.solution.outputs[&o.output])
                    .collect::<Vec<_>>();
                report["sensitivity"][&o.output] = json!(m.analyze(&values)?);
            }
        }
        report["design"] = json!(points);
        if s.evaluate {
            for (i, point) in points.into_iter().enumerate() {
                progress(&format!("Evaluating design point {}", i + 1));
                rows.push(self.measure(domain, point, None)?);
            }
        }
        let mut models = Models::new();
        if s.surrogate {
            let options = hierarchy::Options {
                methods: vec![plan.model],
                ..Default::default()
            };
            let mut history = vec![];
            for round in 0..=s.adaptive.unwrap_or(0) {
                progress(&format!("Fitting response models to {} rows", rows.len()));
                models = fit(&rows, &options, check)?;
                if round == s.adaptive.unwrap_or(0) {
                    break;
                }
                let (point, decision) = propose(
                    &rows,
                    &models,
                    domain,
                    plan,
                    round,
                    seed.wrapping_add(2 + round as u64),
                    check,
                )?;
                rows.push(self.measure(domain, point, None)?);
                history.push(decision);
            }
            report["adaptive"] = json!(history);
            for (key, m) in &models {
                report["models"][key] = json!({"selected":m.selected,"cv_rmse":m.cv_rmse});
                if let Some(t) = s.validation.as_ref().and_then(|v| v.max_cv_rmse) {
                    accepted &= m.cv_rmse <= t;
                }
            }
        }
        let mut measured = rows.into_iter().map(|r| r.solution).collect::<Vec<_>>();
        report["observations"] = json!(measured);
        let mut predicted = vec![];
        if let Some(n) = s.optimization {
            progress("Optimizing objectives");
            let (front, diagnostics) = optimize(
                domain,
                plan.optimizer,
                &bounds,
                n,
                seed.wrapping_add(5000),
                |point| {
                    check()?;
                    if s.surrogate {
                        predict(&models, point)
                    } else {
                        Ok(self.measure(domain, point.clone(), None)?.solution.outputs)
                    }
                },
            )?;
            report["optimization"] = diagnostics;
            if s.surrogate {
                predicted = front;
            } else {
                measured.extend(front);
            }
        }
        if let Some(n) = s.uncertainty {
            progress("Propagating independent uniform inputs");
            let draws = design(Design::Random, &bounds, n, Some(seed.wrapping_add(5001)))?;
            let values = if s.surrogate {
                plan.resources.pool()?.install(|| {
                    draws
                        .par_iter()
                        .map(|x| {
                            check()?;
                            predict(&models, &p.point(x))
                        })
                        .collect::<Result<Vec<_>>>()
                })?
            } else {
                draws
                    .iter()
                    .map(|x| Ok(self.measure(domain, p.point(x), None)?.solution.outputs))
                    .collect::<Result<Vec<_>>>()?
            };
            for o in &p.objectives {
                let response = values.iter().map(|v| v[&o.output]).collect::<Vec<_>>();
                report["uncertainty"][&o.output] = json!(risk::summarize(
                    &response,
                    0.95,
                    None,
                    risk::Objective::Mean
                )?);
            }
        }
        check()?;
        let front = domain.front(&measured)?;
        report["measured_front"] = json!(front);
        report["predicted_front"] = json!(predicted);
        let mut confirmed = vec![];
        if let Some(c) = &s.confirmation {
            progress("Checking candidate responses with the evaluator");
            let mut candidates = if s.surrogate && s.optimization.is_some() {
                predicted
            } else {
                front.clone()
            };
            candidates.sort_by(|a, b| {
                a.outputs[&p.objectives[0].output].total_cmp(&b.outputs[&p.objectives[0].output])
            });
            let mut seen = std::collections::BTreeSet::new();
            candidates.retain(|row| seen.insert(location(&row.point)));
            let take = c.count.min(candidates.len());
            let mut confirmations = vec![];
            for i in 0..take {
                let idx = if take > 1 {
                    i * (candidates.len() - 1) / (take - 1)
                } else {
                    candidates.len() / 2
                };
                let r = &candidates[idx];
                let row = self
                    .measure(domain, r.point.clone(), c.fidelity.as_ref())?
                    .solution;
                let error = p
                    .objectives
                    .iter()
                    .map(|o| (row.outputs[&o.output] - r.outputs[&o.output]).abs())
                    .fold(0., f64::max);
                ensure!(error.is_finite(), "confirmation error overflow");
                if let Some(t) = s.validation.as_ref().and_then(|v| v.max_abs_error) {
                    accepted &= error <= t;
                }
                accepted &= row.feasible;
                confirmations
                    .push(json!({"index":i+1,"reference":r,"evaluated":row,"max_abs_error":error}));
                confirmed.push(row);
            }
            accepted &= take == c.count;
            report["confirmation"] = json!(confirmations);
            report["confirmed_front"] = json!(domain.front(&confirmed)?);
        }
        if s.validation.as_ref().and_then(|v| v.require_feasible) == Some(true) {
            accepted &= if s.confirmation.is_some() {
                confirmed.iter().any(|r| r.feasible)
            } else {
                !front.is_empty()
            };
        }
        check()?;
        report["evaluations"] = json!(self.requests);
        report["cache_hits"] = json!(self.hits);
        report["external_launches"] = json!(if self.solver.is_some() {
            self.requests - self.hits
        } else {
            0
        });
        report["accepted"] = json!(accepted);
        Ok((json!({"kind":"workflow","report":report}), accepted))
    }
}
