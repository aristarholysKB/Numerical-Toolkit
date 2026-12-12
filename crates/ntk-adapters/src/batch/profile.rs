use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum Driver {
    Generic,
    ComsolBatch { study: String },
    ComsolMethod { tag: String },
    MapdlBatch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum Output {
    Json,
    /// A header and one data row. Keys in columns are NTK output names.
    Table {
        delimiter: char,
        /// Match one row by named numeric coordinates (e.g. time and sweep parameter).
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        select: BTreeMap<String, f64>,
        status_column: String,
        convergence_column: String,
        columns: BTreeMap<String, String>,
    },
    /// Scientific whitespace table. A numeric flag of one confirms success/convergence.
    NumericTable {
        status_column: String,
        convergence_column: String,
        columns: BTreeMap<String, String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    pub driver: Driver,
    pub model_id: String,
    /// Includes solver version and revisions of external data/libraries not in the model file.
    pub solver_revision: String,
    pub executable: PathBuf,
    pub model: PathBuf,
    /// Map from a flat run-directory filename to a dependency of the model.
    #[serde(default)]
    pub resources: BTreeMap<String, PathBuf>,
    /// Launcher subcommands placed before built-in driver arguments, e.g. "batch".
    #[serde(default)]
    pub prefix_args: Vec<String>,
    pub inputs: BTreeMap<String, String>,
    pub outputs: BTreeMap<String, String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub input_template: Option<String>,
    pub output_file: String,
    pub output_format: Output,
    pub timeout_ms: u64,
    #[serde(default)]
    pub cache: bool,
    #[serde(default = "success")]
    pub success_codes: Vec<i32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub exit_status: BTreeMap<i32, ntk_core::EvaluationStatus>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fidelity_controls: BTreeMap<String, ntk_core::fidelity::Binding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<super::resource::Limits>,
    /// Discard the private input copy after a verified run. Keep failed runs for diagnosis.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub discard_input: bool,
    /// Optional maximum residual in the solver's declared convergence norm (JSON exchange).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub residual_limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub physics: Vec<super::physics::Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export: Option<Export>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mph: Option<Mph>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supervision: Option<super::monitor::Supervision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<super::geometry::Geometry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Export {
    pub dataset: String,
    pub expressions: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mph {
    Retain,
    DiscardAfterSuccess,
    Suppress,
}
fn success() -> Vec<i32> {
    vec![0]
}
pub(super) fn simple_name(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
        && Path::new(s)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}
impl Profile {
    pub(super) fn validate(&self) -> Result<()> {
        super::physics::validate(&self.physics, self)?;
        if let Some(supervision) = &self.supervision {
            supervision.validate(&self.driver)?;
        }
        if let Some(geometry) = &self.geometry {
            geometry.validate()?;
        }
        if let Some(export) = &self.export {
            ensure!(
                simple_name(&export.dataset)
                    && export.expressions.keys().eq(self.outputs.keys())
                    && export.expressions.values().all(|v| !v.trim().is_empty()),
                "export requires a dataset tag and one expression per declared output"
            );
        }
        if self.mph.is_some() {
            ensure!(
                matches!(
                    self.driver,
                    Driver::ComsolBatch { .. } | Driver::ComsolMethod { .. }
                ) && !self
                    .args
                    .iter()
                    .chain(&self.prefix_args)
                    .any(|a| a.eq_ignore_ascii_case("-nosave")),
                "mph policy requires COMSOL and replaces an explicit -nosave"
            );
        }
        if let Some(limits) = &self.limits {
            limits.validate()?;
        }
        ensure!(self.version == 1, "unsupported connection profile version");
        ensure!(
            !self.model_id.trim().is_empty() && !self.solver_revision.trim().is_empty(),
            "model_id and solver_revision required"
        );
        ensure!(
            self.timeout_ms > 0 && !self.success_codes.is_empty(),
            "positive timeout and success_codes required"
        );
        ensure!(
            !self.inputs.is_empty() && !self.outputs.is_empty(),
            "declare inputs and outputs"
        );
        for (k, v) in self.inputs.iter().chain(&self.outputs) {
            ensure!(
                k.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                    && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && !v.trim().is_empty(),
                "invalid name or missing unit for {k}"
            );
        }
        let mut names: std::collections::BTreeSet<_> = self.inputs.keys().collect();
        for (key, b) in &self.fidelity_controls {
            ensure!(
                simple_name(key)
                    && b.parameter
                        .as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_alphabetic)
                    && b.parameter
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'_')
                    && !b.unit.trim().is_empty()
                    && names.insert(&b.parameter),
                "invalid or duplicate fidelity parameter binding"
            );
        }
        ensure!(
            self.exit_status
                .iter()
                .all(|(k, s)| !self.success_codes.contains(k)
                    && *s != ntk_core::EvaluationStatus::Succeeded),
            "failure exit codes must be distinct from success codes"
        );
        let mut occupied: std::collections::BTreeSet<_> = [
            "request.json",
            "input.txt",
            "input.dat",
            "model.mph",
            "model.bin",
            "model.dat",
            "solved.mph",
            "stdout.log",
            "stderr.log",
            "mapdl.log",
            "launch.json",
            "execution.json",
            "export.json",
            "comsol.log",
            "checkpoint.json",
            "stop.json",
            "progress.ndjson",
            "save.json",
            "resume.bin",
            "geometry.json",
            "geometry.ok",
            "mesh.json",
            "mesh.ok",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        for name in std::iter::once(&self.output_file).chain(self.resources.keys()) {
            let lower = name.to_ascii_lowercase();
            let stem = lower.split('.').next().unwrap_or_default();
            let device = matches!(stem, "con" | "aux" | "prn" | "nul")
                || ["com", "lpt"].iter().any(|prefix| {
                    stem.strip_prefix(prefix)
                        .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
                });
            ensure!(
                simple_name(name) && !name.ends_with('.') && !device && occupied.insert(lower),
                "output_file and resources require distinct portable filenames: {name}"
            );
        }
        if let Some(limit) = self.residual_limit {
            ensure!(
                limit.is_finite() && limit >= 0.0 && matches!(self.output_format, Output::Json),
                "residual_limit requires a nonnegative threshold and JSON output"
            );
        }
        if let Driver::ComsolBatch { study: tag } | Driver::ComsolMethod { tag } = &self.driver {
            ensure!(simple_name(tag), "invalid COMSOL study or method tag");
        }
        if matches!(self.driver, Driver::MapdlBatch) {
            ensure!(
                self.input_template.is_none(),
                "MAPDL uses the configured model as its APDL template"
            );
        }
        if let Output::Table {
            delimiter, select, ..
        } = &self.output_format
        {
            ensure!(
                select
                    .iter()
                    .all(|(k, v)| !k.trim().is_empty() && v.is_finite()),
                "invalid sweep or time selector"
            );
            ensure!(
                [',', ';', '\t'].contains(delimiter),
                "table delimiter must be comma, semicolon or tab"
            );
        }
        if let Output::Table {
            status_column,
            convergence_column,
            columns,
            ..
        }
        | Output::NumericTable {
            status_column,
            convergence_column,
            columns,
        } = &self.output_format
        {
            ensure!(
                columns.keys().eq(self.outputs.keys()),
                "map every output to one column"
            );
            let mut used = std::collections::BTreeSet::new();
            for k in columns.values().chain([status_column, convergence_column]) {
                ensure!(
                    !k.is_empty() && used.insert(k),
                    "column names must be distinct"
                );
            }
        }
        Ok(())
    }
    pub(super) fn program(&self, base: &Path) -> Result<PathBuf> {
        let path = base.join(&self.executable);
        #[cfg(windows)]
        let path = if !path.is_file() && path.extension().is_none() {
            path.with_extension("exe")
        } else {
            path
        };
        let full = path
            .canonicalize()
            .with_context(|| format!("executable {}", path.display()))?;
        ensure!(full.is_file(), "expected executable file");
        #[cfg(windows)]
        ensure!(
            full.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("exe")),
            "configure a native .exe executable"
        );
        #[cfg(windows)]
        let full = dunce::simplified(&full).to_owned();
        Ok(full)
    }
}

/// Expand only explicit NTK placeholders. No shell, expression evaluation or recursive substitution.
pub(super) fn render(template: &str, vars: &BTreeMap<String, String>) -> Result<String> {
    let mut result = String::new();
    let mut remaining = template;
    while let Some((head, tail)) = remaining.split_once("{{") {
        result.push_str(head);
        let Some((key, rest)) = tail.split_once("}}") else {
            bail!("unclosed template placeholder")
        };
        result.push_str(
            vars.get(key)
                .with_context(|| format!("unknown template placeholder {key}"))?,
        );
        remaining = rest;
    }
    result.push_str(remaining);
    Ok(result)
}
