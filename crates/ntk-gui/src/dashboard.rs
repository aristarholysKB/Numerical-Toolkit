//! Guided study configuration, project history and live controller status.
use anyhow::{Context, Result};
use eframe::egui;
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{atomic::AtomicBool, Arc},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct Dashboard {
    save: bool,
    project: String,
    tags: String,
    title: String,
    runs: Vec<Value>,
    chart: usize,
    plan: String,
    controller: Option<Child>,
    hardware: Option<Value>,
    last_refresh: Option<Instant>,
    queue: Option<Value>,
    message: String,
}

fn edit(ui: &mut egui::Ui, name: &str, v: &mut Value, depth: usize) -> bool {
    if depth > 5 {
        return false;
    }
    let mut changed = false;
    ui.push_id(name, |ui| match v {
        Value::Object(map) => {
            ui.collapsing(name, |ui| {
                for (key, value) in map.iter_mut() {
                    if !matches!(
                        key.as_str(),
                        "kind" | "samples" | "measurements" | "nodes" | "queries" | "archive"
                    ) {
                        changed |= edit(ui, key, value, depth + 1);
                    }
                }
            });
        }
        Value::Array(values) if values.len() <= 16 => {
            ui.collapsing(name, |ui| {
                for (i, value) in values.iter_mut().enumerate() {
                    changed |= edit(ui, &i.to_string(), value, depth + 1);
                }
            });
        }
        Value::Number(n) => {
            ui.horizontal(|ui| {
                ui.label(name);
                if let Some(mut count) = n.as_u64() {
                    if ui.add(egui::DragValue::new(&mut count)).changed() {
                        *n = count.into();
                        changed = true;
                    }
                } else if let Some(mut x) = n.as_f64() {
                    if ui
                        .add(egui::DragValue::new(&mut x).speed(0.01).max_decimals(14))
                        .changed()
                    {
                        if let Some(next) = serde_json::Number::from_f64(x) {
                            *n = next;
                            changed = true;
                        }
                    }
                }
            });
        }
        Value::Bool(flag) => changed = ui.checkbox(flag, name).changed(),
        Value::String(s) if name == "goal" => {
            ui.horizontal(|ui| {
                ui.label(name);
                for goal in ["minimize", "maximize"] {
                    changed |= ui.selectable_value(s, goal.into(), goal).changed();
                }
            });
        }
        Value::String(s) => {
            ui.horizontal(|ui| {
                ui.label(name);
                changed = ui.text_edit_singleline(s).changed();
            });
        }
        _ => (),
    });
    changed
}

impl Dashboard {
    pub fn wrap(&self, study: Value) -> Value {
        if !self.save || study["kind"] == "project" {
            return study;
        }
        let tags = self
            .tags
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        let title = if self.title.trim().is_empty() {
            study["kind"].as_str().unwrap_or("Study")
        } else {
            &self.title
        };
        json!({"kind":"project","project":self.project.trim(),"action":{"kind":"run","study":study,"title":title,"tags":tags}})
    }

