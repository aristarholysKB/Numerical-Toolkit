//! Immutable numerical snapshots with a mutable local catalogue.
mod render;
use super::*;
use ntk_runtime::{atomic_write, lock_state};
pub use render::normalized;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    project: String,
    action: Action,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Run {
        title: String,
        study: Value,
        #[serde(default)]
        tags: Vec<String>,
        formula: Option<String>,
        limitations: Option<String>,
    },
    List {
        tag: Option<String>,
        #[serde(default)]
        include_archived: bool,
    },
    Update {
        id: String,
        tags: Option<Vec<String>>,
        archived: Option<bool>,
    },
    Export {
        id: String,
    },
    Import {
        entry: Box<Entry>,
    },
    Compare {
        ids: Vec<String>,
        metrics: Vec<String>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    record: Value,
    tags: Vec<String>,
    archived: bool,
}
fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn valid_tags(tags: &[String]) -> bool {
    tags.len() <= 64
        && tags
            .iter()
            .all(|t| !t.trim().is_empty() && t.len() <= 96 && !t.chars().any(char::is_control))
}
fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit())
}
impl Entry {
    fn validate(&self) -> Result<()> {
        ensure!(
            valid_id(&self.id)
                && self.id == sha(&serde_json::to_vec(&self.record)?)
                && self.record["schema"] == "ntk-experiment-v1"
                && self.record["study"]["kind"].is_string()
                && self.record["result"].is_object()
                && self.record["created_ns"].is_u64()
                && self.record["wall_seconds"].is_number()
                && self.record["title"].is_string()
                && valid_tags(&self.tags),
            "invalid or altered project record"
        );
        Ok(())
    }
    fn save(&self, dir: &Path) -> Result<()> {
        self.validate()?;
        atomic_write(
            &dir.join(format!("{}.json", self.id)),
            &serde_json::to_vec_pretty(self)?,
        )?;
        Ok(())
    }
    fn load(dir: &Path, id: &str) -> Result<Self> {
        ensure!(valid_id(id), "invalid experiment ID");
        let entry: Self = serde_json::from_slice(&fs::read(dir.join(format!("{id}.json")))?)?;
        ensure!(entry.id == id, "unexpected experiment ID");
        entry.validate()?;
        Ok(entry)
    }
    fn summary(&self) -> Value {
        let r = &self.record;
        json!({"id":self.id,"title":r["title"],"kind":r["study"]["kind"],"created_ns":r["created_ns"],
            "tags":self.tags,"archived":self.archived,"complete":r["complete"],"wall_seconds":r["wall_seconds"]})
    }
    fn install(&self, dir: &Path) -> Result<Value> {
        self.validate()?;
        let _lock = lock_state(&dir.join("catalogue"))?;
        let exists = dir.join(format!("{}.json", self.id)).try_exists()?;
        let existing = exists.then(|| Self::load(dir, &self.id)).transpose()?;
        let entry = existing.as_ref().unwrap_or(self);
        let path = dir.join(&entry.id);
        let artifacts = render::write(&entry.record, &path)?;
        if !exists {
            entry.save(dir)?;
        }
        Ok(json!({"entry":entry,"directory":path,"artifacts":artifacts}))
    }
}

fn description(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "workflow" => ("Bounded optimization with feasibility checks and optional surrogate models", "Predictions and measured data are reported separately. Confirmation applies only at the tested points."),
        "calibrate" => (
            "sum ((prediction - observation)/sigma)^2 + prior penalties",
            "Local identifiability depends on data rank and noise.",
        ),
        "mesh_convergence" | "convergence" => (
            "GCI = safety * abs(Q_fine - Q_extrapolated)",
            "Requires comparable grids and stable observed order.",
        ),
        "adaptive_pareto" | "nsga2" => (
            "Pareto dominance requires no worse objectives and one strict improvement.",
            "A finite candidate set can miss parts of the true front.",
        ),
        "uncertainty" => (
            "Variance = mean((response - mean(response))^2)",
            "Empirical tails depend on the input distribution and sample count.",
        ),
        "integrate" => (
            "Integral estimate = sum of quadrature weights times ordinates.",
            "Accuracy depends on sampling and integrand regularity.",
        ),
        "gaussian_process" | "ahgp" => (
            "Posterior mean = trend + k(x)^T K^-1 residuals",
            "Model uncertainty depends on kernel and calibration.",
        ),
        "operating_point" => (
            "Residual = observed response - target",
            "A sign bracket requires continuity on the selected interval.",
        ),
        _ => (
            "Absolute error = abs(estimate - reference) when a reference is available.",
            "Review the method assumptions and any missing reference data.",
        ),
    }
}

