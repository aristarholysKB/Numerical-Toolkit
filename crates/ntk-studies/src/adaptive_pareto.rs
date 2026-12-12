//! Sequential verification of surrogate proposals. Never let a predicted objective enter the measured set.
use super::*;
use ntk_optimize::pareto::{nsga2, Problem, Solution};
use ntk_optimize::Goal;
use ntk_sampling::{design, Design};
use ntk_surrogate::{
    acquisition::{Acquisition, Candidate, Constraint, Request},
    bayes::improvement,
    hierarchy::{Hierarchy, Options as HierarchyOptions},
    Sample,
};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    problem: Problem,
    seed: u64,
    initial: usize,
    population: usize,
    surrogate_evaluations: usize,
    budget: Budget,
    benchmark: Option<String>,
    #[serde(default)]
    acquisition: Acquisition,
    #[serde(default)]
    options: HierarchyOptions,
    min_distance: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Budget {
    max_evaluations: usize,
    max_wall_ms: Option<u64>,
    max_memory_mib: Option<u64>,
    max_concurrent_jobs: Option<usize>,
    target_accuracy: Option<f64>,
    target_uncertainty: Option<f64>,
    target_improvement: Option<f64>,
}

type Point = BTreeMap<String, f64>;

pub(super) struct Observation {
    pub(super) solution: Solution,
    pub(super) cold_seconds: f64,
}

pub(super) fn samples(rows: &[Observation], key: &str) -> Vec<Sample> {
    rows.iter()
        .map(|r| Sample {
            point: r.solution.point.values().copied().collect(),
            value: r.solution.outputs[key],
        })
        .collect()
}

pub(super) fn distance(x: &[f64], row: &Observation, bounds: &[[f64; 2]]) -> f64 {
    x.iter()
        .zip(row.solution.point.values())
        .zip(bounds)
        .map(|((v, r), [lo, hi])| ((v - r) / (hi - lo)).powi(2))
        .sum::<f64>()
        .sqrt()
}

pub(super) fn cost(point: &[f64], rows: &[Observation], bounds: &[[f64; 2]]) -> f64 {
    let (sum, weights) = rows.iter().fold((0., 0.), |(sum, weights), r| {
        let w = 1. / distance(point, r, bounds).max(1e-8);
        (sum + w * r.cold_seconds, weights + w)
    });
    sum / weights
}

struct Decision {
    point: Option<Point>,
    stop: &'static str,
    evidence: Value,
}

impl Job {
    fn validate(&self, solver: Option<&BatchSolver>) -> Result<()> {
        self.problem
            .validate(self.population, self.surrogate_evaluations)?;
        self.acquisition.validate()?;
        let budget = &self.budget;
        ensure!(
            self.initial >= 4
                && self.initial <= budget.max_evaluations
                && budget.max_evaluations <= 4096
                && self.surrogate_evaluations <= 100_000
                && budget.max_wall_ms != Some(0)
                && budget.max_concurrent_jobs != Some(0)
                && self.min_distance.is_none_or(|x| x.is_finite() && x >= 0.)
                && [
                    budget.target_accuracy,
                    budget.target_uncertainty,
                    budget.target_improvement
                ]
                .into_iter()
                .flatten()
                .all(|v| v >= 0. && v.is_finite()),
            "invalid adaptive budget"
        );
        ensure!(
            !self.options.methods.is_empty()
                && self.options.folds >= 2
                && self.options.max_depth <= 3,
            "invalid surrogate options"
        );
        ensure!(
            self.problem.variables.values().all(|v| !v.integer),
            "adaptive Pareto currently requires continuous variables"
        );
        let keys = self.output_names();
        if let Some(mib) = budget.max_memory_mib {
            let bytes = budget
                .max_evaluations
                .saturating_pow(2)
                .saturating_mul(16)
                .saturating_mul(keys.len().saturating_add(2));
            let pool_bytes = self
                .surrogate_evaluations
                .saturating_add(self.population)
                .saturating_mul(self.problem.variables.len() + keys.len() + 8)
                .saturating_mul(64);
            let estimate = (bytes.saturating_add(pool_bytes) as u64).div_ceil(1 << 20);
            let external = if let Some(s) = solver {
                ensure!(
                    cfg!(target_os = "linux"),
                    "solver memory limits require Linux"
                );
                s.profile()
                    .limits
                    .as_ref()
                    .and_then(|l| l.memory_mib)
                    .context("set profile limits.memory_mib for external memory budgets")?
            } else {
                0
            };
            ensure!(
                mib > 0 && estimate.saturating_add(external) <= mib,
                "surrogate, candidate pool and external memory reservation exceeds limit"
            );
        }
        if let Some(s) = solver {
            ensure!(
                self.benchmark.is_none()
                    && self.problem.variables.keys().eq(s.profile().inputs.keys())
                    && keys.iter().all(|&k| s.profile().outputs.contains_key(k)),
                "profile inputs or required outputs do not match the adaptive problem"
            );
        } else {
            ensure!(
                self.benchmark.as_deref() == Some("schaffer")
                    && self.problem.variables.len() == 1
                    && self.problem.variables.contains_key("x")
                    && keys.iter().all(|k| matches!(*k, "f1" | "f2" | "position")),
                "provide an external profile or the schaffer benchmark"
            );
        }
        Ok(())
    }

