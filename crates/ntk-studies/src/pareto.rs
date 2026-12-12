use super::*;
use ntk_optimize::pareto::{nsga2_recorded, Problem};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    problem: Problem,
    population: usize,
    budget: usize,
    seed: u64,
    benchmark: Option<String>,
    checkpoint: Option<String>,
}
impl Job {
    pub(super) fn run(
        &self,
        workspace: &Path,
        profile: Option<&Path>,
        cancel: Arc<AtomicBool>,
    ) -> Result<(Value, bool)> {
        ensure!(
            profile.is_some() != self.benchmark.is_some(),
            "choose one solver profile or benchmark"
        );
        if let Some(name) = &self.benchmark {
            ensure!(
                name == "schaffer"
                    && self.problem.variables.len() == 1
                    && self.problem.variables.contains_key("x"),
                "unknown benchmark or variables"
            );
        }
        let mut solver = profile
            .map(|p| BatchSolver::open(p, workspace, cancel.clone()))
            .transpose()?;
        if let Some(s) = &solver {
            ensure!(
                self.problem.variables.keys().eq(s.profile().inputs.keys()),
                "variables do not match profile"
            );
            ensure!(
                self.problem
                    .objectives
                    .iter()
                    .map(|o| &o.output)
                    .chain(self.problem.constraints.iter().map(|c| &c.output))
                    .all(|n| s.profile().outputs.contains_key(n)),
                "profile lacks declared output"
            );
        }
        let checkpoint = self.checkpoint.as_ref().map(|name| -> Result<_> {
            ensure!(!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_'|b'-')),
                    "checkpoint must be a simple run name");
            let dir = workspace.join("pareto").join(name);
            let path = dir.join("definition.json");
            let lock = ntk_runtime::lock_state(&path)?;
            let settings=json!({"version":2,"algorithm":"nsga2-chacha12-v1","problem":self.problem,
                "population":self.population,"budget":self.budget,"seed":self.seed,"benchmark":self.benchmark,
                "model_hash":solver.as_ref().map(BatchSolver::identity)});
            if path.try_exists()? {
                let mut old:Value=serde_json::from_slice(&std::fs::read(&path)?)?;
                // v1.3 used rand 0.8 StdRng, i.e. the same ChaCha12 stream.
                if old["version"] == 1 && old["ntk"] == "1.3.0" {
                    old.as_object_mut().context("invalid Pareto definition")?.remove("ntk");
                    old["version"] = json!(2);
                    old["algorithm"] = json!("nsga2-chacha12-v1");
                }
                ensure!(old==settings,"Pareto checkpoint definition differs");
            } else {
                ensure!(std::fs::read_dir(&dir)?.count()==1,"missing Pareto checkpoint definition");
                ntk_runtime::atomic_write(&path,&serde_json::to_vec(&settings)?)?;
            }
            Ok((dir,lock))
        }).transpose()?;
        let mut history: BTreeMap<Vec<u64>, BTreeMap<String, f64>> = BTreeMap::new();
        let mut replayed = 0;
        let mut duplicates = 0;
        let mut calls = 0;
        let mut hits = 0;
        let report = nsga2_recorded(
            &self.problem,
            self.population,
            self.budget,
            self.seed,
            |p| {
                ensure!(!cancel.load(Ordering::Relaxed), "study cancelled");
                let key: Vec<_> = p
                    .values()
                    .map(|x| if *x == 0. { 0 } else { x.to_bits() })
                    .collect();
                if let Some(previous) = history.get(&key) {
                    duplicates += 1;
                    return Ok(previous.clone());
                }
                let receipt = checkpoint
                    .as_ref()
                    .map(|(dir, _)| dir.join(format!("{}.json", history.len())));
                let exists = receipt.as_ref().is_some_and(|path| path.is_file());
                let outputs = if let Some(s) = &mut solver {
                    let r = s.request(p.clone())?;
                    let v = if let Some(path) = &receipt {
                        s.evaluate_recorded(&r, path)?
                    } else {
                        s.evaluate(&r)?
                    };
                    if exists {
                        replayed += 1;
                    } else if v.metadata.get("cache").is_some_and(|x| x == "hit") {
                        hits += 1
                    } else {
                        calls += 1
                    }
                    v.outputs.into_iter().map(|(n, q)| (n, q.value)).collect()
                } else {
                    let x = p["x"];
                    let result = BTreeMap::from([
                        ("f1".into(), x * x),
                        ("f2".into(), (x - 2.).powi(2)),
                        ("position".into(), x),
                    ]);
                    if let Some(path) = &receipt {
                        let expected = json!({"point":p,"outputs":result});
                        if exists {
                            let old: Value = serde_json::from_slice(&std::fs::read(path)?)?;
                            ensure!(old == expected, "corrupt Pareto benchmark receipt");
                            replayed += 1;
                        } else {
                            ntk_runtime::atomic_write(path, &serde_json::to_vec(&expected)?)?;
                        }
                    }
                    result
                };
                history.insert(key, outputs.clone());
                Ok(outputs)
            },
            |generation| {
                if let Some((dir, _)) = &checkpoint {
                    let path = dir.join("generation.json");
                    if path.is_file() {
                        let old: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
                        let saved = old["generation"].as_u64().context("missing generation")?;
                        ensure!(
                            saved < self.budget.div_ceil(self.population) as u64,
                            "invalid saved generation"
                        );
                        if saved > generation.generation as u64 {
                            return Ok(());
                        }
                        if saved == generation.generation as u64 {
                            ensure!(
                                old == serde_json::to_value(&generation)?,
                                "incompatible population or RNG replay"
                            );
                            return Ok(());
                        }
                    }
                    ntk_runtime::atomic_write(&path, &serde_json::to_vec(&generation)?)?;
                }
                Ok(())
            },
        )?;
        let complete = !report.front.is_empty();
        let mut result = serde_json::to_value(report)?;
        result["solver_calls"] = json!(calls);
        result["unique_points"] = json!(history.len());
        result["duplicate_proposals"] = json!(duplicates);
        result["replayed_receipts"] = json!(replayed);
        if let Some((dir, _)) = &checkpoint {
            ntk_runtime::atomic_write(
                &dir.join("front.json"),
                &serde_json::to_vec_pretty(&result["front"])?,
            )?;
        }
        result["cache_hits"] = json!(hits);
        result["source"] = json!(self.benchmark.as_deref().unwrap_or("external_solver"));
        Ok((json!({"kind":"nsga2","report":result}), complete))
    }
}