    fn history(&mut self, workspace: &Path) -> Result<()> {
        let job = json!({"kind":"project","project":self.project.trim(),"action":{"kind":"list"}});
        let (value, _) =
            ntk_studies::execute(job, workspace, None, Arc::new(AtomicBool::new(false)))?;
        self.runs = value["report"]["runs"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        Ok(())
    }

    pub fn wizard(&mut self, ui: &mut egui::Ui, source: &mut String, workspace: &Path) {
        ui.collapsing("2   Parameters, objectives and constraints", |ui| {
            if let Ok(mut job) = serde_json::from_str::<Value>(source) {
                if edit(ui, "Edit settings", &mut job, 0) {
                    *source = serde_json::to_string_pretty(&job).unwrap_or_default();
                }
            } else {
                ui.label("Correct the JSON below to enable the parameter controls.");
            }
        });
        ui.collapsing("3   Project and reports",|ui|{
            ui.checkbox(&mut self.save,"Save this study and generate reports");
            ui.horizontal(|ui|{
                ui.label("Project");
                if ui.text_edit_singleline(&mut self.project).changed(){self.runs.clear();}
                if ui.button("Refresh history").clicked(){
                    self.message=self.history(workspace).err().map(|e|e.to_string()).unwrap_or_default();
                }
            });
            ui.horizontal(|ui|{ui.label("Title");ui.text_edit_singleline(&mut self.title);});
            ui.horizontal(|ui|{ui.label("Tags, separated by commas");ui.text_edit_singleline(&mut self.tags);});
            let mut selected=None;
            for r in self.runs.iter().take(20){
                ui.horizontal(|ui|{
                    let caption=format!("{} · {:.3} s",r["title"].as_str().unwrap_or_default(),r["wall_seconds"].as_f64().unwrap_or_default());
                    if ui.button("Load configuration").clicked(){selected=Some(r["id"].clone());}
                    ui.label(caption);
                });
            }
            if let Some(id)=selected{
                let job=json!({"kind":"project","project":self.project.trim(),"action":{"kind":"export","id":id}});
                match ntk_studies::execute(job,workspace,None,Arc::new(AtomicBool::new(false))){
                    Ok((r,_))=>*source=serde_json::to_string_pretty(&r["report"]["entry"]["record"]["study"]).unwrap_or_default(),
                    Err(e)=>self.message=e.to_string()
                }
            }
        });
    }

    fn launch(&mut self, workspace: &Path) -> Result<()> {
        let mut exe = std::env::current_exe()?;
        exe.set_file_name(if cfg!(windows) {
            "ntk-cli.exe"
        } else {
            "ntk-cli"
        });
        let plan = workspace.join(self.plan.trim());
        let child = Command::new(exe)
            .args(["cluster", "run", "--plan"])
            .arg(plan)
            .arg("--workspace")
            .arg(workspace)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .context("starting the controller")?;
        self.controller = Some(child);
        Ok(())
    }

    pub fn monitor(&mut self, ui: &mut egui::Ui, workspace: &Path) {
        if let Some(child) = &mut self.controller {
            if let Ok(Some(exit)) = child.try_wait() {
                self.controller = None;
                self.message = if exit.success() {
                    "Queue completed"
                } else {
                    "Queue stopped. Inspect the registry before resuming."
                }
                .to_owned();
            }
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
        ui.collapsing("Hardware and job queue", |ui| {
            if self
                .last_refresh
                .is_none_or(|t| t.elapsed() > Duration::from_secs(2))
            {
                self.last_refresh = Some(Instant::now());
                self.queue = fs::read(workspace.join("cluster/registry.json"))
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok());
                if !cfg!(windows) || self.hardware.is_none() {
                    self.hardware = Some(ntk_adapters::batch::hardware::inventory());
                }
            }
            if let Some(hw) = &self.hardware {
                ui.label(format!(
                    "{} / {} · {} CPU workers",
                    hw["os"], hw["arch"], hw["available_threads"]
                ));
                ui.collapsing("Resource details", |ui| {
                    ui.monospace(serde_json::to_string_pretty(hw).unwrap_or_default());
                });
            }
            ui.horizontal(|ui| {
                ui.label("Reviewed queue plan");
                ui.text_edit_singleline(&mut self.plan);
                if ui
                    .add_enabled(
                        !self.plan.is_empty() && self.controller.is_none(),
                        egui::Button::new("Start or resume"),
                    )
                    .clicked()
                {
                    self.message = self
                        .launch(workspace)
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_default();
                }
            });
            if let Some(q) = &self.queue {
                if let Some(jobs) = q["jobs"].as_object() {
                    let running = jobs.values().filter(|j| j["status"] == "running").count();
                    ui.label(format!("{} jobs · {running} running", jobs.len()));
                    if running > 0 && ui.button("Request queue stop").clicked() {
                        if let Some(id) = q["run_id"].as_str() {
                            self.message = ntk_runtime::atomic_write(
                                &workspace.join("cluster/stop"),
                                id.as_bytes(),
                            )
                            .err()
                            .map(|e| e.to_string())
                            .unwrap_or_default();
                        }
                    }
                    for (id, j) in jobs.iter().take(30) {
                        ui.label(format!(
                            "{id}   {}   {}   {} heartbeats",
                            j["status"], j["worker"], j["heartbeats"]
                        ));
                    }
                }
            }
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
    }

    pub fn plot(&mut self, ui: &mut egui::Ui, result: &Value) {
        let data = ntk_studies::project::series(result, &result["study"]);
        if data.is_empty() {
            return;
        }
        self.chart = self.chart.min(data.len() - 1);
        ui.horizontal_wrapped(|ui| {
            for (i, (name, _)) in data.iter().enumerate() {
                ui.selectable_value(&mut self.chart, i, name);
            }
        });
        let points = &data[self.chart].1;
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 195.), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 6., egui::Color32::from_rgb(23, 32, 41));
        let area = rect.shrink(12.);
        let hover = response.hover_pos();
        let mut nearest = None;
        let mut distance = 144.;
        for (i, [x, y]) in ntk_studies::project::normalized(points)
            .into_iter()
            .enumerate()
            .step_by(points.len().div_ceil(5000))
        {
            let pos = egui::pos2(
                area.left() + area.width() * x as f32,
                area.bottom() - area.height() * y as f32,
            );
            painter.circle_filled(pos, 2.7, egui::Color32::from_rgb(97, 216, 188));
            if let Some(cursor) = hover {
                let d = cursor.distance_sq(pos);
                if d < distance {
                    nearest = Some(i);
                    distance = d;
                }
            }
        }
        if let Some(i) = nearest {
            response.on_hover_text(format!(
                "#{}    x = {:.7}    y = {:.7}",
                i + 1,
                points[i][0],
                points[i][1]
            ));
        }
        ui.small(format!(
            "{} observations · hover over a point for coordinates",
            points.len()
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn headless_configuration_and_charts() {
        let mut panel = Dashboard {
            save: true,
            project: "qa".into(),
            ..Default::default()
        };
        let mut job = include_str!("../../../examples/studies/calibrate.json").to_owned();
        let wrapped = panel.wrap(serde_json::from_str(&job).unwrap());
        assert_eq!(wrapped["action"]["study"]["kind"], "calibrate");
        let ctx = egui::Context::default();
        let frame = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                panel.wizard(ui, &mut job, Path::new("."));
                panel.plot(ui, &json!({"report":{"fit":{"objective_history":[5,2,1]}}}));
            });
        });
        assert!(!frame.shapes.is_empty());
    }
}
