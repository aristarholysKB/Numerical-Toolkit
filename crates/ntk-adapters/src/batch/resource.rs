//! Cross-process admission within a workspace. The OS releases locks if the parent exits.
use super::failure::{ExecutionFailure, FailureCode};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    path::Path,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// Profiles that consume the same licenses should share this name and slot count.
    pub pool: String,
    pub slots: usize,
    pub threads: Option<usize>,
    pub memory_mib: Option<u64>,
}
impl Limits {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            super::profile::simple_name(&self.pool)
                && (1..=1024).contains(&self.slots)
                && self.threads.is_none_or(|n| n > 0)
                && self
                    .memory_mib
                    .is_none_or(|n| n > 0 && n <= u64::MAX / (1024 * 1024)),
            "invalid resource limits"
        );
        Ok(())
    }
    pub(super) fn acquire(
        &self,
        dir: &Path,
        cancel: &AtomicBool,
        stop: &Path,
        limit: Duration,
    ) -> Result<File> {
        let dir = dir.join(&self.pool);
        fs::create_dir_all(&dir)?;
        let start = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) || stop.try_exists()? {
                return Err(ExecutionFailure::new(
                    FailureCode::Cancelled,
                    "cancelled while waiting for a resource slot",
                )
                .into());
            }
            for i in 0..self.slots {
                let file = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .truncate(false)
                    .create(true)
                    .open(dir.join(format!("{i}.lock")))?;
                match file.try_lock() {
                    Ok(()) => return Ok(file),
                    Err(std::fs::TryLockError::WouldBlock) => {}
                    Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
                }
            }
            if start.elapsed() >= limit {
                return Err(
                    ExecutionFailure::new(FailureCode::Timeout, "resource queue timeout").into(),
                );
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
    pub(super) fn command(&self, program: &Path) -> Result<Command> {
        let mut cmd = Command::new(program);
        #[cfg(target_os = "linux")]
        if let Some(mib) = self.memory_mib {
            let path = Path::new("/usr/bin/prlimit");
            ensure!(
                path.is_file(),
                "Linux memory limit requires util-linux prlimit"
            );
            cmd = Command::new(path);
            cmd.arg(format!("--as={}", mib * 1024 * 1024))
                .arg("--")
                .arg(program);
        }
        if let Some(n) = self.threads {
            for key in [
                "RAYON_NUM_THREADS",
                "OMP_NUM_THREADS",
                "OPENBLAS_NUM_THREADS",
                "MKL_NUM_THREADS",
            ] {
                cmd.env(key, n.to_string());
            }
        }
        Ok(cmd)
    }
}
pub fn host_resources() -> serde_json::Value {
    let threads = thread::available_parallelism().ok().map(|n| n.get());
    #[cfg(target_os = "linux")]
    let gpu = fs::read_dir("/sys/class/drm").ok().map(|entries| {
        entries.flatten().any(|e| {
            let name = e.file_name();
            let n = name.to_string_lossy();
            n.strip_prefix("card")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        })
    });
    #[cfg(not(target_os = "linux"))]
    let gpu: Option<bool> = None;
    serde_json::json!({"available_threads":threads,"drm_gpu_visible":gpu,"memory_limit_enforced":cfg!(target_os="linux"),"thread_limit":"cooperative solver environment"})
}
