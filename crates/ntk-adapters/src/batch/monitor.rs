//! A run is one attempt. Replaying a verified value, starting over and continuing a saved field are distinct.
use super::{
    failure::classify,
    geometry::Gates,
    hash_file,
    progress::{ProcessUsage, Resources, Sample, Stream},
    read_json, run_id, BatchSolver, Driver, ExecutionFailure, FailureCode, Profile,
};
use anyhow::{ensure, Context, Result};
use command_group::GroupChild;
use ntk_core::EvaluationRequest;
use ntk_runtime::atomic_write;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Supervision {
    pub grace_ms: Option<u64>,
    pub wall_budget_ms: Option<u64>,
    pub study_tag: Option<String>,
    pub solver_tag: Option<String>,
    #[serde(default)]
    pub recovery_args: Vec<String>,
}

impl Supervision {
    pub(super) fn validate(&self, driver: &Driver) -> Result<()> {
        ensure!(
            self.wall_budget_ms != Some(0) && self.grace_ms.is_none_or(|t| t <= 3_600_000),
            "positive wall budget and up to one hour of stop grace required"
        );
        for t in self.study_tag.iter().chain(&self.solver_tag) {
            ensure!(
                super::profile::simple_name(t),
                "invalid study or solver tag"
            );
        }
        if let Driver::ComsolBatch { study } = driver {
            ensure!(
                self.study_tag.as_ref().is_none_or(|t| t == study),
                "conflicting study tag"
            );
        }
        if !self.recovery_args.is_empty() {
            ensure!(
                matches!(driver, Driver::Generic)
                    && self
                        .recovery_args
                        .iter()
                        .any(|a| a.contains("{{recovery}}")),
                "recovery requires a compatible generic provider with a {{recovery}} argument"
            );
            for arg in &self.recovery_args {
                super::profile::render(
                    arg,
                    &std::collections::BTreeMap::from([("recovery".into(), "resume.bin".into())]),
                )?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Pending,
    Running,
    Stopping,
    Stopped,
    Recoverable,
    Resuming,
    Partial,
    Cancelled,
    TimedOut,
    Failed,
    InvalidPhysics,
    Converged,
    Completed,
}

impl State {
    pub fn active(self) -> bool {
        matches!(
            self,
            Self::Pending | Self::Running | Self::Stopping | Self::Resuming | Self::Converged
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Save {
    pub run_id: String,
    pub solver_revision: String,
    pub model_sha256: String,
    pub physical_seconds: f64,
    pub file: String,
    pub sha256: String,
}

impl Save {
    fn verify(&self, dir: &Path, solver_revision: &str, digest: &str) -> Result<PathBuf> {
        ensure!(
            self.run_id == run_id(dir)
                && self.model_sha256 == digest
                && self.solver_revision == solver_revision
                && self.physical_seconds.is_finite()
                && self.physical_seconds >= 0.
                && super::profile::simple_name(&self.file)
                && self.file.starts_with("save-")
                && self.file.ends_with(".bin"),
            "incompatible recovery manifest"
        );
        let path = dir.join(&self.file);
        let info = path.symlink_metadata()?;
        ensure!(
            info.is_file() && info.len() > 0 && hash_file(&path)? == self.sha256,
            "invalid recovery payload"
        );
        Ok(path)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Checkpoint {
    pub version: u32,
    pub experiment_id: String,
    pub run_id: String,
    pub parent_run: Option<String>,
    pub mode: String,
    pub request: EvaluationRequest,
    pub solver_revision: String,
    pub model_sha256: String,
    pub driver: Driver,
    pub study_tag: Option<String>,
    pub solver_tag: Option<String>,
    pub state: State,
    pub history: Vec<(u64, State)>,
    pub elapsed_ms: u64,
    pub remaining_ms: u64,
    pub budget_ms: u64,
    pub previous_ms: u64,
    pub progress: Option<Sample>,
    pub resources: Resources,
    pub saved: Option<Save>,
    pub eta_seconds: Option<[f64; 3]>,
    pub reason: Option<String>,
    pub forced: bool,
}

impl Checkpoint {
    /// Compact desktop and terminal summary. Unknown measurements are left blank.
    pub fn summary(&self) -> String {
        let mut lines = vec![format!(
            "{} · {:?} · {:.2} s · {:.2} s left",
            self.run_id,
            self.state,
            self.elapsed_ms as f64 / 1000.,
            self.remaining_ms as f64 / 1000.
        )];
        if let Some(p) = &self.progress {
            lines.push(p.stage.clone());
            if let Some(t) = p.simulation_seconds {
                lines.push(format!("Simulation {t} s"));
            }
            if let Some(i) = p.iterations {
                lines.push(format!("Iteration {i}"));
            }
            if let Some(r) = p.residual {
                lines.push(format!("Residual {r:.4e}"));
            }
        }
        if let Some(save) = &self.saved {
            lines.push(format!("Saved {} s", save.physical_seconds));
        }
        if let Some([low, mid, high]) = self.eta_seconds {
            lines.push(format!("ETA {mid:.1} s ({low:.1}–{high:.1} s)"));
        }
        let r = &self.resources;
        if let Some(t) = r.threads {
            lines.push(format!("{t} threads"));
        }
        for (name, value) in [("CPU", r.cpu_percent), ("GPU", r.gpu_percent)] {
            if let Some(v) = value {
                lines.push(format!("{name} {v:.1}%"));
            }
        }
        for (name, value) in [("RAM", r.ram_bytes), ("VRAM", r.vram_bytes)] {
            if let Some(v) = value {
                lines.push(format!("{name} {:.1} MiB", v as f64 / 1048576.));
            }
        }
        lines.join(" · ")
    }

    pub fn load(dir: &Path) -> Result<Self> {
        let checkpoint: Self = read_json(&dir.join("checkpoint.json"))?;
        ensure!(
            checkpoint.version == 1
                && !checkpoint.run_id.is_empty()
                && checkpoint.run_id == run_id(dir),
            "wrong run checkpoint"
        );
        Ok(checkpoint)
    }
    pub fn request_stop(dir: &Path) -> Result<()> {
        ensure!(Self::load(dir)?.state.active(), "run already finished");
        atomic_write(&dir.join("stop.json"), br#"{"reason":"user_request"}"#)?;
        Ok(())
    }
}

pub(super) struct Retry {
    pub previous: Checkpoint,
    pub recovery: Option<PathBuf>,
}

pub(super) struct Monitor<'a> {
    dir: &'a Path,
    profile: &'a Profile,
    started: Instant,
    limit: Duration,
    control: Supervision,
    checkpoint: Checkpoint,
    stream: Stream,
    gates: Gates,
    usage: ProcessUsage,
    listener: Option<&'a super::Listener>,
}

impl<'a> Monitor<'a> {
    pub fn start(
        solver: &'a BatchSolver,
        dir: &'a Path,
        request: &EvaluationRequest,
        retry: Option<&Retry>,
    ) -> Result<Self> {
        let profile = solver.profile();
        let control = profile.supervision.clone().unwrap_or_default();
        let limit = request
            .time_limit_ms
            .unwrap_or(profile.timeout_ms)
            .min(profile.timeout_ms);
        let parent = retry.map(|r| &r.previous);
        let continuing = retry.is_some_and(|r| r.recovery.is_some());
        let previous_ms = parent.map_or(0, |p| p.previous_ms.saturating_add(p.elapsed_ms));
        let budget = control
            .wall_budget_ms
            .map_or(limit, |b| limit.min(b.saturating_sub(previous_ms)));
        let budget = solver.deadline.map_or(budget, |end| {
            budget.min(end.saturating_duration_since(Instant::now()).as_millis() as u64)
        });
        ensure!(budget > 0, "experiment wall budget exhausted");
        let run = run_id(dir).to_owned();
        let checkpoint = Checkpoint {
            version: 1,
            experiment_id: parent.map_or_else(|| run.clone(), |p| p.experiment_id.clone()),
            run_id: run,
            parent_run: parent.map(|p| p.run_id.clone()),
            mode: if continuing {
                "recover"
            } else if retry.is_some() {
                "restart"
            } else {
                "start"
            }
            .into(),
            request: request.clone(),
            solver_revision: profile.solver_revision.clone(),
            model_sha256: solver.model_digest.clone(),
            driver: profile.driver.clone(),
            study_tag: match &profile.driver {
                Driver::ComsolBatch { study } => Some(study.clone()),
                _ => control.study_tag.clone(),
            },
            solver_tag: control.solver_tag.clone(),
            state: State::Pending,
            history: vec![],
            elapsed_ms: 0,
            remaining_ms: budget,
            budget_ms: budget,
            previous_ms,
            progress: None,
            saved: None,
            resources: Resources::default(),
            eta_seconds: None,
            reason: None,
            forced: false,
        };
        let mut monitor = Self {
            dir,
            profile,
            started: Instant::now(),
            limit: Duration::from_millis(budget),
            control,
            checkpoint,
            stream: Stream::default(),
            gates: Gates::default(),
            usage: ProcessUsage::default(),
            listener: solver.listener.as_ref(),
        };
        monitor.transition(if continuing {
            State::Resuming
        } else {
            State::Pending
        })?;
        Ok(monitor)
    }

    pub fn remaining(&self) -> Duration {
        self.limit.saturating_sub(self.started.elapsed())
    }

    fn transition(&mut self, state: State) -> Result<()> {
        let elapsed = self.started.elapsed().as_millis() as u64;
        let checkpoint = &mut self.checkpoint;
        if checkpoint
            .history
            .last()
            .is_none_or(|(_, old)| *old != state)
        {
            checkpoint.history.push((elapsed, state));
        }
        checkpoint.state = state;
        checkpoint.elapsed_ms = elapsed;
        checkpoint.remaining_ms = checkpoint.budget_ms.saturating_sub(elapsed);
        checkpoint.progress.clone_from(&self.stream.last);
        checkpoint.eta_seconds = self.stream.eta_seconds;
        atomic_write(
            &self.dir.join("checkpoint.json"),
            &serde_json::to_vec_pretty(checkpoint)?,
        )?;
        if let Some(send) = self.listener {
            send(checkpoint);
        }
        Ok(())
    }

    fn check_save(&mut self) -> Result<()> {
        let path = self.dir.join("save.json");
        if self.control.recovery_args.is_empty() || !path.try_exists()? {
            return Ok(());
        }
        let save: Save = read_json(&path)?;
        if let Some(previous) = &self.checkpoint.saved {
            if previous == &save {
                return Ok(());
            }
            ensure!(
                save.physical_seconds >= previous.physical_seconds && save.file != previous.file,
                "recovery must advance into a new immutable file"
            );
        }
        save.verify(
            self.dir,
            &self.checkpoint.solver_revision,
            &self.checkpoint.model_sha256,
        )?;
        self.checkpoint.saved = Some(save);
        self.transition(self.checkpoint.state)
    }

    fn inspect(&mut self, finished: bool) -> Result<()> {
        self.check_save()?;
        if let Some(policy) = &self.profile.geometry {
            self.gates
                .poll(policy, self.dir, finished)
                .map_err(|e| classify(e, FailureCode::InvalidGeometry))?;
        }
        if self.profile.supervision.is_some()
            || self.profile.physics.iter().any(|r| r.persistence.is_some())
        {
            let observation = self
                .stream
                .poll(self.dir, self.profile, finished)
                .map_err(|e| classify(e, FailureCode::ExportFailed))?;
            if let Some(violation) = observation {
                return Err(ExecutionFailure::new(
                    FailureCode::InvalidPhysics,
                    serde_json::to_string(&violation)?,
                )
                .into());
            }
        }
        Ok(())
    }

    fn stop_reason(&self, cancel: &AtomicBool) -> Option<ExecutionFailure> {
        if cancel.load(Ordering::Relaxed) {
            Some(ExecutionFailure::new(
                FailureCode::Cancelled,
                "calculation cancelled",
            ))
        } else if self.dir.join("stop.json").is_file() {
            Some(ExecutionFailure::new(
                FailureCode::Cancelled,
                "user stop requested",
            ))
        } else if self.remaining().is_zero() {
            let budget = self.control.wall_budget_ms.is_some_and(|b| {
                b.saturating_sub(self.checkpoint.previous_ms) <= self.checkpoint.budget_ms
            });
            Some(ExecutionFailure::new(
                FailureCode::Timeout,
                if budget {
                    "wall budget exhausted"
                } else {
                    "solver timeout"
                },
            ))
        } else {
            None
        }
    }

    pub fn wait(&mut self, child: &mut GroupChild, cancel: &AtomicBool) -> Result<()> {
        self.transition(State::Running)?;
        let mut next = Instant::now();
        loop {
            let status = child.try_wait()?;
            let observed = self.inspect(status.is_some());
            let stop = self
                .stop_reason(cancel)
                .map(anyhow::Error::from)
                .or_else(|| observed.err());
            if let Some(reason) = stop {
                self.checkpoint.reason = Some(format!("{reason:#}"));
                if status.is_none() {
                    self.stop(child)?;
                }
                return Err(reason);
            }
            if let Some(status) = status {
                if !status
                    .code()
                    .is_some_and(|code| self.profile.success_codes.contains(&code))
                {
                    let code = status
                        .code()
                        .and_then(|code| self.profile.exit_status.get(&code))
                        .copied()
                        .map(FailureCode::from)
                        .unwrap_or(FailureCode::UnknownError);
                    return Err(ExecutionFailure::new(
                        code,
                        format!("unexpected exit status {status}"),
                    )
                    .into());
                }
                return Ok(());
            }
            if Instant::now() >= next {
                let metrics = self
                    .stream
                    .last
                    .as_ref()
                    .map(|s| s.resources.clone())
                    .unwrap_or_default();
                self.checkpoint.resources = self.usage.measure(child.id(), metrics);
                self.transition(State::Running)?;
                next = Instant::now() + Duration::from_millis(300);
            }
            std::thread::sleep(Duration::from_millis(10).min(self.remaining()));
        }
    }

    fn stop(&mut self, child: &mut GroupChild) -> Result<()> {
        self.transition(State::Stopping)?;
        let path = self.dir.join("stop.json");
        if !path.try_exists()? {
            atomic_write(
                &path,
                &serde_json::to_vec(&serde_json::json!({"reason":self.checkpoint.reason}))?,
            )?;
        }
        let grace = Duration::from_millis(self.control.grace_ms.unwrap_or(250));
        let start = Instant::now();
        while child.try_wait()?.is_none() {
            if start.elapsed() >= grace {
                self.checkpoint.forced = true;
                child
                    .kill()
                    .context("terminating process group after grace period")?;
                child.wait()?;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.transition(State::Stopped)?;
        self.check_save()
    }

    pub fn converged(&mut self) -> Result<()> {
        self.transition(State::Converged)
    }

    pub fn finish<T>(&mut self, result: &Result<T>) -> Result<()> {
        let Err(error) = result else {
            return self.transition(State::Completed);
        };
        self.checkpoint.reason = Some(format!("{error:#}"));
        let state = match ExecutionFailure::code(error) {
            FailureCode::InvalidPhysics => State::InvalidPhysics,
            FailureCode::Timeout => State::TimedOut,
            FailureCode::Cancelled => State::Cancelled,
            FailureCode::NonConverged => State::Partial,
            _ => State::Failed,
        };
        self.transition(state)?;
        if self.checkpoint.saved.is_some()
            && matches!(
                state,
                State::Cancelled | State::TimedOut | State::Partial | State::Failed
            )
        {
            self.transition(State::Recoverable)?;
        }
        Ok(())
    }
}

impl BatchSolver {
    /// Resume one compatible provider save or explicitly start a fresh attempt.
    pub fn retry(&self, dir: &Path, recover: bool) -> Result<ntk_core::EvaluationResult> {
        self.retry_checked(dir, recover, None)
    }

    pub(super) fn retry_checked(
        &self,
        dir: &Path,
        recover: bool,
        expected: Option<&EvaluationRequest>,
    ) -> Result<ntk_core::EvaluationResult> {
        let dir = dir.canonicalize()?;
        ensure!(
            dir.parent() == Some(self.runs.canonicalize()?.as_path()),
            "run lies outside workspace"
        );
        let _lock = ntk_runtime::lock_state(&dir.join("active"))?;
        let previous = Checkpoint::load(&dir)?;
        ensure!(
            expected.is_none_or(|r| r == &previous.request),
            "pending request differs from the saved evaluation"
        );
        self.check(&previous.request)?;
        ensure!(
            previous.solver_revision == self.profile.solver_revision
                && previous.model_sha256 == self.model_digest,
            "model or solver revision changed"
        );
        ensure!(
            !previous.state.active() && previous.state != State::Completed,
            "expected an interrupted run"
        );
        let receipt = dir.join("retry.receipt");
        if receipt.is_file() {
            return self.evaluate_recorded(&previous.request, &receipt);
        }
        let recovery = if recover {
            ensure!(
                previous.state == State::Recoverable
                    && self
                        .profile
                        .supervision
                        .as_ref()
                        .is_some_and(|s| !s.recovery_args.is_empty()),
                "provider has no verified recovery for this run"
            );
            let save = previous.saved.as_ref().context("missing confirmed save")?;
            Some(save.verify(&dir, &self.profile.solver_revision, &self.model_digest)?)
        } else {
            None
        };
        let retry = Retry { previous, recovery };
        if let Some(budget) = self
            .profile
            .supervision
            .as_ref()
            .and_then(|s| s.wall_budget_ms)
        {
            ensure!(
                retry
                    .previous
                    .previous_ms
                    .saturating_add(retry.previous.elapsed_ms)
                    < budget,
                "experiment wall budget exhausted"
            );
        }
        let launched = receipt.with_extension("launched");
        if launched.is_file() {
            let child = std::fs::read_to_string(&launched)?;
            anyhow::bail!("this attempt already has a successor, inspect or retry {child}");
        }
        self.evaluate_inner(&retry.previous.request, Some(&receipt), Some(&retry))
    }
}
