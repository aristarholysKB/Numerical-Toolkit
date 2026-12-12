#![forbid(unsafe_code)]

mod approx;
mod cluster;
mod reports;
mod solver;
mod study;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand, ValueEnum};
use ntk_roots::{Method, RootOptions, RootReport, RootSession, StopReason};
use ntk_runtime::{export_report, ManualConfig, ManualExperiment};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "ntk-cli",
    version,
    about = "Numerical Toolkit — offline numerical experiments"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Dispatch independent jobs across authenticated or local workers.
    Cluster {
        #[command(subcommand)]
        command: cluster::Action,
    },
    /// Show host topology, process limits and available computational backends.
    Hardware,
    /// Fit tabulated functions and export predictions, formulas and plots.
    Approx(Box<approx::Options>),
    /// Optimize, sample, interpolate or estimate grid convergence from a JSON study.
    Study(study::Args),
    /// Configure and run external batch solvers.
    Solver {
        #[command(subcommand)]
        command: Box<solver::SolverCommand>,
    },
    /// Solve an explicitly selected analytical test function.
    Root(RootArgs),
    /// Resume manual ask/tell experiments using external results.
    Manual {
        #[command(subcommand)]
        command: ManualCommand,
    },
    /// Compare a synthetic heater sweep, bisection and Brent–Dekker.
    Demo {
        #[arg(long, default_value = "results/heater")]
        output: PathBuf,
    },
    /// Measure root algorithms on analytical reference cases.
    Benchmark {
        #[arg(long, default_value = "benchmarks/latest")]
        output: PathBuf,
        #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..))]
        repeats: u32,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum MethodArg {
    Bisection,
    Brent,
}

impl From<MethodArg> for Method {
    fn from(value: MethodArg) -> Self {
        match value {
            MethodArg::Bisection => Self::Bisection,
            MethodArg::Brent => Self::BrentDekker,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum TestFunction {
    Quadratic,
    CosMinusX,
    Heater,
}

impl TestFunction {
    fn value(self, x: f64) -> f64 {
        match self {
            Self::Quadratic => x * x - 2.0,
            Self::CosMinusX => x.cos() - x,
            Self::Heater => 20.0 + 12.0 * x - 0.04 * x * x - 500.0,
        }
    }

    fn reference(self) -> f64 {
        match self {
            Self::Quadratic => 2.0_f64.sqrt(),
            Self::CosMinusX => 0.739_085_133_215_160_7,
            Self::Heater => (300.0 - 42_000.0_f64.sqrt()) / 2.0,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Quadratic => "quadratic",
            Self::CosMinusX => "cos-minus-x",
            Self::Heater => "heater",
        }
    }
}

#[derive(Clone, Args)]
struct Tolerances {
    #[arg(long, default_value_t = 1e-8, allow_hyphen_values = true)]
    x_abs_tol: f64,
    #[arg(long, default_value_t = 1e-10, allow_hyphen_values = true)]
    x_rel_tol: f64,
    #[arg(long, default_value_t = 1e-8, allow_hyphen_values = true)]
    f_abs_tol: f64,
    #[arg(long, default_value_t = 100)]
    max_iterations: usize,
    #[arg(long, default_value_t = 200)]
    max_evaluations: usize,
}

impl Default for Tolerances {
    fn default() -> Self {
        Self {
            x_abs_tol: 1e-8,
            x_rel_tol: 1e-10,
            f_abs_tol: 1e-8,
            max_iterations: 100,
            max_evaluations: 200,
        }
    }
}

impl From<Tolerances> for RootOptions {
    fn from(value: Tolerances) -> Self {
        Self {
            x_abs_tol: value.x_abs_tol,
            x_rel_tol: value.x_rel_tol,
            f_abs_tol: value.f_abs_tol,
            max_iterations: value.max_iterations,
            max_evaluations: value.max_evaluations,
        }
    }
}

#[derive(Args)]
struct RootArgs {
    #[arg(long, value_enum, default_value = "brent")]
    method: MethodArg,
    #[arg(long = "function", value_enum, default_value = "quadratic")]
    function: TestFunction,
    #[arg(long, allow_hyphen_values = true)]
    lower: f64,
    #[arg(long, allow_hyphen_values = true)]
    upper: f64,
    #[command(flatten)]
    tolerances: Tolerances,
    /// Export path prefix: PREFIX.json and PREFIX.csv.
    #[arg(long)]
    output: Option<PathBuf>,
}

#[derive(Subcommand)]
enum ManualCommand {
    Start {
        #[arg(long)]
        state: PathBuf,
        #[arg(long, value_enum, default_value = "brent")]
        method: MethodArg,
        #[arg(long, allow_hyphen_values = true)]
        lower: f64,
        #[arg(long, allow_hyphen_values = true)]
        upper: f64,
        #[arg(long, default_value_t = 500.0, allow_hyphen_values = true)]
        target: f64,
        #[arg(long, default_value = "P")]
        parameter: String,
        #[arg(long, default_value = "kW")]
        parameter_unit: String,
        #[arg(long, default_value = "T")]
        quantity: String,
        #[arg(long, default_value = "degC")]
        quantity_unit: String,
        #[arg(long, default_value = "manual-heater-v1")]
        model_id: String,
        /// Change when the external physical model changes.
        #[arg(long, default_value = "user-model-v1")]
        model_hash: String,
        #[command(flatten)]
        tolerances: Tolerances,
    },
    Ask {
        #[arg(long)]
        state: PathBuf,
    },
    Tell {
        #[arg(long)]
        state: PathBuf,
        #[arg(long, allow_hyphen_values = true)]
        x: f64,
        /// Measured output quantity, e.g. temperature; target is subtracted by NTK.
        #[arg(long, allow_hyphen_values = true)]
        value: f64,
    },
    Export {
        #[arg(long)]
        state: PathBuf,
        /// Export path prefix: PREFIX.json and PREFIX.csv.
        #[arg(long)]
        output: PathBuf,
    },
}

fn print_json(value: &impl Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

fn converged(report: &RootReport) -> bool {
    matches!(
        report.stop_reason,
        Some(StopReason::ResidualTolerance | StopReason::BracketTolerance)
    )
}

fn solve_test(
    method: Method,
    function: TestFunction,
    lower: f64,
    upper: f64,
    options: RootOptions,
) -> Result<RootReport> {
    let mut session = RootSession::new(method, lower, upper, options)?;
    while let Some(x) = session.ask()? {
        session.tell(x, function.value(x))?;
    }
    Ok(session.report())
}

fn manual(command: ManualCommand) -> Result<()> {
    let _lock = match &command {
        ManualCommand::Start { state, .. }
        | ManualCommand::Ask { state }
        | ManualCommand::Tell { state, .. } => Some(ntk_runtime::lock_state(state)?),
        ManualCommand::Export { .. } => None,
    };
    match command {
        ManualCommand::Start {
            state,
            method,
            lower,
            upper,
            target,
            parameter,
            parameter_unit,
            quantity,
            quantity_unit,
            model_id,
            model_hash,
            tolerances,
        } => {
            if state.exists() {
                bail!("state file already exists: {}", state.display());
            }
            let config = ManualConfig {
                model_id,
                model_hash,
                parameter_name: parameter,
                parameter_unit,
                output_name: quantity,
                output_unit: quantity_unit,
                target,
            };
            let mut experiment =
                ManualExperiment::new(method.into(), lower, upper, tolerances.into(), config)?;
            let next = experiment.ask()?;
            experiment.save(&state)?;
            print_json(&next)?;
        }
        ManualCommand::Ask { state } => {
            let mut experiment = ManualExperiment::load(&state)?;
            let next = experiment.ask()?;
            experiment.save(&state)?;
            if let Some(request) = next {
                print_json(&request)?;
            } else {
                print_json(&experiment.report())?;
            }
        }
        ManualCommand::Tell { state, x, value } => {
            let mut experiment = ManualExperiment::load(&state)?;
            experiment.tell_value(x, value)?;
            experiment.save(&state)?;
            print_json(&experiment.report())?;
        }
        ManualCommand::Export { state, output } => {
            let experiment = ManualExperiment::load(&state)?;
            export_report(&experiment.report(), &output)?;
            print_json(&experiment.report())?;
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    tracing::debug!("running NTK command");
    match cli.command {
        Command::Cluster { command } => cluster::dispatch(command)?,
        Command::Approx(args) => approx::run(*args)?,
        Command::Study(args) => study::run(args)?,
        Command::Hardware => print_json(&ntk_adapters::batch::hardware::inventory())?,
        Command::Solver { command } => solver::dispatch(*command)?,
        Command::Root(args) => {
            let report = solve_test(
                args.method.into(),
                args.function,
                args.lower,
                args.upper,
                args.tolerances.into(),
            )?;
            if let Some(output) = args.output {
                export_report(&report, &output)
                    .with_context(|| format!("exporting {}", output.display()))?;
            }
            print_json(&report)?;
            if !converged(&report) {
                bail!("root search did not converge: {:?}", report.stop_reason);
            }
        }
        Command::Manual { command } => manual(command)?,
        Command::Demo { output } => reports::demo(&output)?,
        Command::Benchmark { output, repeats } => reports::benchmark(&output, repeats)?,
    }
    Ok(())
}
