use anyhow::{Context, Result};
use eframe::egui;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
struct Preset {
    ru: &'static str,
    en: &'static str,
    job: &'static str,
    profile: Option<&'static str>,
}
macro_rules! preset {
    ($ru:literal,$en:literal,$file:literal,$profile:expr) => {
        Preset {
            ru: $ru,
            en: $en,
            job: include_str!(concat!("../../../examples/studies/", $file, ".json")),
            profile: $profile,
        }
    };
}
const PEAK: Option<&str> = Some("adapters/generic/peak/profile.json");
const LOADS: Option<&str> = Some("adapters/generic/two-loads/profile.json");
const PRESETS: &[Preset] = &[
    preset!("Интерполяция", "Interpolation", "interpolate", None),
    preset!("Единый расчёт", "Unified workflow", "workflow", None),
    preset!(
        "Рабочая точка",
        "Operating point",
        "operating-point",
        Some("adapters/generic/profile.json")
    ),
    preset!(
        "Вольфрам: сравнение моделей",
        "Tungsten: compare surrogate models",
        "tungsten-compare",
        None
    ),
    preset!(
        "Адаптивный поиск Парето",
        "Adaptive Pareto search",
        "adaptive-pareto",
        None
    ),
    preset!(
        "Неопределённость",
        "Uncertainty and risk",
        "uncertainty",
        None
    ),
    preset!("Анализ факторов", "Factor screening", "screening", None),
    preset!("Калибровка", "Model calibration", "calibrate", None),
    preset!(
        "Поиск зависимостей",
        "Expression discovery",
        "discover",
        None
    ),
    preset!("Подбор сетки", "Mesh selection", "mesh-convergence", None),
    preset!(
        "Адаптация сетки",
        "Local mesh refinement",
        "refine-mesh",
        None
    ),
    preset!("Фронт Парето", "Pareto front (NSGA-II)", "nsga2", None),
    preset!(
        "Адаптивная иерархия GP",
        "Adaptive GP hierarchy",
        "ahgp",
        None
    ),
    preset!(
        "Гауссовский процесс / кригинг",
        "Gaussian process / Kriging",
        "kriging",
        None
    ),
    preset!(
        "Байесовская оптимизация",
        "Bayesian optimization",
        "bayesian",
        PEAK
    ),
    preset!(
        "Два уровня точности",
        "Multi-fidelity optimization",
        "multi-fidelity",
        PEAK
    ),
    preset!("Эффекты Морриса", "Morris effects", "morris", LOADS),
    preset!("Индексы Соболя", "Sobol indices", "sobol-indices", LOADS),
    preset!("Интегрирование", "Numerical integration", "integrate", None),
    preset!(
        "Одномерная оптимизация",
        "Scalar optimization",
        "optimize",
        PEAK
    ),
    preset!(
        "Многомерная оптимизация",
        "Multivariate optimization",
        "simplex",
        Some("adapters/generic/two-loads/profile.json")
    ),
    preset!("Равномерный свип", "Uniform sweep", "uniform", PEAK),
    preset!("Адаптивный свип", "Adaptive sweep", "adaptive", PEAK),
    preset!("План выборки", "Sampling design", "design", PEAK),
    preset!("Аппроксимация", "Approximation", "approximate", None),
    preset!(
        "Сеточная сходимость",
        "Grid convergence",
        "convergence",
        None
    ),
    preset!("Чувствительность", "Sensitivity", "sensitivity", None),
];
struct Task {
    cancel: Arc<AtomicBool>,
    handle: thread::JoinHandle<Result<(Value, bool, PathBuf)>>,
}
pub(crate) struct Studies {
    dashboard: crate::dashboard::Dashboard,
    choice: usize,
    json: String,
    profile: String,
    task: Option<Task>,
    result: Option<(Value, bool, PathBuf)>,
    error: String,
}
impl Default for Studies {
    fn default() -> Self {
        Self {
            dashboard: Default::default(),
            choice: 0,
            json: PRESETS[0].job.into(),
            profile: String::new(),
            task: None,
            result: None,
            error: String::new(),
        }
    }
}
impl Drop for Studies {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.cancel.store(true, Ordering::Relaxed);
            let _ = task.handle.join();
        }
    }
}
impl Studies {
    fn start(&mut self, workspace: &Path) -> Result<()> {
        let study = self.dashboard.wrap(serde_json::from_str(&self.json)?);
        let dir = workspace.to_owned();
        let profile = (!self.profile.trim().is_empty()).then(|| dir.join(self.profile.trim()));
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let handle = thread::Builder::new()
            .name("ntk-study".into())
            .spawn(move || {
                let (r, complete) = ntk_studies::execute(study, &dir, profile.as_deref(), flag)?;
                if let Some(record) = r.pointer("/report/entry/record") {
                    if let Some(path) = r.pointer("/report/directory").and_then(Value::as_str) {
                        let mut result = record["result"].clone();
                        result["study"] = record["study"].clone();
                        return Ok((result, complete, Path::new(path).join("report.json")));
                    }
                }
                let id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
                let folder = dir.join("results");
                fs::create_dir_all(&folder)?;
                let path = folder.join(format!("study-{id}-{}.json", std::process::id()));
                ntk_runtime::atomic_write(&path, &serde_json::to_vec_pretty(&r)?)?;
                Ok((r, complete, path))
            })?;
        self.task = Some(Task { handle, cancel });
        self.error.clear();
        self.result = None;
        Ok(())
    }
    pub fn show(&mut self, ui: &mut egui::Ui, workspace: &Path, en: bool) {
        let t = |ru, eng| if en { eng } else { ru };
        ui.heading(t("Численные исследования", "Numerical studies"));
        if self.task.as_ref().is_some_and(|j| j.handle.is_finished()) {
            let task = self.task.take().unwrap();
            match task
                .handle
                .join()
                .ok()
                .context("study worker failed")
                .and_then(|r| r)
            {
                Ok(r) => self.result = Some(r),
                Err(e) => self.error = format!("{e:#}"),
            }
        }
        self.dashboard.monitor(ui, workspace);
        let busy = self.task.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            ui.label(t("1   Выбор исследования", "1   Select a study"));
            let old = self.choice;
            egui::ComboBox::from_id_salt("study-type")
                .selected_text(t(PRESETS[old].ru, PRESETS[old].en))
                .show_ui(ui, |ui| {
                    for (i, p) in PRESETS.iter().enumerate() {
                        ui.selectable_value(&mut self.choice, i, t(p.ru, p.en));
                    }
                });
            if old != self.choice {
                let p = &PRESETS[self.choice];
                self.json = p.job.into();
                self.profile = p
                    .profile
                    .and_then(|name| {
                        std::env::current_exe()
                            .ok()
                            .and_then(|exe| exe.parent().map(|d| d.join(name)))
                    })
                    .map(|d| d.display().to_string())
                    .unwrap_or_default();
                self.result = None;
                self.error.clear();
            }
            self.dashboard.wizard(ui, &mut self.json, workspace);
            ui.label(t("Задание JSON", "JSON study"));
            egui::ScrollArea::vertical()
                .id_salt("study-source")
                .max_height(240.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.json)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY)
                            .desired_rows(5),
                    );
                });
            ui.label(t("Профиль внешнего решателя", "External solver profile"));
            ui.add(egui::TextEdit::singleline(&mut self.profile).desired_width(f32::INFINITY));
            if ui
                .button(t("Выполнить исследование", "Run study"))
                .clicked()
            {
                if let Err(e) = self.start(workspace) {
                    self.error = format!("{e:#}");
                }
            }
        });
        if let Some(task) = &self.task {
            ui.spinner();
            if ui.button(t("Отменить", "Cancel")).clicked() {
                task.cancel.store(true, Ordering::Relaxed);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if !self.error.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &self.error);
        }
        if let Some((r, complete, path)) = &self.result {
            ui.separator();
            ui.heading(t("Результат", "Result"));
            if !complete {
                ui.label(t(
                    "Остановлено до достижения допуска",
                    "Stopped before tolerance was met",
                ));
            }
            self.dashboard.plot(ui, r);
            let mut summary = r.get("report").cloned().unwrap_or_else(|| r.clone());
            if let Some(obj) = summary.as_object_mut() {
                obj.remove("study");
                obj.remove("history");
            }
            if let Some(low) = summary
                .get_mut("low_fidelity")
                .and_then(Value::as_object_mut)
            {
                low.remove("samples");
            }
            for key in ["samples", "values", "queries", "slopes", "predictions"] {
                if let Some(rows) = summary.get_mut(key).and_then(Value::as_array_mut) {
                    if rows.len() > 20 {
                        rows.truncate(20);
                        ui.label(t(
                            "Показаны первые 20 значений. Полные данные сохранены в отчёте.",
                            "Showing the first 20 values. The saved report contains all data.",
                        ));
                    }
                }
            }
            ui.monospace(serde_json::to_string_pretty(&summary).unwrap_or_default());
            ui.label(path.display().to_string());
        }
    }
}
