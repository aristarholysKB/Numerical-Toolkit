use super::*;
use ntk_sampling::Design;
use ntk_surrogate::hierarchy::Method as Model;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Optimizer {
    Brent,
    Lbfgsb,
    Powell,
    Nsga2,
    Screening,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Strategy {
    pub expected_seconds: Option<f64>,
    pub smooth: Option<bool>,
    pub derivatives: bool,
    pub noise: f64,
    pub design: Option<Design>,
    pub optimizer: Option<Optimizer>,
    pub model: Option<Model>,
    pub acquisition: Option<AcquisitionFunction>,
}

#[derive(Serialize)]
pub struct ResourceManager {
    pub available_cpus: usize,
    pub prediction_workers: usize,
    pub reserved_evaluations: usize,
}
impl ResourceManager {
    pub(super) fn pool(&self) -> Result<rayon::ThreadPool> {
        Ok(rayon::ThreadPoolBuilder::new()
            .num_threads(self.prediction_workers)
            .build()?)
    }
}
#[derive(Serialize)]
pub(super) struct Plan {
    pub design: Design,
    pub optimizer: Optimizer,
    pub model: Model,
    pub acquisition: AcquisitionFunction,
    pub resources: ResourceManager,
    reasons: BTreeMap<&'static str, &'static str>,
}

impl Experiment {
    fn validate_problem(&self, domain: &Domain, solver: Option<&BatchSolver>) -> Result<()> {
        domain.validate_domain()?;
        let p = &self.problem;
        ensure!(
            p.parameters.len() <= 100
                && p.observables.len() <= 64
                && p.parameters
                    .iter()
                    .all(|(k, v)| !k.trim().is_empty() && !v.unit.trim().is_empty())
                && p.observables
                    .iter()
                    .all(|(k, u)| !k.trim().is_empty() && !u.trim().is_empty())
                && p.objectives
                    .iter()
                    .all(|o| p.observables.contains_key(&o.output))
                && p.constraints
                    .iter()
                    .all(|c| p.observables.contains_key(&c.output)
                        && c.lower.is_none_or(f64::is_finite)
                        && c.upper.is_none_or(f64::is_finite)),
            "invalid or missing named parameters, units or observables"
        );
        let high = self
            .stages
            .confirmation
            .as_ref()
            .and_then(|c| c.fidelity.as_ref());
        match (p.evaluator, solver) {
            (Evaluator::External, Some(s)) => {
                let profile = s.profile();
                ensure!(
                    p.parameters.keys().eq(profile.inputs.keys())
                        && p.parameters
                            .iter()
                            .all(|(k, v)| profile.inputs[k] == v.unit)
                        && p.observables
                            .iter()
                            .all(|(k, u)| profile.outputs.get(k) == Some(u)),
                    "profile names or units differ from workflow"
                );
                let center = p
                    .parameters
                    .iter()
                    .map(|(k, v)| (k.clone(), v.bounds[0] + (v.bounds[1] - v.bounds[0]) / 2.))
                    .collect::<Point>();
                p.request(s, center.clone(), p.fidelity.as_ref())?;
                if let Some(level) = high {
                    p.request(s, center, Some(level))?;
                }
            }
            (Evaluator::External, None) | (_, Some(_)) => {
                anyhow::bail!("only external workflows require a solver profile")
            }
            (e, None) => {
                ensure!(
                    p.fidelity.is_none()
                        && high.is_none()
                        && p.parameters.values().all(|v| v.unit == "1")
                        && p.observables.values().all(|u| u == "1"),
                    "analytic benchmarks are dimensionless and have no fidelity settings"
                );
                ensure!(
                    match e {
                        Evaluator::Sphere =>
                            p.observables.len() == 1 && p.observables.contains_key("y"),
                        _ =>
                            p.parameters.len() == 1
                                && p.parameters.contains_key("x")
                                && p.observables
                                    .keys()
                                    .all(|k| matches!(k.as_str(), "f1" | "f2" | "position")),
                    },
                    "invalid analytic benchmark names"
                );
            }
        }
        for point in &self.points {
            p.check_point(point)?;
        }
        for r in &self.observations {
            p.check_point(&r.point)?;
            ensure!(
                p.observables.keys().eq(r.outputs.keys())
                    && r.outputs.values().all(|v| v.is_finite())
                    && r.seconds.is_none_or(|s| s.is_finite() && s > 0.),
                "invalid supplied observation"
            );
        }
        Ok(())
    }
    pub(super) fn plan(&self, domain: &Domain, solver: Option<&BatchSolver>) -> Result<Plan> {
        self.validate_problem(domain, solver)?;
        let (s, p, b, a) = (&self.stages, &self.problem, &self.budget, &self.strategy);
        let dim = p.parameters.len();
        let multiple = p.objectives.len() > 1;
        let constrained = !p.constraints.is_empty();
        let confirmation = s.confirmation.as_ref().map(|v| v.count);
        let n = s.optimization.unwrap_or(0);
        ensure!(
            b.max_evaluations <= 100_000
                && b.max_wall_ms != Some(0)
                && b.max_workers.is_none_or(|v| (1..=64).contains(&v))
                && a.expected_seconds.is_none_or(|v| v.is_finite() && v > 0.)
                && a.noise.is_finite()
                && a.noise >= 0.
                && self.points.len() <= 4096
                && self.observations.len() <= 4096
                && [
                    s.design,
                    s.sensitivity,
                    s.adaptive,
                    s.optimization,
                    s.uncertainty,
                    confirmation
                ]
                .into_iter()
                .flatten()
                .all(|n| (1..=100_000).contains(&n))
                && s.sensitivity.is_none_or(|v| v >= 2),
            "invalid stage count, cost, noise or budget"
        );
        let points = s.design.unwrap_or(0) + self.points.len();
        let measured = if s.evaluate { points } else { 0 };
        let train = measured + self.observations.len();
        let required = s.sensitivity.unwrap_or(0) * (dim + 1)
            + measured
            + s.adaptive.unwrap_or(0)
            + confirmation.unwrap_or(0)
            + if s.surrogate {
                0
            } else {
                n + s.uncertainty.unwrap_or(0)
            };
        ensure!(
            required <= b.max_evaluations,
            "workflow reserves {required} evaluations, exceeding the budget"
        );
        ensure!(
            points <= 4096
                && (!s.evaluate || points > 0)
                && (s.adaptive.is_none() || s.surrogate)
                && (!s.surrogate || (train >= 4 && train + s.adaptive.unwrap_or(0) <= 4096))
                && (confirmation.is_none() || train + n > 0),
            "incompatible stages or insufficient training rows"
        );
        if let Some(v) = &s.validation {
            ensure!(
                v.max_cv_rmse
                    .is_none_or(|t| t.is_finite() && t >= 0. && s.surrogate)
                    && v.max_abs_error
                        .is_none_or(|t| t.is_finite() && t >= 0. && confirmation.is_some())
                    && (!v.require_feasible.unwrap_or(false) || train + n > 0),
                "validation policy requires the corresponding stages"
            );
        }
        let available_cpus = ntk_adapters::batch::hardware::worker_limit().max(1);
        let prediction_workers = if s.surrogate {
            available_cpus
                .min(b.max_workers.unwrap_or(8))
                .min(s.uncertainty.unwrap_or(1))
        } else {
            1
        };
        let resources = ResourceManager {
            available_cpus,
            prediction_workers,
            reserved_evaluations: required,
        };
        let mut reasons = BTreeMap::new();
        let (design, why) = if let Some(mode) = a.design {
            (mode, "manual")
        } else if dim <= 16 && points >= 8 {
            (
                Design::Sobol,
                "at least eight design points in up to sixteen dimensions",
            )
        } else {
            (
                Design::LatinHypercube,
                "stratify short or high-dimensional designs",
            )
        };
        reasons.insert("design", why);
        let smooth = a
            .smooth
            .unwrap_or(!matches!(p.evaluator, Evaluator::External))
            && a.noise == 0.;
        let (optimizer, why) = if let Some(mode) = a.optimizer {
            (mode, "manual")
        } else if multiple {
            (
                Optimizer::Nsga2,
                "multiple objectives require Pareto ranking",
            )
        } else if constrained || !smooth || n < 4 {
            (
                Optimizer::Screening,
                "constraints, roughness, noise or a short search budget",
            )
        } else if dim == 1 {
            (Optimizer::Brent, "smooth scalar interval")
        } else if a.derivatives && n >= 2 * dim + 2 {
            (
                Optimizer::Lbfgsb,
                "differentiable response with budget for finite differences",
            )
        } else {
            (Optimizer::Powell, "smooth box without a gradient budget")
        };
        reasons.insert("optimizer", why);
        if n > 0 {
            ensure!(
                match optimizer {
                    Optimizer::Nsga2 => multiple && n >= 4,
                    Optimizer::Screening => n <= 4096,
                    Optimizer::Brent => !multiple && !constrained && dim == 1,
                    _ => !multiple && !constrained,
                },
                "optimizer cannot handle this problem or budget"
            );
        }
        let (model, why) = if let Some(m) = a.model {
            (m, "manual")
        } else if !smooth && train >= 16 {
            (
                Model::Local,
                "local fit for rough responses with sufficient data",
            )
        } else {
            (Model::Global, "global GP for smooth or small data")
        };
        ensure!(
            !matches!(model, Model::Multifidelity),
            "use fidelity_gp for paired training levels"
        );
        reasons.insert("model", why);
        let seconds = a
            .expected_seconds
            .or_else(|| p.fidelity.as_ref()?.expected_seconds);
        let (acquisition, why) = if let Some(m) = a.acquisition {
            (m, "manual")
        } else if seconds.is_some_and(|t| t >= 1.) {
            (
                AcquisitionFunction::Hybrid {
                    weights: [1., 0., 1., 1.],
                    alpha: 1.,
                    epsilon: 1e-8,
                },
                "expected cost at least one second, rank per estimated cost",
            )
        } else if !smooth {
            (
                AcquisitionFunction::MaxVariance,
                "explore uncertainty for rough or noisy responses",
            )
        } else {
            (
                AcquisitionFunction::ExpectedImprovement,
                "improve the feasible incumbent",
            )
        };
        acquisition.validate()?;
        reasons.insert("acquisition", why);
        reasons.insert(
            "workers",
            "uniform risk predictions limited by draws, CPU quota and worker budget",
        );
        Ok(Plan {
            design,
            optimizer,
            model,
            acquisition,
            resources,
            reasons,
        })
    }
}
