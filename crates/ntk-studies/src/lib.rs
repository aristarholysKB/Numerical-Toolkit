//! Run numerical studies using tabulated data or a configured batch connection.
#![forbid(unsafe_code)]
mod adaptive_pareto;
mod advanced;
mod comparison;
pub mod curve;
mod discover;
mod inverse;
mod mesh;
mod operating;
mod pareto;
mod prediction;
pub mod project;
mod surrogate;
mod uncertainty;
pub mod workflow;
use anyhow::{ensure, Context, Result};
use ntk_adapters::batch::BatchSolver;
use ntk_core::Solver;
use ntk_optimize::{Method, Options};

use rayon::prelude::*;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock,
    },
};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Study {
    Workflow(Box<workflow::Experiment>),
    Project(Box<project::Job>),
    MeshConvergence(Box<mesh::Job>),
    RefineMesh {
        request: ntk_convergence::mesh::Refinement,
    },
    Discover(Box<discover::Job>),
    Calibrate(Box<inverse::Job>),
    Uncertainty(Box<uncertainty::Job>),
    AdaptivePareto(Box<adaptive_pareto::Job>),
    OperatingPoint(Box<operating::Job>),
    Compare1d(Box<comparison::Job>),
    CurveFit(Box<curve::Job>),
    AdaptLineMesh {
        request: ntk_core::mesh::AdaptMesh,
    },
    FidelityGp(Box<ntk_surrogate::fidelity::Job>),
    Recommend(Box<ntk_surrogate::acquisition::Request>),
    Nsga2(Box<pareto::Job>),
    Ahgp(Box<surrogate::Job>),
    GaussianProcess {
        #[serde(default)]
        prediction: prediction::Policy,
        samples: Vec<ntk_surrogate::Sample>,
        kernel: ntk_surrogate::Kernel,
        #[serde(default)]
        shape: ntk_surrogate::Covariance,
        #[serde(default)]
        trend: ntk_surrogate::Trend,
        #[serde(default)]
        updates: Vec<ntk_surrogate::Sample>,
        queries: Vec<Vec<f64>>,
    },
    BayesianOptimize {
        bounds: BTreeMap<String, [f64; 2]>,
        quantity: String,
        options: ntk_surrogate::bayes::Options,
    },
    MultiFidelityOptimize {
        bounds: BTreeMap<String, [f64; 2]>,
        quantity: String,
        options: ntk_surrogate::bayes::Options,
        low_profile: PathBuf,
        rho: f64,
        #[serde(default = "one")]
        workers: usize,
    },
    Morris {
        bounds: BTreeMap<String, [f64; 2]>,
        quantity: String,
        trajectories: usize,
        levels: usize,
        seed: u64,
        max_evaluations: usize,
        #[serde(default = "one")]
        workers: usize,
    },
    SobolIndices {
        bounds: BTreeMap<String, [f64; 2]>,
        quantity: String,
        base_points: usize,
        max_evaluations: usize,
        #[serde(default = "one")]
        workers: usize,
    },
    Integrate {
        method: ntk_integration::Method,
        nodes: Vec<[f64; 2]>,
    },
    Optimize {
        method: Method,
        bounds: BTreeMap<String, [f64; 2]>,
        start: Option<BTreeMap<String, f64>>,
        quantity: String,
        #[serde(default)]
        options: Options,
    },
    Uniform {
        bounds: [f64; 2],
        points: usize,
        quantity: String,
        #[serde(default = "one")]
        workers: usize,
    },
    Adaptive {
        bounds: [f64; 2],
        initial_points: usize,
        abs_tol: f64,
        rel_tol: f64,
        max_evaluations: usize,
        quantity: String,
    },
    Design {
        method: ntk_sampling::Design,
        bounds: BTreeMap<String, [f64; 2]>,
        points: usize,
        seed: Option<u64>,
        quantity: String,
        #[serde(default = "one")]
        workers: usize,
    },
    Approximate {
        fit: ntk_interpolation::Fit,
        nodes: Vec<[f64; 2]>,
        queries: Vec<f64>,
    },
    Sensitivity {
        samples: Vec<[f64; 2]>,
    },
    Interpolate {
        method: ntk_interpolation::Method,
        nodes: Vec<[f64; 2]>,
        queries: Vec<f64>,
    },
    Convergence {
        levels: Vec<[f64; 2]>,
        #[serde(default = "order_tolerance")]
        order_tolerance: f64,
        #[serde(default = "safety")]
        safety_factor: f64,
    },
}
fn order_tolerance() -> f64 {
    0.1
}
fn one() -> usize {
    1
}
fn safety() -> f64 {
    1.25
}
fn evaluate(
    solver: &mut BatchSolver,
    names: &[String],
    coordinates: &[f64],
    output: &str,
) -> Result<f64> {
    let p = names
        .iter()
        .cloned()
        .zip(coordinates.iter().copied())
        .collect();
    let mut request = solver.request(p)?;
    request.requested_outputs = vec![output.to_owned()];
    Ok(solver.evaluate(&request)?.outputs[output].value)
}
struct Connection<'a> {
    profile: &'a Path,
    workspace: &'a Path,
    cancel: Arc<AtomicBool>,
}
fn sample_design(
    solver: &mut BatchSolver,
    connection: &Connection,
    points: &[Vec<f64>],
    workers: usize,
    quantity: &str,
) -> Result<Vec<ntk_optimize::Observation>> {
    ensure!(
        (1..=64).contains(&workers),
        "workers must be between 1 and 64"
    );
    let names: Vec<_> = solver.profile().inputs.keys().cloned().collect();
    let measure =
        |s: &mut BatchSolver, chunk: &[Vec<f64>]| -> Result<Vec<ntk_optimize::Observation>> {
            chunk
                .iter()
                .map(|p| {
                    Ok(ntk_optimize::Observation {
                        value: evaluate(s, &names, p, quantity)?,
                        point: p.clone(),
                    })
                })
                .collect()
        };
    if workers == 1 {
        return measure(solver, points);
    }
    let n = workers.min(points.len());
    let identity = solver.identity().to_owned();
    let first_error = OnceLock::new();
    let pool = rayon::ThreadPoolBuilder::new().num_threads(n).build()?;
    // Each chunk owns its external adapter/SQLite connection. Indexed collection
    // restores input order even if processes finish in a different order.
    let chunks: Vec<Vec<ntk_optimize::Observation>> = pool.install(|| {
        points
            .par_chunks(points.len().div_ceil(n))
            .map(|chunk| {
                let run = || -> Result<Vec<ntk_optimize::Observation>> {
                    let mut s = BatchSolver::open(
                        connection.profile,
                        connection.workspace,
                        connection.cancel.clone(),
                    )?;
                    ensure!(
                        s.identity() == identity,
                        "profile changed before worker start"
                    );
                    measure(&mut s, chunk)
                };
                match run() {
                    Ok(rows) => rows,
                    Err(e) => {
                        first_error.get_or_init(|| e);
                        connection.cancel.store(true, Ordering::Relaxed);
                        vec![]
                    }
                }
            })
            .collect()
    });
    if let Some(e) = first_error.into_inner() {
        return Err(e);
    }
    Ok(chunks.into_iter().flatten().collect())
}
fn single_input(s: &BatchSolver) -> Result<Vec<String>> {
    ensure!(
        s.profile().inputs.len() == 1,
        "scalar study requires one profile input"
    );
    Ok(s.profile().inputs.keys().cloned().collect())
}
/// Stable solver failure code when a study stops on its external driver.
pub fn failure_code(error: &anyhow::Error) -> Option<&'static str> {
    if let Some(ntk_core::SolverError::Execution { code, .. }) =
        error.downcast_ref::<ntk_core::SolverError>()
    {
        return Some(code.as_str());
    }
    error
        .downcast_ref::<ntk_adapters::batch::ExecutionFailure>()
        .map(|e| e.status.as_str())
}
pub fn execute(
    raw: Value,
    workspace: &Path,
    profile: Option<&Path>,
    cancel: Arc<AtomicBool>,
) -> Result<(Value, bool)> {
    execute_with_progress(raw, workspace, profile, cancel, &|_| {})
}