    fn output_names(&self) -> BTreeSet<&str> {
        self.problem
            .objectives
            .iter()
            .map(|o| o.output.as_str())
            .chain(self.problem.constraints.iter().map(|c| c.output.as_str()))
            .collect()
    }

    fn point(&self, coords: &[f64]) -> Point {
        self.problem
            .variables
            .keys()
            .cloned()
            .zip(coords.iter().copied())
            .collect()
    }

    fn propose(
        &self,
        rows: &[Observation],
        bounds: &[[f64; 2]],
        check: impl Fn() -> Result<()>,
    ) -> Result<Decision> {
        let mut models = BTreeMap::new();
        for key in self.output_names() {
            models.insert(
                key,
                Hierarchy::fit(&samples(rows, key), &[], &self.options, &check)?,
            );
        }
        let round = rows.len() - self.initial;
        let seed = self.seed.wrapping_add(round as u64).wrapping_add(1);
        let mut pool = Vec::new();
        let predicted = nsga2(
            &self.problem,
            self.population,
            self.surrogate_evaluations,
            seed,
            |p| {
                check()?;
                let x = p.values().copied().collect::<Vec<_>>();
                let outputs = models
                    .iter()
                    .map(|(&k, gp)| Ok((k.to_owned(), gp.predict(&x)?.mean)))
                    .collect::<Result<Point>>()?;
                pool.push(x);
                Ok(outputs)
            },
        )?;
        // Off-front Latin points preserve exploration when the predicted front is very narrow.
        pool.extend(design(
            Design::LatinHypercube,
            bounds,
            self.population,
            Some(seed),
        )?);
        pool.sort_by(|x, y| {
            x.iter()
                .zip(y)
                .map(|(a, b)| a.total_cmp(b))
                .find(|v| !v.is_eq())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        pool.dedup();
        let separation = self.min_distance.unwrap_or(1e-8);
        pool.retain(|p| {
            rows.iter().all(|r| {
                let d = distance(p, r, bounds);
                d > 0. && d >= separation
            })
        });
        let goal = &self.problem.objectives[round % self.problem.objectives.len()];
        let gp = &models[goal.output.as_str()];
        let sign = if matches!(goal.goal, Goal::Minimize) {
            -1.
        } else {
            1.
        };
        let incumbent = rows
            .iter()
            .filter(|r| r.solution.feasible)
            .map(|r| sign * r.solution.outputs[&goal.output])
            .reduce(f64::max);
        let mut peak_sd = 0_f64;
        let mut peak_ei = 0_f64;
        for x in &pool {
            let p = gp.predict(x)?;
            peak_sd = peak_sd.max(p.std_dev);
            if let Some(best) = incumbent {
                peak_ei = peak_ei.max(improvement(sign * p.mean, p.std_dev, best));
            }
        }
        let mut evidence = json!({"trained_on":rows.len(),"objective":goal.output,"cv_rmse":gp.cv_rmse,
            "candidate_max_std_dev":peak_sd,"candidate_max_ei":incumbent.map(|_|peak_ei),
            "predicted_front":predicted.front,"surrogate_evaluations":predicted.evaluations,"selected_model":gp.selected});
        let stop = if pool.is_empty() {
            Some("no_distinct_candidate")
        } else if incumbent.is_none() {
            None
        } else if self.budget.target_accuracy.is_some_and(|t| gp.cv_rmse <= t) {
            Some("target_accuracy")
        } else if self.budget.target_uncertainty.is_some_and(|t| peak_sd <= t) {
            Some("target_uncertainty")
        } else if self.budget.target_improvement.is_some_and(|t| peak_ei <= t) {
            Some("target_improvement")
        } else {
            None
        };
        if let Some(stop) = stop {
            return Ok(Decision {
                point: None,
                stop,
                evidence,
            });
        }
        let request = Request {
            samples: samples(rows, &goal.output),
            bounds: bounds.to_vec(),
            candidates: pool
                .into_iter()
                .map(|point| Candidate {
                    cost: cost(&point, rows, bounds),
                    point,
                })
                .collect(),
            constraints: self
                .problem
                .constraints
                .iter()
                .map(|c| Constraint {
                    samples: samples(rows, &c.output),
                    lower: c.lower,
                    upper: c.upper,
                })
                .collect(),
            acquisition: self.acquisition,
            goal: goal.goal,
            design: None,
            candidate_count: None,
            seed: None,
            beta: None,
            batch: None,
            min_distance: Some(separation),
            trust_box: None,
            options: Some(self.options.clone()),
        };
        let proposals = request.rank(Some(gp), &check)?;
        let selected = proposals.first().context("missing adaptive proposal")?;
        evidence["proposal"] = json!(selected);
        Ok(Decision {
            point: Some(self.point(&selected.point)),
            stop: "",
            evidence,
        })
    }

    pub(super) fn run(
        &self,
        workspace: &Path,
        profile: Option<&Path>,
        cancel: Arc<AtomicBool>,
        progress: &dyn Fn(&str),
    ) -> Result<(Value, bool)> {
        let start = Instant::now();
        let deadline = self
            .budget
            .max_wall_ms
            .map(|ms| {
                start
                    .checked_add(Duration::from_millis(ms))
                    .context("wall budget out of range")
            })
            .transpose()?;
        let mut solver = profile
            .map(|p| BatchSolver::open(p, workspace, cancel.clone()))
            .transpose()?;
        self.validate(solver.as_ref())?;
        if let Some(s) = &mut solver {
            s.set_deadline(deadline);
        }
        let timed_out = || deadline.is_some_and(|end| Instant::now() >= end);
        let check = || {
            ensure!(
                !cancel.load(Ordering::Relaxed) && !timed_out(),
                "adaptive study interrupted"
            );
            Ok(())
        };
        let bounds = self
            .problem
            .variables
            .values()
            .map(|v| v.bounds)
            .collect::<Vec<_>>();
        let design = design(
            Design::LatinHypercube,
            &bounds,
            self.initial,
            Some(self.seed),
        )?;
        ensure!(
            design
                .iter()
                .enumerate()
                .all(|(i, x)| !design[..i].contains(x)),
            "initial design collapsed to duplicate points"
        );
        let mut rows = Vec::new();
        let mut decisions = Vec::new();
        let mut attempts = Vec::new();
        let mut hits = 0;
        let mut launched = 0;
        let mut failure = None;
        let stop = loop {
            if cancel.load(Ordering::Relaxed) {
                break "cancelled";
            }
            if timed_out() {
                break "max_wall_ms";
            }
            if rows.len() == self.budget.max_evaluations {
                break "max_evaluations";
            }
            let point = if let Some(x) = design.get(rows.len()) {
                self.point(x)
            } else {
                let decision = match self.propose(&rows, &bounds, check) {
                    Err(_) if timed_out() => break "max_wall_ms",
                    Err(_) if cancel.load(Ordering::Relaxed) => break "cancelled",
                    other => other?,
                };
                decisions.push(decision.evidence);
                let Some(point) = decision.point else {
                    break decision.stop;
                };
                point
            };
            if timed_out() {
                break "max_wall_ms";
            }
            progress(&format!(
                "Verifying design point {}/{}",
                rows.len() + 1,
                self.budget.max_evaluations
            ));
            let tick = Instant::now();
            let (outputs, cost, source) = if let Some(s) = &mut solver {
                let request = s.request(point.clone())?;
                match s.evaluate(&request) {
                    Ok(value) => {
                        let hit = value.metadata.get("cache").is_some_and(|v| v == "hit");
                        hits += usize::from(hit);
                        launched += usize::from(!hit);
                        let cold = value
                            .metadata
                            .get("source_elapsed_ms")
                            .and_then(|v| v.parse::<u64>().ok())
                            .unwrap_or(value.elapsed_ms);
                        (
                            value
                                .outputs
                                .into_iter()
                                .map(|(k, q)| (k, q.value))
                                .collect(),
                            cold.max(1) as f64 / 1000.,
                            if hit { "cache" } else { "solver" },
                        )
                    }
                    Err(e) => {
                        failure = Some(e.to_string());
                        attempts.push(json!({"point":point,"source":"failed_attempt","wall_seconds":tick.elapsed().as_secs_f64()}));
                        break if timed_out() {
                            "max_wall_ms"
                        } else if cancel.load(Ordering::Relaxed) {
                            "cancelled"
                        } else {
                            "solver_error"
                        };
                    }
                }
            } else {
                let x = point["x"];
                (super::pareto::schaffer(x), 1. + x.abs(), "analytic")
            };
            attempts.push(
                json!({"point":point,"source":source,"cost_model_value":cost,
                "wall_seconds":tick.elapsed().as_secs_f64()}),
            );
            rows.push(Observation {
                solution: self.problem.assess(point, outputs)?,
                cold_seconds: cost,
            });
        };
        let confirmed = rows.into_iter().map(|r| r.solution).collect::<Vec<_>>();
        let front = self.problem.front(&confirmed)?;
        let complete =
            !front.is_empty() && failure.is_none() && !matches!(stop, "cancelled" | "max_wall_ms");
        let report = json!({"stop":stop,"confirmed_front":front,"observations":confirmed,"rounds":decisions,
            "attempts":attempts,"successful_solver_calls":launched,"cache_hits":hits,"failure":failure,
            "cost_unit":if solver.is_some() {"seconds"} else {"synthetic_work"},
            "wall_seconds":start.elapsed().as_secs_f64()});
        Ok((json!({"kind":"adaptive_pareto","report":report}), complete))
    }
}
