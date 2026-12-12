//! One-command portable curve fitting. Files and plots belong to the CLI layer.
mod formula;
mod input;
mod plot;
use anyhow::{ensure, Context, Result};
use clap::{Args, ValueEnum};
use ntk_studies::curve::{Algorithm, Constraints, Job, Report};
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Json,
    Csv,
    Formula,
    Python,
}
#[derive(Args)]
pub struct Options {
    /// CSV, TSV or JSON input. Use - for stdin.
    input: PathBuf,
    #[arg(long,default_value="auto",value_parser=["auto","linear","polynomial","spline","pchip","rbf","gp","hgp","ahgp"])]
    method: String,
    /// Fit every output column. The default is the first.
    #[arg(long, conflicts_with = "column")]
    all: bool,
    #[arg(long)]
    column: Option<String>,
    #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
    at: Vec<f64>,
    /// Require every exported function to meet this held-out RMSE in its response unit.
    #[arg(long)]
    max_cv_rmse: Option<f64>,
    /// Reject queries and chart ranges outside the measured interval.
    #[arg(long)]
    no_extrapolation: bool,
    /// Plot and export range as MIN:MAX. Defaults to the full input range.
    #[arg(long, allow_hyphen_values = true)]
    range: Option<String>,
    #[arg(long, default_value_t = 201)]
    samples: usize,
    #[arg(long,value_enum,default_value_t=Format::Json)]
    export: Format,
    /// Write the selected export here. Default is stdout.
    #[arg(long)]
    output: Option<PathBuf>,
    /// Also write an SVG or standalone HTML chart.
    #[arg(long)]
    plot: bool,
    #[arg(long, default_value = "approx.svg")]
    plot_file: PathBuf,
    #[arg(long)]
    log_x_axis: bool,
    #[arg(long)]
    log_y_axis: bool,
    /// Fit the logarithm of each response.
    #[arg(long)]
    log_y: bool,
    #[arg(long)]
    positive: bool,
    #[arg(long)]
    monotone: bool,
    #[arg(long, allow_hyphen_values = true)]
    lower: Option<f64>,
    #[arg(long, allow_hyphen_values = true)]
    upper: Option<f64>,
    #[arg(long)]
    x_unit: Option<String>,
    /// Override the output unit for the selected columns.
    #[arg(long)]
    y_unit: Option<String>,
    #[arg(long,default_value_t=ntk_studies::curve::budget())]
    dense_budget: u64,
}
fn csv(report: &Report) -> Result<Vec<u8>> {
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record([
        "function",
        "x",
        "x_unit",
        "value",
        "unit",
        "extrapolated",
        "latent_low",
        "latent_high",
    ])?;
    for (name, c) in &report.functions {
        for p in &c.table {
            let [lo, hi] = p
                .nominal_latent_95
                .map(|v| v.map(|x| x.to_string()))
                .unwrap_or_default();
            w.write_record([
                name,
                &p.x.to_string(),
                &report.x_unit,
                &p.value.to_string(),
                &c.unit,
                &p.extrapolated.to_string(),
                &lo,
                &hi,
            ])?;
        }
    }
    Ok(w.into_inner()?)
}
fn destination(path: &std::path::Path) -> std::io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    if path.exists() {
        return path.canonicalize();
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        if let Ok(dir) = parent.canonicalize() {
            return Ok(dir.join(name));
        }
    }
    Ok(path)
}
pub fn run(args: Options) -> Result<()> {
    let source = if args.input.as_os_str() == "-" {
        None
    } else {
        Some(destination(&args.input)?)
    };
    let output = args.output.as_deref().map(destination).transpose()?;
    ensure!(
        output.is_none() || output != source,
        "input and output files must differ"
    );
    if args.plot {
        let chart = Some(destination(&args.plot_file)?);
        ensure!(
            chart != source && chart != output,
            "plot, output and input files must differ"
        );
    }
    let mut raw = String::new();
    if args.input.as_os_str() == "-" {
        std::io::stdin().read_to_string(&mut raw)?;
    } else {
        raw = std::fs::read_to_string(&args.input)
            .with_context(|| args.input.display().to_string())?;
    }
    let table = input::read(&raw)?;
    let mut functions = BTreeMap::new();
    let mut units = BTreeMap::new();
    for (i, (name, values)) in table.series.into_iter().enumerate() {
        if args.all || args.column.as_ref().map_or(i == 0, |c| c == &name) {
            units.insert(
                name.clone(),
                args.y_unit
                    .clone()
                    .unwrap_or_else(|| input::unit(&name).to_owned()),
            );
            functions.insert(name, values);
        }
    }
    ensure!(!functions.is_empty(), "no matching output column");
    let range = args
        .range
        .map(|s| -> Result<_> {
            let (a, b) = s.split_once(':').context("expected MIN:MAX")?;
            Ok([a.parse()?, b.parse()?])
        })
        .transpose()?;
    let method: Algorithm = serde_json::from_value(json!(args.method))?;
    let job = Job {
        x: table.x,
        functions,
        method,
        at: args.at,
        range,
        samples: args.samples,
        dense_budget: args.dense_budget,
        x_unit: args
            .x_unit
            .unwrap_or_else(|| input::unit(&table.input).to_owned()),
        units,
        constraints: Constraints {
            positive: args.positive,
            monotone: args.monotone,
            lower: args.lower,
            upper: args.upper,
            log_y: args.log_y,
        },
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = cancel.clone();
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    let report = job.run(&cancel)?;
    for (name, curve) in &report.functions {
        if args.no_extrapolation {
            ensure!(
                !curve
                    .predictions
                    .iter()
                    .chain(&curve.table)
                    .any(|p| p.extrapolated),
                "{name}: extrapolation outside {:?} is disabled",
                curve.model.domain
            );
        }
        if let Some(limit) = args.max_cv_rmse {
            ensure!(
                limit.is_finite() && limit >= 0.,
                "invalid validation threshold"
            );
            let score = curve
                .scores
                .iter()
                .find(|s| s.method == curve.model.method)
                .with_context(|| format!("{name}: no independent validation observations"))?;
            ensure!(
                score.rmse <= limit,
                "{name}: cross-validation RMSE {} exceeds {limit}",
                score.rmse
            );
        }
    }
    for warning in &report.warnings {
        eprintln!("{warning}");
    }
    if args.plot {
        let chart = plot::svg(&report, args.log_x_axis, args.log_y_axis)?;
        let chart=match args.plot_file.extension().and_then(|s|s.to_str()){
            Some("svg")=>chart,Some("html")=>format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>NTK approximation</title><body>{chart}</body></html>"),
            _=>anyhow::bail!("choose an .svg or .html plot file"),
        };
        ntk_runtime::atomic_write(&args.plot_file, chart.as_bytes())?;
    }
    let bytes = match args.export {
        Format::Json => serde_json::to_vec_pretty(&report)?,
        Format::Csv => csv(&report)?,
        Format::Formula => formula::render(&report)?.into_bytes(),
        Format::Python => {
            let models = report
                .functions
                .iter()
                .map(|(n, r)| (n, &r.model))
                .collect::<BTreeMap<_, _>>();
            {
                let data = serde_json::to_string(&serde_json::to_string(&models)?)?;
                format!("{}\nimport json\nMODELS = json.loads({data})\n\ndef predict(name, x):\n    return evaluate(MODELS[name], x)\n", include_str!("../../../../sdk/python/curve.py")).into_bytes()
            }
        }
    };
    if let Some(path) = args.output {
        ntk_runtime::atomic_write(&path, &bytes)?;
    } else {
        let mut out = std::io::stdout().lock();
        out.write_all(&bytes)?;
        out.write_all(b"\n")?;
    }
    Ok(())
}