impl Job {
    pub(super) fn run(
        &self,
        workspace: &Path,
        profile: Option<&Path>,
        cancel: Arc<AtomicBool>,
        progress: &dyn Fn(&str),
    ) -> Result<(Value, bool)> {
        ensure!(
            !self.project.is_empty()
                && self.project.len() <= 96
                && self
                    .project
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '-' || c == '_'),
            "use a project name containing letters, digits, underscores or hyphens"
        );
        let dir = workspace
            .join("projects")
            .join(format!("project-{}", self.project));
        fs::create_dir_all(&dir)?;
        let mut complete = true;
        let report = match &self.action {
            Action::Run {
                title,
                study,
                tags,
                formula,
                limitations,
            } => {
                let kind = study["kind"].as_str().context("missing study kind")?;
                ensure!(
                    kind != "project"
                        && !title.trim().is_empty()
                        && title.len() <= 256
                        && valid_tags(tags),
                    "invalid project title, tags or nested project"
                );
                let defaults = description(kind);
                let hardware = ntk_adapters::batch::hardware::inventory();
                let profile_sha256 = profile.map(fs::read).transpose()?.map(|b| sha(&b));
                let start = Instant::now();
                let (mut output, ok) =
                    execute_with_progress(study.clone(), workspace, profile, cancel, progress)?;
                let wall = start.elapsed().as_secs_f64();
                complete = ok;
                if let Some(obj) = output.as_object_mut() {
                    obj.remove("study");
                }
                let record = json!({"schema":"ntk-experiment-v1","title":title,"study":study,
                    "created_ns":u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos())?,
                    "version":env!("CARGO_PKG_VERSION"),"hardware":hardware,"profile_sha256":profile_sha256,
                    "formula":formula.as_deref().unwrap_or(defaults.0),"limitations":limitations.as_deref().unwrap_or(defaults.1),
                    "wall_seconds":wall,"complete":ok,"result":output});
                Entry {
                    id: sha(&serde_json::to_vec(&record)?),
                    record,
                    tags: tags.clone(),
                    archived: false,
                }
                .install(&dir)?
            }
            Action::List {
                tag,
                include_archived,
            } => {
                let mut entries = vec![];
                for item in fs::read_dir(&dir)? {
                    let path = item?.path();
                    if path.extension().is_none_or(|v| v != "json") {
                        continue;
                    }
                    let id = path
                        .file_stem()
                        .and_then(|v| v.to_str())
                        .context("invalid ID")?;
                    let entry = Entry::load(&dir, id)?;
                    if (*include_archived || !entry.archived)
                        && tag.as_ref().is_none_or(|t| entry.tags.contains(t))
                    {
                        entries.push(entry.summary());
                    }
                }
                entries.sort_by_key(|r| std::cmp::Reverse(r["created_ns"].as_u64()));
                json!({"runs":entries})
            }
            Action::Update { id, tags, archived } => {
                let _lock = lock_state(&dir.join("catalogue"))?;
                let mut entry = Entry::load(&dir, id)?;
                if let Some(t) = tags {
                    entry.tags = t.clone();
                }
                if let Some(a) = archived {
                    entry.archived = *a;
                }
                entry.save(&dir)?;
                entry.summary()
            }
            Action::Export { id } => {
                let entry = Entry::load(&dir, id)?;
                json!({"entry":entry})
            }
            Action::Import { entry } => entry.install(&dir)?,
            Action::Compare { ids, metrics } => {
                ensure!(
                    (2..=128).contains(&ids.len()) && !metrics.is_empty() && metrics.len() <= 128,
                    "comparison requires 2..128 IDs and 1..128 metrics"
                );
                let mut rows = Vec::new();
                for id in ids {
                    let entry = Entry::load(&dir, id)?;
                    let mut row = entry.summary();
                    let mut values = BTreeMap::new();
                    for key in metrics {
                        let value = entry
                            .record
                            .pointer(key)
                            .filter(|v| v.is_number())
                            .with_context(|| format!("missing numeric field {key}"))?;
                        values.insert(key, value);
                    }
                    row["metrics"] = json!(values);
                    rows.push(row);
                }
                json!({"comparison":rows})
            }
        };
        Ok((json!({"kind":"project","report":report}), complete))
    }
}