pub fn execute_with_progress(
    raw: Value,
    workspace: &Path,
    profile: Option<&Path>,
    cancel: Arc<AtomicBool>,
    progress: &dyn Fn(&str),
) -> Result<(Value, bool)> {
    let job = serde_json::from_value(raw.clone())?;
    let (mut report, complete) = run(job, workspace, profile, cancel, progress)?;
    report["study"] = raw;
    Ok((report, complete))
}
fn run(
    job: Study,
    workspace: &Path,
    profile: Option<&Path>,
    cancel: Arc<AtomicBool>,
    progress: &dyn Fn(&str),
) -> Result<(Value, bool)> {
    let quantity = match &job {
        Study::Workflow(spec) => return spec.run(workspace, profile, cancel, progress),
        Study::Project(spec) => return spec.run(workspace, profile, cancel, progress),
        Study::Discover(spec) => return spec.run(&cancel),
        Study::MeshConvergence(spec) => return spec.run(workspace, profile, cancel),
        Study::RefineMesh { request } => {
            ensure!(
                profile.is_none(),
                "refinement takes local indicators, not a solver profile"
            );
            let report = request.run()?;
            return Ok((
                json!({"kind":"refine_mesh","report":report}),
                report.target_reached,
            ));
        }
        Study::Calibrate(spec) => return spec.run(workspace, profile, cancel),
        Study::Uncertainty(spec) => return spec.run(workspace, profile, cancel),
        Study::AdaptivePareto(spec) => return spec.run(workspace, profile, cancel, progress),
        Study::OperatingPoint(spec) => return spec.run(workspace, profile, cancel, progress),
        Study::AdaptLineMesh { request } => {
            let mut request = request.clone();
            request.source.file = workspace.join(request.source.file);
            let result =
                ntk_adapters::mesh::LineAdapter::refine(&request, &workspace.join("meshes"))?;
            return Ok((json!({"kind":"adapt_line_mesh","report":result}), true));
        }
        Study::FidelityGp(spec) => {
            let report = spec.run(|| {
                ensure!(!cancel.load(Ordering::Relaxed), "study cancelled");
                Ok(())
            })?;
            return Ok((json!({"kind":"fidelity_gp","report":report}), true));
        }
        Study::Recommend(spec) => {
            let proposals = spec.recommend(|| {
                ensure!(!cancel.load(Ordering::Relaxed), "study cancelled");
                Ok(())
            })?;
            let filled = proposals.len() == spec.batch.unwrap_or(1);
            return Ok((
                json!({"kind":"recommend","report":{"proposals":proposals,"solver_calls":0}}),
                filled,
            ));
        }
        Study::CurveFit(spec) => {
            return Ok((
                json!({"kind":"curve_fit","report":spec.run(&cancel)?}),
                true,
            ))
        }
        Study::Compare1d(spec) => return spec.run(workspace, &cancel),
        Study::Nsga2(spec) => return spec.run(workspace, profile, cancel),
        Study::Ahgp(spec) => return spec.run(workspace, profile, cancel),
        Study::GaussianProcess {
            prediction,
            samples,
            kernel,
            shape,
            trend,
            updates,
            queries,
        } => {
            ensure!(!queries.is_empty(), "need at least one query");
            let rows = samples.len().saturating_add(updates.len());
            prediction.check_memory(rows, queries.len())?;
            let mut gp = ntk_surrogate::GaussianProcess::fit_with(
                samples,
                kernel.clone(),
                shape.clone(),
                *trend,
            )?;
            for s in updates {
                ensure!(!cancel.load(Ordering::Relaxed), "study cancelled");
                gp = gp.appended(s.clone())?;
            }
            let predictions = prediction.predict(&gp,queries,workspace,
                json!({"rows":rows,"dimensions":kernel.length_scales.len(),"shape":shape,"trend":trend,"fixed_mean":kernel.mean.is_some()}), &cancel)?;
            return Ok((
                json!({"kind":"gaussian_process","report":{"intercept":gp.intercept(),"predictions":predictions,"jitter":gp.jitter,"cholesky_pivot_ratio":gp.pivot_ratio}}),
                true,
            ));
        }
        Study::Integrate { method, nodes } => {
            return Ok((
                json!({"kind":"integrate","report":{"method":method,"integral":ntk_integration::integrate(nodes,*method)?,"nodes":nodes.len()}}),
                true,
            ))
        }
        Study::Interpolate {
            method,
            nodes,
            queries,
        } => {
            ensure!(!queries.is_empty(), "provide at least one query");
            let curve = ntk_interpolation::Interpolant::new(nodes, *method)?;
            let values = queries
                .iter()
                .map(|x| curve.evaluate(*x))
                .collect::<Result<Vec<_>>>()?;
            return Ok((
                json!({"kind":"interpolate","method":method,"queries":queries,"values":values}),
                true,
            ));
        }
        Study::Convergence {
            levels,
            safety_factor,
            order_tolerance,
        } => {
            return Ok((
                json!({"kind":"convergence","report":ntk_convergence::series(levels,*safety_factor,*order_tolerance)?}),
                true,
            ))
        }
        Study::Sensitivity { samples } => {
            return Ok((
                json!({"kind":"sensitivity","slopes":ntk_convergence::sensitivity(samples)?}),
                true,
            ))
        }
        Study::Approximate {
            nodes,
            queries,
            fit,
        } => {
            ensure!(!queries.is_empty(), "provide at least one query");
            let curve = ntk_interpolation::Approximation::new(nodes, *fit)?;
            let values = queries
                .iter()
                .map(|x| curve.evaluate(*x))
                .collect::<Result<Vec<_>>>()?;
            return Ok((
                json!({"kind":"approximate","values":values,"queries":queries}),
                true,
            ));
        }
        Study::BayesianOptimize { quantity, .. }
        | Study::MultiFidelityOptimize { quantity, .. }
        | Study::Morris { quantity, .. }
        | Study::SobolIndices { quantity, .. }
        | Study::Optimize { quantity, .. }
        | Study::Design { quantity, .. }
        | Study::Uniform { quantity, .. }
        | Study::Adaptive { quantity, .. } => quantity.clone(),
    };
    let profile = profile.context("this study requires a solver profile")?;
    let mut solver = BatchSolver::open(profile, workspace, cancel.clone())?;
    let connection = Connection {
        profile,
        workspace,
        cancel,
    };
    let unit = solver
        .profile()
        .outputs
        .get(&quantity)
        .context("unknown output quantity")?
        .clone();
    let names: Vec<_> = solver.profile().inputs.keys().cloned().collect();
    let (kind, report, complete) = match job {
        Study::BayesianOptimize {
            bounds, options, ..
        } => {
            let mut experiment =
                advanced::Experiment::new(&mut solver, &connection, &quantity, &bounds)?;
            (
                "bayesian_optimize",
                experiment.optimize(options, None)?,
                true,
            )
        }
        Study::MultiFidelityOptimize {
            bounds,
            options,
            low_profile,
            rho,
            workers,
            ..
        } => {
            let mut experiment =
                advanced::Experiment::new(&mut solver, &connection, &quantity, &bounds)?;
            (
                "multi_fidelity_optimize",
                experiment.optimize(options, Some((&low_profile, rho, workers)))?,
                true,
            )
        }
        Study::Morris {
            bounds,
            trajectories,
            levels,
            seed,
            max_evaluations,
            workers,
            ..
        } => {
            let mut experiment =
                advanced::Experiment::new(&mut solver, &connection, &quantity, &bounds)?;
            let plan = ntk_sensitivity::Morris::new(
                &experiment.bounds,
                trajectories,
                levels,
                seed,
                max_evaluations,
            )?;
            let (samples, values) = experiment.measure(plan.points(), workers)?;
            let effects = experiment
                .names
                .iter()
                .zip(plan.analyze(&values)?)
                .collect::<BTreeMap<_, _>>();
            (
                "morris",
                json!({"effects":effects,"evaluations":samples.len(),"samples":samples}),
                true,
            )
        }
        Study::SobolIndices {
            bounds,
            base_points,
            max_evaluations,
            workers,
            ..
        } => {
            let mut experiment =
                advanced::Experiment::new(&mut solver, &connection, &quantity, &bounds)?;
            let plan =
                ntk_sensitivity::Sobol::new(&experiment.bounds, base_points, max_evaluations)?;
            let (samples, values) = experiment.measure(plan.points(), workers)?;
            let indices = experiment
                .names
                .iter()
                .zip(plan.analyze(&values)?)
                .collect::<BTreeMap<_, _>>();
            (
                "sobol_indices",
                json!({"indices":indices,"evaluations":samples.len(),"samples":samples}),
                true,
            )
        }
        Study::Optimize {
            method,
            bounds,
            start,
            options,
            ..
        } => {
            ensure!(
                bounds.keys().eq(names.iter()),
                "bounds must match all profile inputs by name"
            );
            let intervals: Vec<_> = bounds.values().copied().collect();
            let objective = |x: &[f64]| evaluate(&mut solver, &names, x, &quantity);
            let report = if !matches!(method, Method::Brent | Method::GoldenSection) {
                let p = if let Some(start) = start {
                    ensure!(
                        start.keys().eq(names.iter()),
                        "start must match profile inputs"
                    );
                    start.values().copied().collect()
                } else {
                    intervals
                        .iter()
                        .map(|[a, b]| a + 0.5 * (b - a))
                        .collect::<Vec<_>>()
                };
                ntk_optimize::optimize_box(method, &intervals, &p, options, objective)?
            } else {
                ensure!(
                    intervals.len() == 1 && start.is_none(),
                    "scalar methods require a single interval and choose their own start"
                );
                ntk_optimize::bounded(method, intervals[0], options, objective)?
            };
            let complete = matches!(
                report.stop,
                ntk_optimize::Stop::ArgumentTolerance
                    | ntk_optimize::Stop::FunctionTolerance
                    | ntk_optimize::Stop::GradientTolerance
            );
            ("optimize", serde_json::to_value(report)?, complete)
        }
        Study::Uniform {
            bounds,
            points,
            workers,
            ..
        } => {
            single_input(&solver)?;
            let xs: Vec<_> = ntk_sampling::uniform(bounds, points)?
                .into_iter()
                .map(|x| vec![x])
                .collect();
            let samples = sample_design(&mut solver, &connection, &xs, workers, &quantity)?;
            (
                "uniform",
                json!({"samples":samples,"evaluations":samples.len(),"workers":workers.min(points)}),
                true,
            )
        }
        Study::Design {
            method,
            bounds,
            points,
            workers,
            seed,
            ..
        } => {
            ensure!(
                bounds.keys().eq(names.iter()),
                "design bounds must match profile inputs"
            );
            let xs = ntk_sampling::design(
                method,
                &bounds.values().copied().collect::<Vec<_>>(),
                points,
                seed,
            )?;
            let samples = sample_design(&mut solver, &connection, &xs, workers, &quantity)?;
            (
                "design",
                json!({"samples":samples,"evaluations":samples.len(),"workers":workers.min(points)}),
                true,
            )
        }
        Study::Adaptive {
            bounds,
            initial_points,
            abs_tol,
            rel_tol,
            max_evaluations,
            ..
        } => {
            single_input(&solver)?;
            let report = ntk_sampling::adaptive(
                bounds,
                initial_points,
                abs_tol,
                rel_tol,
                max_evaluations,
                |x| evaluate(&mut solver, &names, &[x], &quantity),
            )?;
            let complete = report.stop == ntk_sampling::Stop::LocalTolerance;
            ("adaptive", serde_json::to_value(report)?, complete)
        }
        _ => unreachable!(),
    };
    Ok((
        json!({"kind":kind,"model_id":solver.profile().model_id,"model_hash":solver.identity(),"parameters":names,"input_units":solver.profile().inputs,"quantity":quantity,"unit":unit,"report":report}),
        complete,
    ))
}
