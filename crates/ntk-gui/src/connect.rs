//! Foreground controls and a cancellable worker for a configured external solver.
use crate::workspace::number;
use anyhow::{ensure, Context, Result};
use eframe::egui;
use ntk_adapters::batch::monitor::Checkpoint;
use ntk_adapters::batch::BatchSolver;
use ntk_roots::{Method, RootOptions};
use ntk_runtime::ManualExperiment;
use ntk_storage::Store;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

enum Start {
    New {
        name: String,
        method: Method,
        low: f64,
        high: f64,
        target: f64,
        output: Option<String>,
    },
    Resume(i64, Option<PathBuf>),
}
struct Progress {
    id: i64,
    evaluations: usize,
}
struct Job {
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<Result<i64>>,
    progress: mpsc::Receiver<Progress>,
    telemetry: mpsc::Receiver<Checkpoint>,
}
pub(crate) struct Connections {
    path: String,
    name: String,
    lower: String,
    upper: String,
    target: String,
    output: String,
    method: Method,
    job: Option<Job>,
    progress: Option<Progress>,
    snapshot: Option<Checkpoint>,
    recovery: String,
    message: String,
}
impl Default for Connections {
    fn default() -> Self {
        Self {
            path: std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("adapters/generic/profile.json")))
                .unwrap_or_default()
                .display()
                .to_string(),
            name: "Batch".into(),
            lower: "1".into(),
            upper: "100".into(),
            target: "500".into(),
            output: String::new(),
            method: Method::BrentDekker,
            job: None,
            progress: None,
            snapshot: None,
            recovery: String::new(),
            message: String::new(),
        }
    }
}
impl Drop for Connections {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
            let _ = job.handle.join();
        }
    }
}
impl Connections {
    fn start(&mut self, workspace: &Path, resume: Option<i64>) -> Result<()> {
        let start = match resume {
            Some(id) => Start::Resume(
                id,
                (!self.recovery.trim().is_empty()).then(|| workspace.join(self.recovery.trim())),
            ),
            None => Start::New {
                name: self.name.trim().to_owned(),
                method: self.method,
                low: number(&self.lower, "min")?,
                high: number(&self.upper, "max")?,
                target: number(&self.target, "target")?,
                output: (!self.output.trim().is_empty()).then(|| self.output.trim().to_owned()),
            },
        };
        let profile = workspace.join(self.path.trim());
        let dir = workspace.to_owned();
        let cancel = Arc::new(AtomicBool::new(false));
        let handler = cancel.clone();
        let (sender, progress) = mpsc::channel();
        let (updates, telemetry) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("ntk-solver".into())
            .spawn(move || drive(profile, dir, start, handler, sender, updates))?;
        self.progress = None;
        self.snapshot = None;
        self.message.clear();
        self.job = Some(Job {
            cancel,
            handle,
            progress,
            telemetry,
        });
        Ok(())
    }
    pub fn running(&self) -> bool {
        self.job.is_some()
    }
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Result<i64>> {
        let job = self.job.as_ref()?;
        for snapshot in job.telemetry.try_iter() {
            self.snapshot = Some(snapshot);
        }
        for p in job.progress.try_iter() {
            self.progress = Some(p);
        }
        if !job.handle.is_finished() {
            ctx.request_repaint_after(Duration::from_millis(100));
            return None;
        }
        let job = self.job.take()?;
        let result = job
            .handle
            .join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("solver worker panicked")));
        if let Err(e) = &result {
            self.message = format!("{e:#}");
        }
        Some(result)
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        workspace: &Path,
        selected: Option<i64>,
        english: bool,
    ) {
        let t = |ru, en| if english { en } else { ru };
        ui.heading(t("Подключение решателя", "Solver connection"));
        ui.label(t(
            "Профиль задаёт исполняемый файл, модель, параметры и выходы.",
            "The profile specifies the executable, model, input parameters and outputs.",
        ));
        let busy = self.running();
        let mut launch = None;
        ui.add_enabled_ui(!busy, |ui| {
            ui.label(t("Профиль JSON", "JSON profile"));
            ui.add(egui::TextEdit::singleline(&mut self.path).desired_width(f32::INFINITY));
            ui.label(t("Название эксперимента", "Experiment name"));
            ui.text_edit_singleline(&mut self.name);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.method, Method::BrentDekker, "Brent–Dekker");
                ui.selectable_value(
                    &mut self.method,
                    Method::Bisection,
                    t("Бисекция", "Bisection"),
                );
            });
            ui.columns(3, |c| {
                for (ui, (label, field)) in c.iter_mut().zip([
                    ("min", &mut self.lower),
                    ("max", &mut self.upper),
                    (t("Цель", "Target"), &mut self.target),
                ]) {
                    ui.label(label);
                    ui.text_edit_singleline(field);
                }
            });
            ui.label(t(
                "Выходная величина (если в профиле несколько)",
                "Output quantity (if the profile specifies several)",
            ));
            ui.text_edit_singleline(&mut self.output);
            if ui
                .button(t("Запустить новый расчёт", "Start new batch run"))
                .clicked()
            {
                launch = Some(None);
            }
            if let Some(id) = selected {
                ui.label(t(
                    "Каталог сохранения решателя (необязательно)",
                    "Solver recovery directory (optional)",
                ));
                ui.text_edit_singleline(&mut self.recovery);
                if ui
                    .button(format!(
                        "{} #{id}",
                        t("Продолжить выбранный расчёт", "Resume selected batch run")
                    ))
                    .clicked()
                {
                    launch = Some(Some(id));
                }
            }
        });
        if let Some(resume) = launch {
            if let Err(e) = self.start(workspace, resume) {
                self.message = format!("{e:#}");
            }
            ui.ctx().request_repaint();
        }
        if let Some(snapshot) = &self.snapshot {
            ui.label(snapshot.summary());
            if let Some(f) = snapshot.progress.as_ref().and_then(|p| p.fraction) {
                ui.add(egui::ProgressBar::new(f as f32).show_percentage());
            }
        }
        if let Some(job) = &self.job {
            ui.spinner();
            if let Some(progress) = &self.progress {
                ui.monospace(format!(
                    "#{} · {} {}",
                    progress.id,
                    progress.evaluations,
                    t("вычислений", "evaluations")
                ));
            }
            if ui
                .button(t("Отменить расчёт", "Cancel calculation"))
                .clicked()
            {
                job.cancel.store(true, Ordering::Relaxed);
            }
        }
        if !self.message.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &self.message);
        }
    }
}
fn drive(
    profile: PathBuf,
    dir: PathBuf,
    start: Start,
    cancel: Arc<AtomicBool>,
    sender: mpsc::Sender<Progress>,
    telemetry: mpsc::Sender<Checkpoint>,
) -> Result<i64> {
    let mut solver = BatchSolver::open(&profile, &dir, cancel.clone())?;
    solver.on_progress(move |p| {
        let _ = telemetry.send(p.clone());
    });
    let mut store = Store::open(dir.join("experiments/ntk.sqlite3"))?;
    let (mut row, mut state) = match start {
        Start::Resume(id, recovery) => {
            let (row, mut state) = store.load(id)?;
            if let Some(path) = recovery {
                solver.recover_next(path, &state.ask()?.context("search already complete")?)?;
            }
            (row, state)
        }
        Start::New {
            name,
            method,
            low,
            high,
            target,
            output,
        } => {
            let mut state = ManualExperiment::new(
                method,
                low,
                high,
                RootOptions::default(),
                solver.scalar_config(target, output.as_deref())?,
            )?;
            state.ask()?;
            let row = store.create(&name, &state)?;
            (row, state)
        }
    };
    ensure!(
        state.config().model_hash == solver.identity(),
        "profile or model differs from saved experiment"
    );
    loop {
        let _ = sender.send(Progress {
            id: row.id,
            evaluations: row.evaluations,
        });
        if state.report().stop_reason.is_some() {
            break;
        }
        ensure!(!cancel.load(Ordering::Relaxed), "calculation interrupted");
        let step = state.step(&mut solver);
        row = store.update(row.id, row.revision, &state)?;
        if !step.with_context(|| format!("experiment #{}", row.id))? {
            break;
        }
    }
    Ok(row.id)
}