/// Ordered series for native plots, exported charts and optional Python analysis.
pub fn series(result: &Value, study: &Value) -> Vec<(String, Vec<[f64; 2]>)> {
    let r = result.get("report").unwrap_or(result);
    let mut list = vec![];
    let mut push = |label: &str, points: Vec<[f64; 2]>| {
        if !points.is_empty() {
            list.push((label.to_owned(), points));
        }
    };
    let pair = |a: &Value, b: &Value| Some([a.as_f64()?, b.as_f64()?]);
    fn array(v: &Value) -> &[Value] {
        v.as_array().map(Vec::as_slice).unwrap_or_default()
    }
    for (name, key, x, y) in [
        ("Grid response", "levels", "dofs", "value"),
        ("Residual", "observations", "x", "residual"),
        (
            "Confirmation error",
            "confirmation",
            "index",
            "max_abs_error",
        ),
        ("Standardized errors", "residuals", "time", "standardized"),
        ("Approximation", "validation", "actual", "prediction"),
    ] {
        push(
            name,
            array(&r[key])
                .iter()
                .filter_map(|row| pair(&row[x], &row[y]))
                .collect(),
        );
    }
    for (label, key) in [
        ("Confirmed Pareto front", "confirmed_front"),
        ("Pareto front", "front"),
    ] {
        push(
            label,
            array(&r[key])
                .iter()
                .filter_map(|row| {
                    let names = study.pointer("/problem/objectives")?.as_array()?;
                    pair(
                        &row["outputs"][names.first()?["output"].as_str()?],
                        &row["outputs"][names.get(1)?["output"].as_str()?],
                    )
                })
                .collect(),
        );
    }
    for key in ["samples", "observations"] {
        push(
            "Design points",
            array(&r[key])
                .iter()
                .filter_map(|row| {
                    let p = &row["point"];
                    if let Some(fields) = p.as_object() {
                        let mut values = fields.values();
                        return pair(values.next()?, values.next()?);
                    }
                    pair(&p[0], &p[1])
                })
                .collect(),
        );
    }
    let points = array(&r["points"]);
    push(
        "Design points",
        points
            .iter()
            .filter_map(|row| pair(&row[0], &row[1]))
            .collect(),
    );
    for (name, path, field) in [
        ("Objective history", "/fit/objective_history", ""),
        ("First-order sensitivity", "/indices", "first_order"),
        ("Total sensitivity", "/indices", "total_order"),
        ("Predictive uncertainty", "/predictions", "std_dev"),
        ("Candidate uncertainty", "/rounds", "candidate_max_std_dev"),
        ("Response", "/responses", ""),
        ("Input sample", "/samples", "value"),
        ("Function values", "/values", ""),
    ] {
        if let Some(v) = r.pointer(path).and_then(Value::as_array) {
            push(
                name,
                v.iter()
                    .enumerate()
                    .filter_map(|(i, row)| {
                        Some([
                            i as f64,
                            if field.is_empty() { row } else { &row[field] }.as_f64()?,
                        ])
                    })
                    .collect(),
            );
        }
    }
    if let Some(indices) = r["indices"].as_object() {
        for field in ["first_order", "total_order"] {
            push(
                field,
                indices
                    .values()
                    .enumerate()
                    .filter_map(|(i, row)| Some([i as f64, row[field].as_f64()?]))
                    .collect(),
            );
        }
    }
    if let Some(alts) = r["alternatives"].as_object() {
        for (name, r) in alts {
            push(
                &format!("Responses {name}"),
                array(&r["responses"])
                    .iter()
                    .enumerate()
                    .filter_map(|(i, x)| Some([i as f64, x.as_f64()?]))
                    .collect(),
            );
        }
    }
    list
}
