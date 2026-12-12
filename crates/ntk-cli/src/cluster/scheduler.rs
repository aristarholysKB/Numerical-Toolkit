use super::*;
use ntk_runtime::{atomic_write, lock_state};
use transport::{Lease, Request};

enum Event {
    Pulse(usize, u32),
    Finish(usize, Result<Value>),
}

struct State {
    index: usize,
    key: String,
    ids: Vec<String>,
    active: Option<usize>,
    last_worker: Option<usize>,
    status: &'static str,
    attempts: Vec<Value>,
    started: Instant,
    pulse_count: usize,
    pid: Option<u32>,
}

fn artifact(base: &Path, key: &str) -> PathBuf {
    base.join("objects").join(format!("{key}.json"))
}

fn reusable(path: &Path, key: &str) -> Result<bool> {
    if !path.try_exists()? {
        return Ok(false);
    }
    let record: Value = serde_json::from_slice(&fs::read(path)?)?;
    ensure!(
        record["key"] == key
            && record["version"] == VERSION
            && record.get("output").is_some()
            && record["sha256"] == hash(&(key, &record["output"]))?,
        "corrupt cluster artifact {}",
        path.display()
    );
    Ok(true)
}

fn snapshot(
    states: &[State],
    plan: &Plan,
    base: &Path,
    started: Instant,
    run_id: &str,
) -> Result<Value> {
    let mut jobs = BTreeMap::new();
    for state in states {
        for id in &state.ids {
            jobs.insert(id,json!({"key":state.key,"status":state.status,
                "worker":state.active.map(|i|&plan.workers[i].name),"pid":state.pid,
                "primary":state.ids[0],"attempts":state.attempts,"heartbeats":state.pulse_count,
                "artifact":matches!(state.status,"completed"|"reused").then(||format!("objects/{}.json",state.key))}));
        }
    }
    let report = json!({"version":VERSION,"run_id":run_id,"jobs":jobs,"unique_tasks":states.len(),
        "complete":states.iter().all(|s|matches!(s.status,"completed"|"reused")),
        "wall_seconds":started.elapsed().as_secs_f64()});
    atomic_write(
        &base.join("registry.json"),
        &serde_json::to_vec_pretty(&report)?,
    )?;
    Ok(report)
}

fn prepare(plan: &Plan, base: &Path) -> Result<Vec<State>> {
    let mut locations = BTreeMap::<String, usize>::new();
    let mut states: Vec<State> = vec![];
    for (index, j) in plan.jobs.iter().enumerate() {
        let key = j.task.key()?;
        if let Some(&slot) = locations.get(&key) {
            let state = &mut states[slot];
            let original = &plan.jobs[state.index];
            ensure!(
                j.license == original.license && j.needs == original.needs,
                "duplicate task has inconsistent requirements"
            );
            state.ids.push(j.id.clone());
            if j.priority > original.priority {
                state.index = index;
            }
            continue;
        }
        let status = if reusable(&artifact(base, &key), &key)? {
            "reused"
        } else {
            "pending"
        };
        locations.insert(key.clone(), states.len());
        states.push(State {
            index,
            key,
            ids: vec![j.id.clone()],
            active: None,
            last_worker: None,
            status,
            attempts: vec![],
            started: Instant::now(),
            pulse_count: 0,
            pid: None,
        });
    }
    states.sort_by_key(|s| std::cmp::Reverse(plan.jobs[s.index].priority));
    Ok(states)
}

fn price(job: &Job, worker: &Worker) -> f64 {
    job.expected_ms as f64 / worker.speed
        + 1000. * job.transfer_bytes as f64 / (1048576. * worker.transfer_mib_s)
}

