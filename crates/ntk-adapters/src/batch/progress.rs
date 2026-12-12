//! Provider reports are independent of stdout. A progress sample is never a checkpoint.
use super::{physics, Profile};
use anyhow::{ensure, Context, Result};
use ntk_core::Quantity;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub sequence: u64,
    pub stage: String,
    pub simulation_seconds: Option<f64>,
    pub iterations: Option<u64>,
    pub residual: Option<f64>,
    pub fraction: Option<f64>,
    #[serde(default)]
    pub confirmed: bool,
    #[serde(default)]
    pub outputs: BTreeMap<String, Quantity>,
    #[serde(default)]
    pub resources: Resources,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resources {
    pub cpu_percent: Option<f64>,
    pub gpu_percent: Option<f64>,
    pub ram_bytes: Option<u64>,
    pub vram_bytes: Option<u64>,
    pub threads: Option<u64>,
}

#[derive(Default)]
pub(super) struct ProcessUsage {
    #[cfg(target_os = "linux")]
    previous: Option<(Instant, u64)>,
}

impl ProcessUsage {
    #[cfg(target_os = "linux")]
    pub fn measure(&mut self, pid: u32, mut values: Resources) -> Resources {
        use std::fs;
        let base = format!("/proc/{pid}");
        if let Ok(data) = fs::read_to_string(format!("{base}/status")) {
            let field = |key| {
                data.lines()
                    .find_map(|line| line.strip_prefix(key))
                    .and_then(|s| s.split_whitespace().next()?.parse::<u64>().ok())
            };
            values.threads = values.threads.or_else(|| field("Threads:"));
            values.ram_bytes = values
                .ram_bytes
                .or_else(|| field("VmRSS:")?.checked_mul(1024));
        }
        let ticks = fs::read_dir(format!("{base}/task"))
            .ok()
            .and_then(|entries| {
                entries.flatten().try_fold(0_u64, |sum, t| {
                    let stat = fs::read_to_string(t.path().join("schedstat")).ok()?;
                    sum.checked_add(stat.split_whitespace().next()?.parse().ok()?)
                })
            });
        if let Some(now) = ticks {
            let time = Instant::now();
            if let Some((when, before)) = self.previous.replace((time, now)) {
                let dt = time.duration_since(when).as_nanos();
                if dt > 0 && now >= before {
                    values
                        .cpu_percent
                        .get_or_insert(100. * (now - before) as f64 / dt as f64);
                }
            }
        }
        values
    }
    #[cfg(not(target_os = "linux"))]
    pub fn measure(&mut self, _pid: u32, values: Resources) -> Resources {
        values
    }
}

#[derive(Default)]
pub(super) struct Stream {
    offset: u64,
    tracker: physics::Tracker,
    rates: VecDeque<f64>,
    previous: Option<(f64, Instant)>,
    pub last: Option<Sample>,
    pub eta_seconds: Option<[f64; 3]>,
}

impl Stream {
    fn update_eta(&mut self, fraction: Option<f64>, time: Instant) {
        self.eta_seconds = None;
        let Some(f) = fraction else { return };
        let Some((prev, when)) = self.previous.replace((f, time)) else {
            return;
        };
        if f < prev {
            self.rates.clear();
            return;
        }
        if f == prev {
            self.previous = Some((prev, when));
            return;
        }
        let rate = time.duration_since(when).as_secs_f64() / (f - prev);
        if !rate.is_finite() || rate <= 0. {
            return;
        }
        self.rates.push_back(rate);
        if self.rates.len() > 16 {
            self.rates.pop_front();
        }
        if self.rates.len() >= 3 {
            let mut times: Vec<_> = self.rates.iter().map(|r| r * (1. - f)).collect();
            times.sort_by(f64::total_cmp);
            let n = times.len() - 1;
            self.eta_seconds = Some([times[n / 10], times[n / 2], times[n - n / 10]]);
        }
    }

    pub fn poll(
        &mut self,
        dir: &Path,
        profile: &Profile,
        finished: bool,
    ) -> Result<Option<physics::Violation>> {
        let path = dir.join("progress.ndjson");
        if !path.try_exists()? {
            ensure!(self.offset == 0, "progress stream disappeared");
            return Ok(None);
        }
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.is_file() && meta.len() >= self.offset,
            "invalid or truncated progress stream"
        );
        let mut reader = BufReader::new(File::open(path)?);
        reader.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        // Drain in bounded batches to avoid starving cancellation or timeout checks.
        let mut observed = None;
        for _ in 0..1024 {
            bytes.clear();
            let size = reader.by_ref().take(65537).read_until(b'\n', &mut bytes)?;
            ensure!(size <= 65536, "oversized progress record");
            if bytes.last() != Some(&b'\n') {
                ensure!(!finished || size == 0, "incomplete final progress record");
                break;
            }
            let sample: Sample =
                serde_json::from_slice(&bytes).context("invalid progress record")?;
            self.offset += size as u64;
            ensure!(
                self.last
                    .as_ref()
                    .is_none_or(|s| sample.sequence > s.sequence)
                    && !sample.stage.trim().is_empty()
                    && sample.residual.is_none_or(|x| x >= 0.)
                    && sample.fraction.is_none_or(|x| (0.0..=1.).contains(&x))
                    && sample.resources.cpu_percent.is_none_or(|x| x >= 0.)
                    && sample
                        .resources
                        .gpu_percent
                        .is_none_or(|x| (0.0..=100.).contains(&x)),
                "invalid or repeated progress sample"
            );
            for (key, q) in &sample.outputs {
                q.validate()?;
                ensure!(
                    profile.outputs.get(key) == Some(&q.unit),
                    "unknown quantity or unit for {key}"
                );
            }
            let violation = if sample.confirmed {
                self.tracker.observe(&profile.physics, &sample.outputs)?
            } else {
                None
            };
            // Multiple rows observed in one poll do not provide independent timing evidence.
            let fraction = sample.fraction;
            self.last = Some(sample);
            if violation.is_some() {
                return Ok(violation);
            }
            observed = Some(fraction);
        }
        if let Some(fraction) = observed {
            self.update_eta(fraction, Instant::now());
        }
        ensure!(
            !finished || self.offset == meta.len(),
            "unprocessed final progress records"
        );
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eta_requires_observed_work_not_simulation_time() {
        let mut stream = Stream::default();
        let now = Instant::now();
        for (elapsed, progress) in [(0, 0.), (1, 0.25), (3, 0.5)] {
            stream.update_eta(
                Some(progress),
                now + std::time::Duration::from_secs(elapsed),
            );
            assert!(stream.eta_seconds.is_none());
        }
        stream.update_eta(Some(0.75), now + std::time::Duration::from_secs(6));
        assert_eq!(stream.eta_seconds, Some([1., 2., 3.]));
        stream.update_eta(Some(0.1), now + std::time::Duration::from_secs(7));
        assert!(stream.eta_seconds.is_none());
    }
}
