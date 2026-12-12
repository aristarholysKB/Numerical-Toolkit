//! Offline desktop workspace for NTK experiments.
#![forbid(unsafe_code)]

mod chart;
mod connect;
mod dashboard;
mod studies;
mod view;
mod workspace;

use anyhow::{anyhow, Context, Result};
use clap::Parser;
use eframe::egui;
use std::path::PathBuf;
use view::Desktop;
use workspace::Workspace;

#[derive(Parser)]
#[command(name = "ntk", version, about = "Numerical Toolkit desktop workspace")]
struct Args {
    /// Workspace directory for the experiment database and results (default: next to executable).
    #[arg(long)]
    workspace: Option<PathBuf>,
    /// Import a copy of a validated NTK experiment snapshot (manual state JSON).
    #[arg(long, value_name = "STATE.json")]
    import: Option<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let dir = match args.workspace {
        Some(dir) => std::path::absolute(dir)?,
        None => std::env::current_exe()?
            .parent()
            .context("Executable directory unavailable")?
            .to_owned(),
    };
    let mut workspace =
        Workspace::open(dir).context("Choose a writable workspace with --workspace PATH")?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Numerical Toolkit")
            .with_inner_size([1160.0, 800.0])
            .with_min_inner_size([800.0, 540.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Numerical Toolkit",
        options,
        Box::new(move |cc| {
            if let Some(path) = args.import {
                workspace.import_state(&path)?;
            }
            Ok(Box::new(Desktop::new(&cc.egui_ctx, workspace)))
        }),
    )
    .map_err(|error| anyhow!("Desktop window: {error}"))
}
