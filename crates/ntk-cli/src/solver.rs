use super::{converged, print_json, MethodArg, Tolerances};
use anyhow::{ensure, Context, Result};
use clap::{Args, Subcommand};
use ntk_adapters::batch::{BatchSolver, WireResult};
use ntk_core::{
    ConvergenceInfo, EvaluationRequest, EvaluationResult, EvaluationStatus, Quantity, Solver,
};
use ntk_runtime::{atomic_write, export_report, ManualExperiment};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

#[derive(Args)]
pub struct ConnectionArgs {
    /// Trusted JSON profile specifying the executable, model, arguments and units.
    #[arg(long)]
    profile: PathBuf,
    /// Run directories and SQLite cache location.
    #[arg(long, default_value = ".")]
    workspace: PathBuf,
}
#[derive(Subcommand)]
pub enum SolverCommand {
    /// Validate the profile and report its content identity without launching a process.
    Inspect(ConnectionArgs),
    /// Evaluate a JSON map of parameter names to numbers, in the profile's units.
    Evaluate {
        #[command(flatten)]
        connection: ConnectionArgs,
        #[arg(long)]
        parameters: String,
        #[arg(long)]
        accuracy: Option<f64>,
        /// JSON fidelity level with named settings and explicit units.
        #[arg(long)]
        fidelity: Option<String>,
        #[arg(long)]
        time_limit_ms: Option<u64>,
    },
    /// Create an automatic scalar root experiment and checkpoint each evaluation.
    Run {
        #[command(flatten)]
        connection: ConnectionArgs,
        #[arg(long)]
        state: PathBuf,
        #[arg(long, value_enum, default_value = "brent")]
        method: MethodArg,
        #[arg(long, allow_hyphen_values = true)]
        lower: f64,
        #[arg(long, allow_hyphen_values = true)]
        upper: f64,
        #[arg(long, allow_hyphen_values = true)]
        target: f64,
        #[arg(long)]
        quantity: Option<String>,
        #[arg(long)]
        output: Option<PathBuf>,
        #[command(flatten)]
        tolerances: Tolerances,
    },
    /// Retry a pending point after a failure or interruption with the original profile.
    Resume {
        #[command(flatten)]
        connection: ConnectionArgs,
        #[arg(long)]
        state: PathBuf,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Run a sequential JSON array of parameter maps, checkpointing the completed prefix.
    Queue {
        #[command(flatten)]
        connection: ConnectionArgs,
        #[arg(long)]
        jobs: PathBuf,
        #[arg(long)]
        checkpoint: PathBuf,
    },
    /// External protocol example for the explicitly synthetic heater model.
    Sample {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        request: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
}
fn open(args: ConnectionArgs, cancel: &Arc<AtomicBool>) -> Result<BatchSolver> {
    BatchSolver::open(&args.profile, &args.workspace, cancel.clone())
}
fn run(
    mut solver: BatchSolver,
    mut state: ManualExperiment,
    path: &Path,
    output: Option<PathBuf>,
    cancel: &AtomicBool,
) -> Result<()> {
    ensure!(
        state.config().model_hash == solver.identity(),
        "model, executable or profile changed; start a new experiment"
    );
    loop {
        ensure!(
            !cancel.load(Ordering::Relaxed),
            "calculation interrupted; checkpoint saved"
        );
        let step = state.step(&mut solver);
        state.save(path)?;
        if !step? {
            break;
        }
    }
    let report = state.report();
    if let Some(prefix) = output {
        export_report(&report, prefix)?;
    }
    print_json(&report)?;
    ensure!(
        converged(&report),
        "root search stopped: {:?}",
        report.stop_reason
    );
    Ok(())
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct QueueState {
    version: u32,
    identity: String,
    requests: Vec<EvaluationRequest>,
    completed: Vec<EvaluationResult>,
}
fn queue(solver: BatchSolver, jobs: &Path, path: &Path, cancel: &AtomicBool) -> Result<()> {
    let cases: Vec<BTreeMap<String, f64>> = serde_json::from_slice(&fs::read(jobs)?)?;
    ensure!(!cases.is_empty(), "empty queue");
    let requests = cases
        .into_iter()
        .map(|p| solver.request(p))
        .collect::<Result<Vec<_>>>()?;
    let mut state = if path.try_exists()? {
        let s: QueueState = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(
            s.version == 1
                && s.identity == solver.identity()
                && s.requests == requests
                && s.completed.len() <= s.requests.len(),
            "queue checkpoint belongs to a different study or is invalid"
        );
        for (r, v) in requests.iter().zip(&s.completed) {
            solver.verified(r, v)?;
            ensure!(
                v.metadata.get("model_hash") == Some(&s.identity),
                "queue identity mismatch"
            );
            for name in &r.requested_outputs {
                ensure!(
                    v.outputs[name].unit == solver.profile().outputs[name],
                    "queue output unit mismatch"
                );
            }
        }
        s
    } else {
        QueueState {
            version: 1,
            identity: solver.identity().into(),
            requests,
            completed: vec![],
        }
    };
    atomic_write(path, &serde_json::to_vec_pretty(&state)?)?;
    while state.completed.len() < state.requests.len() {
        ensure!(!cancel.load(Ordering::Relaxed), "queue interrupted");
        let mut receipt = path.as_os_str().to_os_string();
        receipt.push(format!(".{}.receipt", state.completed.len()));
        let value = solver
            .evaluate_recorded(&state.requests[state.completed.len()], Path::new(&receipt))?;
        state.completed.push(value);
        atomic_write(path, &serde_json::to_vec_pretty(&state)?)?;
    }
    print_json(&serde_json::json!({"completed":state.completed.len(),"checkpoint":path}))
}
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum SampleModel {
    Heater {
        offset: f64,
        linear: f64,
        quadratic: f64,
    },
    TwoLoads {
        voltage: f64,
        source_ohms: [f64; 2],
    },
}
fn sample(model: &Path, request: &Path, output: &Path) -> Result<()> {
    let model: SampleModel = serde_json::from_slice(&fs::read(model)?)?;
    let r: EvaluationRequest = serde_json::from_slice(&fs::read(request)?)?;
    r.validate()?;
    let (name, value, unit, diagnostic) = match model {
        SampleModel::Heater {
            offset,
            linear,
            quadratic,
        } => {
            let p = r.parameters.get("P").context("sample needs P")?;
            ensure!(
                r.parameters.len() == 1
                    && p.unit == "kW"
                    && (1.0..=100.0).contains(&p.value)
                    && r.requested_outputs == ["T"],
                "sample expects P in [1,100] kW and output T"
            );
            (
                "T",
                offset + linear * p.value + quadratic * p.value * p.value,
                "degC",
                "Synthetic external heater process",
            )
        }
        SampleModel::TwoLoads {
            voltage,
            source_ohms,
        } => {
            ensure!(
                r.parameters.len() == 2
                    && r.requested_outputs == ["W"]
                    && source_ohms.iter().all(|r| r.is_finite() && *r > 0.0),
                "invalid two-load model or outputs"
            );
            let mut power = 0.0;
            for (name, series) in ["R1", "R2"].iter().zip(source_ohms) {
                let load = r.parameters.get(*name).context("expected R1 and R2")?;
                ensure!(
                    load.unit == "Ohm" && load.value > 0.0,
                    "loads must be positive in Ohm"
                );
                power += (voltage / (series + load.value)).powi(2) * load.value;
            }
            ("W", power, "W", "Analytical two-load reference")
        }
    };
    ensure!(value.is_finite(), "nonfinite sample output");
    let wire = WireResult {
        status: EvaluationStatus::Succeeded,
        convergence: ConvergenceInfo {
            converged: true,
            residual: None,
            iterations: None,
        },
        outputs: BTreeMap::from([(name.into(), Quantity::new(value, unit))]),
        diagnostics: vec![diagnostic.into()],
    };
    atomic_write(output, &serde_json::to_vec_pretty(&wire)?)?;
    println!("{diagnostic}: {name} = {value} {unit}");
    Ok(())
}
pub fn dispatch(command: SolverCommand) -> Result<()> {
    if let SolverCommand::Sample {
        model,
        request,
        output,
    } = &command
    {
        return sample(model, request, output);
    }
    let _lock = match &command {
        SolverCommand::Run { state, .. } | SolverCommand::Resume { state, .. } => {
            Some(ntk_runtime::lock_state(state)?)
        }
        SolverCommand::Queue { checkpoint, .. } => Some(ntk_runtime::lock_state(checkpoint)?),
        _ => None,
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let handler = cancel.clone();
    ctrlc::set_handler(move || handler.store(true, Ordering::Relaxed))?;
    match command {
        SolverCommand::Inspect(args) => {
            let s = open(args, &cancel)?;
            print_json(
                &serde_json::json!({"profile":s.profile(),"identity":s.identity(),"capabilities":s.capabilities(),"resources":ntk_adapters::batch::resource::host_resources()}),
            )
        }
        SolverCommand::Evaluate {
            connection,
            parameters,
            accuracy,
            fidelity,
            time_limit_ms,
        } => {
            let mut s = open(connection, &cancel)?;
            let mut r = s.request(serde_json::from_str(&parameters)?)?;
            if let Some(level) = fidelity {
                let level: ntk_core::fidelity::FidelityLevel = serde_json::from_str(&level)?;
                r.study = serde_json::json!({"fidelity":level});
            }
            r.requested_accuracy = accuracy;
            r.time_limit_ms = time_limit_ms;
            print_json(&s.evaluate(&r)?)
        }
        SolverCommand::Run {
            connection,
            state,
            method,
            lower,
            upper,
            target,
            quantity,
            output,
            tolerances,
        } => {
            ensure!(
                !state.try_exists()?,
                "state file already exists; choose a fresh path or use resume"
            );
            let s = open(connection, &cancel)?;
            let experiment = ManualExperiment::new(
                method.into(),
                lower,
                upper,
                tolerances.into(),
                s.scalar_config(target, quantity.as_deref())?,
            )?;
            experiment.save(&state)?;
            run(s, experiment, &state, output, &cancel)
        }
        SolverCommand::Resume {
            connection,
            state,
            output,
        } => {
            let experiment = ManualExperiment::load(&state)?;
            run(
                open(connection, &cancel)?,
                experiment,
                &state,
                output,
                &cancel,
            )
        }
        SolverCommand::Queue {
            connection,
            jobs,
            checkpoint,
        } => queue(open(connection, &cancel)?, &jobs, &checkpoint, &cancel),
        SolverCommand::Sample { .. } => unreachable!(),
    }
}
