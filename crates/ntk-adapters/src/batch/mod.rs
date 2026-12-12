//! Explicitly configured native batch processes. No shell is used to expand arguments.
mod failure;
pub mod geometry;
pub mod hardware;
pub mod monitor;
pub mod progress;
use monitor::{Checkpoint, Monitor, Retry};
type Listener = Box<dyn Fn(&Checkpoint) + Send + Sync>;
mod output;
pub mod physics;
pub use failure::{ExecutionFailure, FailureCode};
mod profile;
pub mod resource;
use anyhow::{ensure, Context, Result};
use command_group::CommandGroup;
use ntk_core::{
    EvaluationRequest, EvaluationResult, Quantity, Solver, SolverCapabilities, SolverError,
};
use ntk_storage::Store;
pub use output::WireResult;
pub use profile::{Driver, Export, Mph, Output, Profile};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

// Keep persisted requests usable for exchange formats whose behavior is unchanged.
fn adapter_version(profile: &Profile) -> &'static str {
    match profile.output_format {
        Output::NumericTable { .. } => "0.4.0",
        _ => "0.3.0",
    }
}
static RUN_ID: AtomicU64 = AtomicU64::new(0);
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
        .with_context(|| format!("invalid JSON in {}", path.display()))
}

fn run_id(dir: &Path) -> &str {
    dir.file_name().and_then(|n| n.to_str()).unwrap_or_default()
}
fn hash_file(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(
        &mut File::open(path).with_context(|| path.display().to_string())?,
        &mut hash,
    )?;
    Ok(format!("{:x}", hash.finalize()))
}
fn new_dir(parent: &Path) -> Result<PathBuf> {
    fs::create_dir_all(parent)?;
    loop {
        let id = RUN_ID.fetch_add(1, Ordering::Relaxed);
        let ns = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let dir = parent.join(format!("{ns}-{}-{id}", std::process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

pub struct BatchSolver {
    profile: Profile,
    executable: PathBuf,
    model: PathBuf,
    resources: BTreeMap<String, (PathBuf, String)>,
    model_digest: String,
    exe_digest: String,
    identity: String,
    runs: PathBuf,
    cache: Option<Store>,
    cancel: Arc<AtomicBool>,
    listener: Option<Listener>,
    recovery: Option<PathBuf>,
    deadline: Option<Instant>,
}
impl BatchSolver {
    pub fn open(path: &Path, workspace: &Path, cancel: Arc<AtomicBool>) -> Result<Self> {
        let path = path
            .canonicalize()
            .with_context(|| path.display().to_string())?;
        let base = path.parent().context("missing profile directory")?;
        let profile: Profile = read_json(&path)?;
        profile.validate()?;
        let executable = profile.program(base)?;
        let model = base
            .join(&profile.model)
            .canonicalize()
            .context("locating model")?;
        ensure!(model.is_file(), "model must be a regular file");
        let model_digest = hash_file(&model)?;
        let exe_digest = hash_file(&executable)?;
        let mut resources = BTreeMap::new();
        for (name, source) in &profile.resources {
            let path = base
                .join(source)
                .canonicalize()
                .with_context(|| format!("resource {name}"))?;
            ensure!(path.is_file(), "resource {name} must be a regular file");
            let digest = hash_file(&path)?;
            resources.insert(name.clone(), (path, digest));
        }
        let encoded = serde_json::to_vec(&(
            adapter_version(&profile),
            &profile,
            &model_digest,
            &exe_digest,
            resources
                .iter()
                .map(|(name, (_, digest))| (name, digest))
                .collect::<BTreeMap<_, _>>(),
        ))?;
        let identity = format!("sha256:{:x}", Sha256::digest(encoded));
        let workspace = std::path::absolute(workspace)?;
        let cache = if profile.cache {
            Some(Store::open(workspace.join("experiments/ntk.sqlite3"))?)
        } else {
            None
        };
        Ok(Self {
            profile,
            executable,
            model,
            resources,
            model_digest,
            exe_digest,
            identity,
            runs: workspace.join("runs"),
            cache,
            cancel,
            listener: None,
            recovery: None,
            deadline: None,
        })
    }
    /// Cap remaining wall time without altering request identity or cache compatibility.
    pub fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
    }
    pub fn on_progress(&mut self, f: impl Fn(&Checkpoint) + Send + Sync + 'static) {
        self.listener = Some(Box::new(f));
    }
    /// Bind one field save to the exact pending request in a scalar search.
    pub fn recover_next(&mut self, run: PathBuf, pending: &EvaluationRequest) -> Result<()> {
        let saved = Checkpoint::load(&run)?;
        ensure!(
            saved.state == monitor::State::Recoverable && saved.request == *pending,
            "recovery does not match the pending evaluation"
        );
        self.check(pending)?;
        self.recovery = Some(run);
        Ok(())
    }
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn identity(&self) -> &str {
        &self.identity
    }
    pub fn request(&self, parameters: BTreeMap<String, f64>) -> Result<EvaluationRequest> {
        let quantities = parameters
            .into_iter()
            .map(|(key, value)| {
                let unit = self
                    .profile
                    .inputs
                    .get(&key)
                    .with_context(|| format!("unknown parameter {key}"))?;
                Ok((key, Quantity::new(value, unit)))
            })
            .collect::<Result<_>>()?;
        let request = EvaluationRequest {
            parameters: quantities,
            model_id: self.profile.model_id.clone(),
            model_hash: self.identity.clone(),
            requested_accuracy: None,
            study: serde_json::json!({}),
            time_limit_ms: None,
            requested_outputs: self.profile.outputs.keys().cloned().collect(),
        };
        self.check(&request)?;
        Ok(request)
    }
    pub fn scalar_config(
        &self,
        target: f64,
        output: Option<&str>,
    ) -> Result<ntk_runtime::ManualConfig> {
        ensure!(
            self.profile.inputs.len() == 1,
            "scalar root search needs exactly one input"
        );
        let (param, unit) = self
            .profile
            .inputs
            .first_key_value()
            .context("missing parameter")?;
        let name = match output {
            Some(k) => k,
            None => {
                ensure!(
                    self.profile.outputs.len() == 1,
                    "select the output quantity"
                );
                self.profile.outputs.first_key_value().unwrap().0
            }
        };
        Ok(ntk_runtime::ManualConfig {
            model_id: self.profile.model_id.clone(),
            model_hash: self.identity.clone(),
            parameter_name: param.clone(),
            parameter_unit: unit.clone(),
            output_name: name.into(),
            output_unit: self
                .profile
                .outputs
                .get(name)
                .context("unknown output")?
                .clone(),
            target,
        })
    }
    fn check(&self, r: &EvaluationRequest) -> Result<()> {
        r.validate()?;
        ensure!(
            r.model_id == self.profile.model_id && r.model_hash == self.identity,
            "model/profile revision mismatch; start a new experiment"
        );
        ensure!(
            r.parameters.keys().eq(self.profile.inputs.keys()),
            "input names differ from profile"
        );
        for (k, v) in &r.parameters {
            ensure!(v.unit == self.profile.inputs[k], "wrong unit for {k}");
        }
        physics::check(&self.profile.physics, &r.parameters, true)?;
        ensure!(
            r.requested_outputs
                .iter()
                .all(|k| self.profile.outputs.contains_key(k)),
            "unknown requested output"
        );
        self.fidelity_parameters(r)?;
        Ok(())
    }
    fn fidelity_parameters(&self, r: &EvaluationRequest) -> Result<BTreeMap<String, Quantity>> {
        let Some(level) = r.study.get("fidelity") else {
            ensure!(
                matches!(self.profile.driver, Driver::Generic) || r.study == serde_json::json!({}),
                "unsupported batch study settings"
            );
            return Ok(BTreeMap::new());
        };
        ensure!(
            matches!(self.profile.driver, Driver::Generic)
                || r.study.as_object().is_some_and(|s| s.len() == 1),
            "unbound batch study settings"
        );
        let level: ntk_core::fidelity::FidelityLevel = serde_json::from_value(level.clone())?;
        level.validate()?;
        level
            .settings
            .into_iter()
            .map(|(key, value)| {
                let b = self
                    .profile
                    .fidelity_controls
                    .get(&key)
                    .with_context(|| format!("unsupported fidelity control {key}"))?;
                ensure!(b.unit == value.unit, "wrong fidelity unit for {key}");
                Ok((b.parameter.clone(), value))
            })
            .collect()
    }
    pub fn verified(&self, r: &EvaluationRequest, value: &EvaluationResult) -> Result<()> {
        self.check(r)?;
        value.validate_for(r)?;
        if let Some(limit) = self.profile.residual_limit {
            ensure!(
                value.convergence.residual.is_some_and(|v| v <= limit),
                "missing residual or residual above configured threshold {limit}"
            );
        }
        for key in &r.requested_outputs {
            ensure!(
                value.outputs[key].unit == self.profile.outputs[key],
                "wrong result unit for {key}"
            );
        }
        physics::check(&self.profile.physics, &value.outputs, false)
    }
    pub fn history(&self) -> Result<Vec<(EvaluationRequest, EvaluationResult)>> {
        let Some(cache) = &self.cache else {
            return Ok(Vec::new());
        };
        let values = cache.profile_evaluations(&self.identity)?;
        for (request, result) in &values {
            self.check(request)?;
            self.verified(request, result)?;
        }
        Ok(values)
    }

    /// The calling study journals its intent before this call. Persist a verified
    /// receipt before handing control back, including when the cache is disabled.
    pub fn evaluate_recorded(
        &self,
        r: &EvaluationRequest,
        receipt: &Path,
    ) -> Result<EvaluationResult> {
        if !receipt.is_file() {
            match self.evaluate_inner(r, Some(receipt), None) {
                Ok(value) => {
                    if !receipt.is_file() {
                        ntk_runtime::atomic_write(receipt, &serde_json::to_vec(&(r, &value))?)?;
                    }
                    return Ok(value);
                }
                Err(e) if !receipt.is_file() => return Err(e),
                Err(_) => {} // A verified result survived a later cache or cleanup failure.
            }
        }
        let (request, result): (EvaluationRequest, EvaluationResult) =
            serde_json::from_slice(&fs::read(receipt)?)?;
        ensure!(&request == r, "receipt belongs to another request");
        self.check(r)?;
        self.verified(r, &result)?;
        Ok(result)
    }

    fn evaluate_inner(
        &self,
        r: &EvaluationRequest,
        receipt: Option<&Path>,
        retry: Option<&Retry>,
    ) -> Result<EvaluationResult> {
        let lookup = Instant::now();
        self.check(r)
            .map_err(|e| failure::classify(e, FailureCode::InvalidInput))?;
        if self.cancel.load(Ordering::Relaxed) {
            return Err(
                ExecutionFailure::new(FailureCode::Cancelled, "calculation cancelled").into(),
            );
        }
        ensure!(
            hash_file(&self.executable)? == self.exe_digest,
            "executable changed; reopen the connection"
        );
        if let Some(cache) = self.cache.as_ref().filter(|_| retry.is_none()) {
            if let Some(mut value) = cache.cached_evaluation(r)? {
                // A miss validates the private staged files. A hit has no such copy.
                ensure!(
                    hash_file(&self.model)? == self.model_digest,
                    "model changed; reopen the connection"
                );
                for (name, (source, digest)) in &self.resources {
                    if source != &self.model {
                        ensure!(
                            hash_file(source)? == *digest,
                            "resource {name} changed; reopen the connection"
                        );
                    }
                }
                self.verified(r, &value)?;
                value
                    .metadata
                    .insert("source_elapsed_ms".into(), value.elapsed_ms.to_string());
                value.elapsed_ms = lookup.elapsed().as_millis().try_into().unwrap_or(u64::MAX);
                value.metadata.insert("cache".into(), "hit".into());
                return Ok(value);
            }
        }
        let dir = new_dir(&self.runs)?;
        let _active = ntk_runtime::lock_state(&dir.join("active"))?;
        let mut monitor = Monitor::start(self, &dir, r, retry)?;
        let result = self.execute(r, &dir, receipt, retry, &mut monitor);
        monitor.finish(&result)?;
        let (status, diagnostic) = match &result {
            Ok(_) => (FailureCode::Succeeded, None),
            Err(e) => (ExecutionFailure::code(e), Some(format!("{e:#}"))),
        };
        let record = serde_json::json!({"status":status,"diagnostic":diagnostic,"request":r,
            "model_sha256":self.model_digest,"solver_revision":self.profile.solver_revision,
            "ntk_version":env!("CARGO_PKG_VERSION"),"elapsed_ms":lookup.elapsed().as_millis(),"run_dir":dir,
            "stdout":"stdout.log","stderr":"stderr.log","result":result.as_ref().ok(),"source":"batch_solver"});
        ntk_runtime::atomic_write(
            &dir.join("execution.json"),
            &serde_json::to_vec_pretty(&record)?,
        )?;
        let result = result.with_context(|| format!("batch run {}", dir.display()))?;
        if let Some(cache) = &self.cache {
            cache.cache_evaluation(r, &result)?;
        }
        Ok(result)
    }
    fn execute(
        &self,
        r: &EvaluationRequest,
        dir: &Path,
        receipt: Option<&Path>,
        retry: Option<&Retry>,
        monitor: &mut Monitor<'_>,
    ) -> Result<EvaluationResult> {
        let profile = &self.profile;
        let start = Instant::now();
        let model_name = match profile.driver {
            Driver::Generic => "model.bin",
            Driver::ComsolBatch { .. } | Driver::ComsolMethod { .. } => "model.mph",
            Driver::MapdlBatch => "model.dat",
        };
        let model = dir.join(model_name);
        fs::copy(&self.model, &model)?;
        ensure!(
            hash_file(&model)? == self.model_digest,
            "model changed while copying"
        );
        for (name, (source, digest)) in &self.resources {
            let dest = dir.join(name);
            // A legacy generic profile may also declare its primary MPH as a named
            // resource. Both names refer to a private copy, never to the user's model.
            if profile.discard_input && source == &self.model {
                fs::hard_link(&model, &dest).or_else(|_| fs::copy(&model, &dest).map(|_| ()))?;
            } else {
                fs::copy(source, &dest)?;
            }
            ensure!(
                hash_file(&dest)? == *digest,
                "resource {name} changed while copying"
            );
        }
        let mut staged = r.clone();
        for rule in &profile.physics {
            if rule.source != physics::Source::Control {
                for key in rule.terms.keys() {
                    if !staged.requested_outputs.contains(key) {
                        staged.requested_outputs.push(key.clone());
                    }
                }
            }
        }
        fs::write(
            dir.join("request.json"),
            serde_json::to_vec_pretty(&staged)?,
        )?;
        let fidelity = self.fidelity_parameters(r)?;
        let mut model_parameters = r.parameters.clone();
        model_parameters.extend(fidelity.clone());
        let mut vars = BTreeMap::from([
            ("model".into(), model_name.into()),
            ("run_id".into(), run_id(dir).to_owned()),
            ("request".into(), "request.json".into()),
            ("output".into(), profile.output_file.clone()),
        ]);
        for (key, value) in &r.parameters {
            vars.insert(format!("param:{key}"), value.value.to_string());
        }
        for (name, q) in &fidelity {
            vars.insert(format!("fidelity:{name}"), q.value.to_string());
        }
        if let Some(acc) = r.requested_accuracy {
            vars.insert("accuracy".into(), acc.to_string());
        }
        if let Some(template) = &profile.input_template {
            vars.insert("input".into(), "input.txt".into());
            fs::write(dir.join("input.txt"), profile::render(template, &vars)?)?;
        }
        let driver_args: Vec<String> = match &profile.driver {
            Driver::Generic => vec![],
            Driver::ComsolBatch { study: tag } | Driver::ComsolMethod { tag } => vec![
                "-inputfile".into(),
                model_name.into(),
                "-outputfile".into(),
                "solved.mph".into(),
                if matches!(profile.driver, Driver::ComsolMethod { .. }) {
                    "-methodcall"
                } else {
                    "-study"
                }
                .into(),
                tag.clone(),
                "-pname".into(),
                model_parameters
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(","),
                "-plist".into(),
                model_parameters
                    .values()
                    .map(|q| {
                        if q.unit == "1" {
                            q.value.to_string()
                        } else {
                            format!("{}[{}]", q.value, q.unit)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(","),
            ],
            Driver::MapdlBatch => {
                vars.insert("input".into(), "input.dat".into());
                let source = fs::read_to_string(&model).context("expected UTF-8 APDL deck")?;
                fs::write(dir.join("input.dat"), profile::render(&source, &vars)?)?;
                ["-b", "-i", "input.dat", "-o", "mapdl.log", "-j", "ntk"]
                    .map(str::to_owned)
                    .to_vec()
            }
        };
        let mut args = profile.prefix_args.clone();
        args.extend(driver_args);
        if profile.mph == Some(Mph::Suppress) {
            args.push("-nosave".into());
        }
        if (profile.export.is_some() || profile.mph.is_some())
            && matches!(
                profile.driver,
                Driver::ComsolBatch { .. } | Driver::ComsolMethod { .. }
            )
            && !profile
                .args
                .iter()
                .chain(&profile.prefix_args)
                .any(|a| a == "-batchlog")
        {
            args.extend(["-batchlog".to_owned(), "comsol.log".to_owned()]);
        }
        for a in &profile.args {
            args.push(profile::render(a, &vars)?);
        }
        if let Some(retry) = retry {
            if let Some(path) = &retry.recovery {
                let staged = dir.join("resume.bin");
                fs::copy(path, &staged)?;
                let save = retry
                    .previous
                    .saved
                    .as_ref()
                    .context("missing recovery manifest")?;
                ensure!(
                    hash_file(&staged)? == save.sha256,
                    "recovery changed while copying"
                );
                let control = profile
                    .supervision
                    .as_ref()
                    .context("recovery unavailable")?;
                vars.insert("recovery".into(), "resume.bin".into());
                for arg in &control.recovery_args {
                    args.push(profile::render(arg, &vars)?);
                }
            }
        }
        let limit = monitor.remaining();
        fs::write(
            dir.join("launch.json"),
            serde_json::to_vec_pretty(
                &serde_json::json!({"executable":self.executable,"arguments":args,"cwd":dir,"timeout_ms":limit.as_millis(),"identity":self.identity}),
            )?,
        )?;
        let _slot = profile
            .limits
            .as_ref()
            .map(|l| {
                l.acquire(
                    &self
                        .runs
                        .parent()
                        .context("missing workspace")?
                        .join("resource-pools"),
                    &self.cancel,
                    &dir.join("stop.json"),
                    limit,
                )
            })
            .transpose()?;
        let mut command = if let Some(l) = &profile.limits {
            l.command(&self.executable)?
        } else {
            Command::new(&self.executable)
        };

        #[cfg(windows)]
        if matches!(
            profile.driver,
            Driver::ComsolBatch { .. } | Driver::ComsolMethod { .. }
        ) {
            let bin = self
                .executable
                .parent()
                .context("missing COMSOL installation directory")?;
            let inherited = std::env::var_os("PATH").unwrap_or_default();
            command.env(
                "PATH",
                std::env::join_paths(
                    std::iter::once(bin.to_owned()).chain(std::env::split_paths(&inherited)),
                )?,
            );
        }
        command
            .current_dir(dir)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(File::create(dir.join("stdout.log"))?)
            .stderr(File::create(dir.join("stderr.log"))?);
        if self.cancel.load(Ordering::Relaxed) || dir.join("stop.json").try_exists()? {
            return Err(
                ExecutionFailure::new(FailureCode::Cancelled, "calculation cancelled").into(),
            );
        }
        if monitor.remaining().is_zero() {
            return Err(ExecutionFailure::new(
                FailureCode::Timeout,
                "solver timeout before launch",
            )
            .into());
        }
        let mut child = command.group_spawn().map_err(|e| {
            ExecutionFailure::new(
                FailureCode::LaunchFailed,
                format!("starting configured executable: {e}"),
            )
        })?;
        if let Some(receipt) = receipt {
            if let Err(e) = ntk_runtime::atomic_write(
                &receipt.with_extension("launched"),
                dir.to_string_lossy().as_bytes(),
            ) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.into());
            }
        }
        if let Err(e) = monitor.wait(&mut child, &self.cancel) {
            // A journal error must never leave a live solver behind.
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = child.kill();
                let _ = child.wait();
            }
            return Err(e);
        }
        let wire = output::read(dir, profile)
            .map_err(|e| failure::classify(e, FailureCode::ExportFailed))?;
        if wire.status != ntk_core::EvaluationStatus::Succeeded {
            return Err(ExecutionFailure::new(
                wire.status.into(),
                format!(
                    "evaluation status is {:?}: {}",
                    wire.status,
                    wire.diagnostics.join(", ")
                ),
            )
            .into());
        }
        if !wire.convergence.converged
            || profile
                .residual_limit
                .is_some_and(|limit| wire.convergence.residual.is_none_or(|v| v > limit))
        {
            return Err(ExecutionFailure::new(
                FailureCode::NonConverged,
                "solver did not converge or missed residual threshold",
            )
            .into());
        }
        monitor.converged()?;
        let mut value = EvaluationResult {
            inputs: r.parameters.clone(),
            outputs: wire.outputs,
            status: wire.status,
            convergence: wire.convergence,
            diagnostics: wire.diagnostics,
            elapsed_ms: start.elapsed().as_millis().try_into().unwrap_or(u64::MAX),
            metadata: BTreeMap::from([
                ("adapter".into(), format!("{:?}", profile.driver)),
                (
                    "adapter_version".into(),
                    adapter_version(&self.profile).into(),
                ),
                ("solver_revision".into(), profile.solver_revision.clone()),
                ("model_hash".into(), self.identity.clone()),
                ("model_sha256".into(), self.model_digest.clone()),
                ("ntk_version".into(), env!("CARGO_PKG_VERSION").into()),
                ("run_dir".into(), dir.display().to_string()),
                ("cache".into(), "miss".into()),
            ]),
        };
        self.verified(r, &value)
            .map_err(|e| failure::classify(e, FailureCode::ExportFailed))?;
        if profile.mph == Some(Mph::Retain) {
            let mph = dir.join("solved.mph").symlink_metadata();
            if !mph.is_ok_and(|f| f.is_file() && f.len() > 0) {
                return Err(ExecutionFailure::new(
                    FailureCode::ExportFailed,
                    "expected saved solved.mph",
                )
                .into());
            }
        }
        if profile.mph == Some(Mph::DiscardAfterSuccess) {
            if let Err(e) = fs::remove_file(dir.join("solved.mph")) {
                if e.kind() != io::ErrorKind::NotFound {
                    value
                        .diagnostics
                        .push(format!("could not discard solved.mph: {e}"));
                }
            }
        }
        if let Some(receipt) = receipt {
            ntk_runtime::atomic_write(receipt, &serde_json::to_vec(&(r, &value))?)?;
        }
        if profile.discard_input {
            let aliases = self
                .resources
                .iter()
                .filter(|(_, (source, _))| source == &self.model)
                .map(|(name, _)| dir.join(name));
            for path in std::iter::once(model).chain(aliases) {
                if let Err(e) = fs::remove_file(&path) {
                    if e.kind() != io::ErrorKind::NotFound {
                        value
                            .diagnostics
                            .push(format!("could not remove {}: {e}", path.display()));
                    }
                }
            }
        }
        Ok(value)
    }
}
impl Solver for BatchSolver {
    fn capabilities(&self) -> SolverCapabilities {
        SolverCapabilities {
            name: format!("{:?}", self.profile.driver),
            version: adapter_version(&self.profile).into(),
            supports_batch: true,
            supports_cancellation: true,
        }
    }
    fn validate(&self, r: &EvaluationRequest) -> Result<(), SolverError> {
        self.check(r)
            .map_err(|e| SolverError::Validation(format!("{e:#}")))
    }
    fn evaluate(&mut self, r: &EvaluationRequest) -> Result<EvaluationResult, SolverError> {
        let value = match self.recovery.take() {
            Some(run) => self.retry_checked(&run, true, Some(r)),
            None => self.evaluate_inner(r, None, None),
        };
        value.map_err(|e| SolverError::Execution {
            code: ExecutionFailure::code(&e),
            message: format!("{e:#}"),
        })
    }
}
