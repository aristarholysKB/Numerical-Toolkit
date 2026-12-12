//! CPU policy for repeated predictions. The immutable covariance factor is shared by all workers.
use super::*;
use ntk_adapters::batch::hardware;
use ntk_surrogate::{GaussianProcess, Prediction};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::time::Instant;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    #[serde(default)]
    pub autotune: bool,
    pub workers: Option<usize>,
    pub block: Option<usize>,
    pub memory_mib: Option<u64>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    workers: usize,
    block: usize,
}

impl Plan {
    fn run(
        self,
        gp: &GaussianProcess,
        queries: &[Vec<f64>],
        cancel: &AtomicBool,
    ) -> Result<Vec<Prediction>> {
        let predict = |chunk: &[Vec<f64>]| {
            ensure!(!cancel.load(Ordering::Relaxed), "prediction cancelled");
            gp.predict_batch(chunk)
        };
        let mut output = vec![
            Prediction {
                mean: 0.,
                std_dev: 0.
            };
            queries.len()
        ];
        let fill = |(target, inputs): (&mut [Prediction], &[Vec<f64>])| -> Result<()> {
            let block = predict(inputs)?;
            target.copy_from_slice(&block);
            Ok(())
        };
        if self.workers == 1 {
            output
                .chunks_mut(self.block)
                .zip(queries.chunks(self.block))
                .try_for_each(fill)?;
        } else {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(self.workers)
                .build()?;
            pool.install(|| {
                output
                    .par_chunks_mut(self.block)
                    .zip(queries.par_chunks(self.block))
                    .try_for_each(fill)
            })?;
        }
        Ok(output)
    }
}

impl Policy {
    fn cap(&self) -> Result<usize> {
        ensure!(
            self.workers != Some(0)
                && self.block.is_none_or(|b| (1..=4096).contains(&b))
                && (!self.autotune || self.block.is_none()),
            "invalid GP workers or block size"
        );
        let available = if rayon::current_thread_index().is_some() {
            1
        } else {
            hardware::worker_limit()
        };
        Ok(self
            .workers
            .unwrap_or(if self.autotune { available } else { 1 })
            .min(available))
    }

    pub fn check_memory(&self, n: usize, queries: usize) -> Result<()> {
        let workers = self.cap()?;
        if let Some(limit) = self.memory_mib {
            let bytes = n
                .saturating_pow(2)
                .saturating_mul(16)
                .saturating_add(n.saturating_mul(workers).saturating_mul(8))
                .saturating_add(queries.saturating_mul(16));
            ensure!(
                limit > 0 && bytes as u64 <= limit.saturating_mul(1024 * 1024),
                "dense GP workspace estimate exceeds the configured memory budget"
            );
        }
        Ok(())
    }

    pub fn predict(
        &self,
        gp: &GaussianProcess,
        queries: &[Vec<f64>],
        workspace: &Path,
        task: Value,
        cancel: &AtomicBool,
    ) -> Result<Vec<Prediction>> {
        let cap = self.cap()?.min(queries.len());
        let plan = if self.autotune {
            self.tune(gp, queries, workspace, task, cap, cancel)?
        } else {
            Plan {
                workers: cap,
                block: self.block.unwrap_or(32),
            }
        };
        plan.run(gp, queries, cancel)
    }

    fn tune(
        &self,
        gp: &GaussianProcess,
        queries: &[Vec<f64>],
        workspace: &Path,
        task: Value,
        cap: usize,
        cancel: &AtomicBool,
    ) -> Result<Plan> {
        let hardware = hardware::inventory();
        let key = json!({"task":"gp_f64","problem":task, "n_queries":queries.len(),
            "policy":self,"cap":cap,"os":hardware["os"],"arch":hardware["arch"],"cpu":hardware["cpu"],
            "simd":hardware["simd"],"ntk":env!("CARGO_PKG_VERSION"),"debug":cfg!(debug_assertions)});
        let digest = Sha256::digest(serde_json::to_vec(&key)?);
        let path = workspace.join("tuning").join(format!("gp-{digest:x}.json"));
        if path.is_file() {
            let cached: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
            let plan: Plan = serde_json::from_value(cached["selected"].clone())?;
            ensure!(
                cached["key"] == key
                    && (1..=cap).contains(&plan.workers)
                    && (1..=4096).contains(&plan.block),
                "invalid GP tuning record"
            );
            return Ok(plan);
        }
        let count = queries.len().min(512);
        let panel = (0..count)
            .map(|i| queries[i * queries.len() / count].clone())
            .collect::<Vec<_>>();
        let reference = panel
            .iter()
            .map(|q| gp.predict(q))
            .collect::<Result<Vec<_>>>()?;
        let mut trials = Vec::new();
        let mut best = None;
        let mut workers = 1;
        loop {
            for block in [1, 16, 64] {
                if workers > panel.len().div_ceil(block) {
                    continue;
                }
                let plan = Plan { workers, block };
                let mut times = [0_u64; 3];
                for duration in &mut times {
                    let start = Instant::now();
                    let actual = plan.run(gp, &panel, cancel)?;
                    *duration = start.elapsed().as_nanos().try_into()?;
                    ensure!(
                        actual
                            .iter()
                            .zip(&reference)
                            .all(|(a, b)| a.mean == b.mean && a.std_dev == b.std_dev),
                        "autotuning candidate changed predictions"
                    );
                }
                times.sort_unstable();
                trials.push(json!({"plan":plan,"backend":if workers==1 {"portable_f64"} else {"rayon_f64"},
                    "wall_ns":times,"panel_size":count,"per_worker_cross_bytes":task["rows"].as_u64().unwrap_or(0)*8}));
                if best.is_none_or(|(time, _)| times[1] < time) {
                    best = Some((times[1], plan));
                }
            }
            if workers == cap {
                break;
            }
            workers = (workers * 2).min(cap);
        }
        let (_, selected) = best.context("no eligible CPU policy")?;
        ntk_runtime::atomic_write(
            &path,
            &serde_json::to_vec_pretty(&json!({"key":key,"selected":selected,"trials":trials}))?,
        )?;
        Ok(selected)
    }
}