fn dispatch(
    plan: &Plan,
    states: &mut [State],
    tx: &mpsc::Sender<Event>,
    ssh_config: Option<&Path>,
    cancel: &Arc<AtomicBool>,
) {
    let mut free = plan.licenses.clone();
    let mut busy = BTreeSet::new();
    for s in states.iter() {
        if let Some(w) = s.active {
            busy.insert(w);
            if let Some(ref key) = plan.jobs[s.index].license {
                *free.get_mut(key).unwrap() -= 1;
            }
        }
    }
    for (slot, s) in states
        .iter_mut()
        .enumerate()
        .filter(|(_, s)| s.status == "pending")
    {
        let j = &plan.jobs[s.index];
        if j.license.as_ref().is_some_and(|k| free[k] == 0) {
            continue;
        }
        let Some((id, w)) = plan
            .workers
            .iter()
            .enumerate()
            .filter(|(i, w)| !busy.contains(i) && j.needs.fits(&w.resources))
            .min_by(|(a, x), (b, y)| {
                (Some(*a) == s.last_worker)
                    .cmp(&(Some(*b) == s.last_worker))
                    .then_with(|| price(j, x).total_cmp(&price(j, y)))
            })
        else {
            continue;
        };
        busy.insert(id);
        if let Some(ref key) = j.license {
            *free.get_mut(key).unwrap() -= 1;
        }
        s.status = "running";
        s.active = Some(id);
        s.started = Instant::now();
        s.pulse_count = 0;
        s.pid = None;
        let request = Request {
            version: VERSION.to_owned(),
            token: format!("{:032x}", rand::random::<u128>()),
            key: s.key.clone(),
            task: j.task.clone(),
        };
        let lease = Lease {
            worker: w.clone(),
            config: ssh_config.map(Path::to_owned),
            request,
            lease: Duration::from_millis(plan.lease_ms),
            timeout: Duration::from_millis(plan.timeout_ms),
            cancel: cancel.clone(),
        };
        let tx = tx.clone();
        thread::spawn(move || {
            let result = lease.run(|pid| {
                let _ = tx.send(Event::Pulse(slot, pid));
            });
            let _ = tx.send(Event::Finish(slot, result));
        });
    }
}

pub(super) fn run(
    plan: Plan,
    workspace: &Path,
    config: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
) -> Result<Value> {
    let base = workspace.join("cluster");
    let _lock = lock_state(&base.join("registry.json"))?;
    let started = Instant::now();
    let run_id = format!("{:032x}", rand::random::<u128>());
    let mut states = prepare(&plan, &base)?;
    let (tx, rx) = mpsc::channel();
    loop {
        if fs::read_to_string(base.join("stop")).is_ok_and(|token| token == run_id) {
            cancel.store(true, Ordering::Relaxed);
        }
        let cancelled = cancel.load(Ordering::Relaxed);
        if !cancelled {
            dispatch(&plan, &mut states, &tx, config.as_deref(), &cancel);
        }
        let report = snapshot(&states, &plan, &base, started, &run_id)?;
        if states.iter().all(|s| s.active.is_none()) {
            return Ok(report);
        }
        let event = match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(event) => event,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(e) => return Err(e.into()),
        };
        match event {
            Event::Pulse(i, pid) => {
                let s = &mut states[i];
                s.pulse_count += 1;
                s.pid = Some(pid);
            }
            Event::Finish(i, result) => {
                let s = &mut states[i];
                let w = s.active.take().context("unexpected worker completion")?;
                s.last_worker = Some(w);
                let mut record = json!({"worker":plan.workers[w].name,"pid":s.pid,"heartbeats":s.pulse_count,
                    "wall_seconds":s.started.elapsed().as_secs_f64(),"expected_ms":price(&plan.jobs[s.index],&plan.workers[w])});
                match result {
                    Ok(output) => {
                        let object = json!({"version":VERSION,"key":s.key,"sha256":hash(&(&s.key,&output))?,"output":output});
                        atomic_write(&artifact(&base, &s.key), &serde_json::to_vec(&object)?)?;
                        s.status = "completed";
                    }
                    Err(e) => {
                        record["error"] = json!(format!("{e:#}"));
                        s.status = if cancel.load(Ordering::Relaxed) {
                            "cancelled"
                        } else if s.attempts.len() + 1 < plan.attempts {
                            "pending"
                        } else {
                            "failed"
                        };
                    }
                }
                s.attempts.push(record);
                s.pid = None;
            }
        }
    }
}
