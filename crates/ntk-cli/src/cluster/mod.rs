//! Controller and one-shot workers. The data stream never supplies an executable or a script.
mod scheduler;
mod transport;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_PACKET: u64 = 32 * 1024 * 1024;

#[derive(clap::Subcommand)]
pub enum Action {
    /// Run or resume a controller registry using an operator-reviewed plan.
    Run {
        #[arg(long)]
        plan: PathBuf,
        #[arg(long)]
        workspace: PathBuf,
        /// Optional local OpenSSH configuration, independent of job data.
        #[arg(long)]
        ssh_config: Option<PathBuf>,
    },
    /// Serve one job on stdin/stdout. Only enable for trusted controllers.
    Worker,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    workers: Vec<Worker>,
    jobs: Vec<Job>,
    #[serde(default)]
    licenses: BTreeMap<String, usize>,
    lease_ms: u64,
    timeout_ms: u64,
    attempts: usize,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Worker {
    name: String,
    #[serde(default)]
    transport: Transport,
    resources: Resources,
    speed: f64,
    transfer_mib_s: f64,
}

#[derive(Deserialize, Clone, Default)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Transport {
    #[default]
    Local,
    Ssh {
        host: String,
    },
    Podman {
        image: String,
    },
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
struct Resources {
    cpu: usize,
    ram_mib: u64,
    #[serde(default)]
    gpus: usize,
    #[serde(default)]
    vram_mib: u64,
    #[serde(default)]
    software: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    id: String,
    priority: i32,
    expected_ms: u64,
    #[serde(default)]
    transfer_bytes: u64,
    needs: Resources,
    license: Option<String>,
    task: Task,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Task {
    Study {
        job: Value,
    },
    Solver {
        profile: String,
        identity: String,
        parameters: BTreeMap<String, f64>,
    },
}

fn simple(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.starts_with('-')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn hash<T: Serialize>(v: &T) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(v)?)))
}

impl Task {
    fn key(&self) -> Result<String> {
        hash(&(VERSION, self))
    }
    fn validate(&self) -> Result<()> {
        match self {
            Task::Study { job } => {
                let kind = job["kind"].as_str().context("missing study kind")?;
                ensure!(
                    matches!(
                        kind,
                        "integrate"
                            | "interpolate"
                            | "approximate"
                            | "sensitivity"
                            | "convergence"
                            | "fidelity_gp"
                            | "recommend"
                            | "mesh_convergence"
                            | "refine_mesh"
                            | "discover"
                            | "calibrate"
                            | "uncertainty"
                            | "gaussian_process"
                            | "ahgp"
                    ) && job.get("active").is_none()
                        && job.get("prediction").is_none(),
                    "worker requires a self-contained study without file or solver access"
                );
            }
            Task::Solver {
                profile, identity, ..
            } => ensure!(
                simple(profile)
                    && identity
                        .strip_prefix("sha256:")
                        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
                "invalid registered solver name or identity"
            ),
        }
        Ok(())
    }
}

impl Resources {
    fn valid(&self) -> bool {
        self.cpu > 0 && self.ram_mib > 0 && (self.gpus > 0 || self.vram_mib == 0)
    }
    fn fits(&self, m: &Self) -> bool {
        self.cpu <= m.cpu
            && self.ram_mib <= m.ram_mib
            && self.gpus <= m.gpus
            && self.vram_mib <= m.vram_mib
            && self.software.is_subset(&m.software)
    }
}

impl Plan {
    fn validate(&self) -> Result<()> {
        ensure!(
            (1..=64).contains(&self.workers.len())
                && (1..=10_000).contains(&self.jobs.len())
                && self.lease_ms >= 500
                && self.timeout_ms >= self.lease_ms
                && (1..=10).contains(&self.attempts),
            "invalid worker, job, lease or retry limits"
        );
        let mut names = BTreeSet::new();
        for w in &self.workers {
            ensure!(
                simple(&w.name)
                    && names.insert(&w.name)
                    && w.speed > 0.
                    && w.transfer_mib_s > 0.
                    && w.resources.valid(),
                "invalid worker"
            );
            match &w.transport {
                Transport::Ssh { host } => ensure!(simple(host), "use an OpenSSH host alias"),
                Transport::Podman { image } => ensure!(
                    !image.is_empty()
                        && !image.starts_with('-')
                        && image
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"-_.:/@".contains(&c)),
                    "invalid image name"
                ),
                Transport::Local => (),
            }
        }
        names.clear();
        for j in &self.jobs {
            ensure!(
                simple(&j.id)
                    && names.insert(&j.id)
                    && j.needs.valid()
                    && self.workers.iter().any(|w| j.needs.fits(&w.resources))
                    && j.license
                        .as_ref()
                        .is_none_or(|k| self.licenses.get(k).is_some_and(|&n| n > 0)),
                "unserviceable or duplicate job {}",
                j.id
            );
            j.task.validate()?;
            ensure!(
                serde_json::to_vec(&j.task)?.len() as u64 <= MAX_PACKET / 2,
                "task exceeds 16 MiB"
            );
        }
        Ok(())
    }
}

pub fn dispatch(action: Action) -> Result<()> {
    match action {
        Action::Worker => transport::worker(),
        Action::Run {
            plan,
            workspace,
            ssh_config,
        } => {
            let plan: Plan = serde_json::from_slice(&fs::read(plan)?)?;
            plan.validate()?;
            let cancelled = Arc::new(AtomicBool::new(false));
            let flag = cancelled.clone();
            ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
            let report = scheduler::run(plan, &workspace, ssh_config, cancelled)?;
            super::print_json(&report)?;
            ensure!(
                report["complete"] == true,
                "cluster incomplete, inspect registry and retry failed jobs"
            );
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_transport_names_and_task_access() {
        for value in ["-V", "../model", "a b", "a/b", "host@attacker"] {
            assert!(!simple(value));
        }
        let task = Task::Study {
            job: json!({"kind":"adapt_line_mesh"}),
        };
        assert!(task.validate().is_err());
        let task = Task::Study {
            job: json!({"kind":"ahgp","active":{}}),
        };
        assert!(task.validate().is_err());
    }
    #[test]
    fn resource_compatibility_is_conjunctive() {
        let mut r = Resources {
            cpu: 2,
            ram_mib: 256,
            gpus: 1,
            vram_mib: 2048,
            software: BTreeSet::from(["sim".to_owned()]),
        };
        let worker = r.clone();
        assert!(r.fits(&worker));
        r.vram_mib += 1;
        assert!(!r.fits(&worker));
        r.vram_mib = 0;
        r.software.insert("module".to_owned());
        assert!(!r.fits(&worker));
    }
}
