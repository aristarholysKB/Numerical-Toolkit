//! Public experiment specification shared by native, CLI, GUI and SDK callers.
//! All settings use the same units as their named adapter inputs and outputs.
mod engine;
mod strategy;
#[cfg(test)]
mod tests;
use super::*;
pub use ntk_core::{fidelity::FidelityLevel, Solver};
pub use ntk_optimize::pareto::{Constraint, Objective};
use ntk_optimize::pareto::{Problem as Domain, Solution, Variable};
pub use ntk_surrogate::{
    acquisition::Acquisition as AcquisitionFunction, hierarchy::Hierarchy as SurrogateModel,
};
use serde::Serialize;
use std::time::{Duration, Instant};
pub use strategy::{Optimizer, ResourceManager, Strategy};

pub type Point = BTreeMap<String, f64>;
/// Unit of a named scalar response, including "1" for dimensionless values.
pub type Observable = String;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    pub bounds: [f64; 2],
    pub unit: String,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Evaluator {
    Sphere,
    Schaffer,
    External,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Problem {
    pub parameters: BTreeMap<String, Parameter>,
    pub observables: BTreeMap<String, Observable>,
    pub objectives: Vec<Objective>,
    #[serde(default)]
    pub constraints: Vec<Constraint>,
    pub evaluator: Evaluator,
    pub fidelity: Option<FidelityLevel>,
}
impl Problem {
    fn domain(&self) -> Domain {
        Domain {
            variables: self
                .parameters
                .iter()
                .map(|(k, p)| {
                    (
                        k.clone(),
                        Variable {
                            bounds: p.bounds,
                            integer: false,
                        },
                    )
                })
                .collect(),
            objectives: self.objectives.clone(),
            constraints: self.constraints.clone(),
        }
    }
    fn point(&self, x: &[f64]) -> Point {
        self.parameters
            .keys()
            .cloned()
            .zip(x.iter().copied())
            .collect()
    }
    fn check_point(&self, point: &Point) -> Result<()> {
        ensure!(
            self.parameters.keys().eq(point.keys())
                && point.iter().all(|(k, v)| {
                    let [lo, hi] = self.parameters[k].bounds;
                    (lo..=hi).contains(v)
                }),
            "point outside the declared parameter domain"
        );
        Ok(())
    }
    fn request(
        &self,
        solver: &BatchSolver,
        point: Point,
        level: Option<&FidelityLevel>,
    ) -> Result<ntk_core::EvaluationRequest> {
        let mut r = solver.request(point)?;
        if let Some(level) = level {
            r.study = json!({"fidelity":level});
        }
        r.requested_outputs = self.observables.keys().cloned().collect();
        solver.validate(&r)?;
        Ok(r)
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ComputationalBudget {
    pub max_evaluations: usize,
    pub max_wall_ms: Option<u64>,
    pub max_workers: Option<usize>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationPolicy {
    pub max_cv_rmse: Option<f64>,
    pub max_abs_error: Option<f64>,
    pub require_feasible: Option<bool>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    pub count: usize,
    pub fidelity: Option<FidelityLevel>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stages {
    pub validation: Option<ValidationPolicy>,
    /// Number of four-level Morris trajectories.
    pub sensitivity: Option<usize>,
    pub design: Option<usize>,
    pub evaluate: bool,
    pub surrogate: bool,
    pub adaptive: Option<usize>,
    pub optimization: Option<usize>,
    pub uncertainty: Option<usize>,
    pub confirmation: Option<Confirmation>,
    /// Local project name for optional persistent reports.
    pub reporting: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Datum {
    pub point: Point,
    pub outputs: Point,
    pub seconds: Option<f64>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Experiment {
    pub problem: Problem,
    pub seed: u64,
    pub budget: ComputationalBudget,
    pub stages: Stages,
    #[serde(default)]
    pub strategy: Strategy,
    #[serde(default)]
    pub points: Vec<Point>,
    #[serde(default)]
    pub observations: Vec<Datum>,
}

impl Experiment {
    /// Returns the same report envelope and acceptance flag as the study dispatcher.
    /// Use the flag to distinguish completed computation from a passed validation gate.
    pub fn run(
        &self,
        workspace: &Path,
        profile: Option<&Path>,
        cancel: Arc<AtomicBool>,
        progress: &dyn Fn(&str),
    ) -> Result<(Value, bool)> {
        if let Some(project) = &self.stages.reporting {
            // Let the project service own provenance and rendering. Run the numeric job exactly once.
            let mut study = serde_json::to_value(self)?;
            study["kind"] = json!("workflow");
            study["stages"]["reporting"] = Value::Null;
            let wrapper = json!({"kind":"project","project":project,"action":{"kind":"run","study":study,
                "title":"Numerical workflow","tags":["workflow"]}});
            let (entry, ok) =
                super::execute_with_progress(wrapper, workspace, profile, cancel, progress)?;
            let info = &entry["report"];
            let mut result = info
                .pointer("/entry/record/result")
                .context("missing project result")?
                .clone();
            result["report"]["project"] = json!({"id":info["entry"]["id"],"directory":info["directory"],"artifacts":info["artifacts"]});
            return Ok((result, ok));
        }
        let deadline = self
            .budget
            .max_wall_ms
            .map(|ms| {
                Instant::now()
                    .checked_add(Duration::from_millis(ms))
                    .context("wall budget out of range")
            })
            .transpose()?;
        let check = || {
            ensure!(!cancel.load(Ordering::Relaxed), "workflow cancelled");
            ensure!(
                deadline.is_none_or(|end| Instant::now() < end),
                "workflow wall budget exhausted"
            );
            Ok(())
        };
        check()?;
        let mut solver = profile
            .map(|p| BatchSolver::open(p, workspace, cancel.clone()))
            .transpose()?;
        if let Some(s) = &mut solver {
            s.set_deadline(deadline);
        }
        let domain = self.problem.domain();
        let plan = self.plan(&domain, solver.as_ref())?;
        let mut run = engine::ExecutionBackend::new(self, solver, &check);
        run.execute(&domain, &plan, progress)
    }
}
