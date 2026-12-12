//! Measured target search with reusable observations and a durable external-call journal.
use super::*;
use ntk_core::EvaluationResult;
use ntk_roots::{Method, RootOptions, RootSession};
use ntk_runtime::atomic_write;
use ntk_surrogate::{normalized::Fitted, Covariance, Sample, Trend};
use serde::Serialize;
use std::{fs, time::Instant};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    input: String,
    output: String,
    input_unit: String,
    output_unit: String,
    bounds: [f64; 2],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    excluded: Vec<[f64; 2]>,
    target: f64,
    tolerance: f64,
    x_tolerance: f64,
    budget: usize,
    #[serde(default)]
    fixed: BTreeMap<String, f64>,
    #[serde(default)]
    archive: Vec<Archived>,
    archive_identity: Option<String>,
    interval_index: Option<usize>,
    #[serde(default)]
    acquisition: Acquisition,
    checkpoint: Option<PathBuf>,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct Archived {
    x: f64,
    value: f64,
    cold_seconds: Option<f64>,
    #[serde(default)]
    resolution: f64,
}
#[derive(Deserialize, Serialize, Default)]
#[serde(rename_all = "snake_case")]
enum Acquisition {
    MaxUncertainty,
    #[default]
    CostAware,
}
#[derive(Deserialize, Serialize, Clone)]
struct Observation {
    x: f64,
    value: f64,
    source: String,
    cold_seconds: Option<f64>,
    #[serde(default)]
    resolution: f64,
}
#[derive(Clone, Deserialize, Serialize)]
struct Attempt {
    x: f64,
    method: String,
    status: String,
    launched: bool,
    cache_hit: bool,
    elapsed_seconds: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failure_code: Option<ntk_adapters::batch::FailureCode>,
    diagnostic: Option<String>,
}
#[derive(Deserialize, Serialize)]
struct State {
    version: u32,
    definition: Value,
    identity: Option<String>,
    rows: Vec<Observation>,
    attempts: Vec<Attempt>,
    root: Option<RootSession>,
    wall_seconds: f64,
}
struct Journal {
    path: PathBuf,
    _lock: fs::File,
}
impl Journal {
    fn open(path: PathBuf) -> Result<Self> {
        let lock = ntk_runtime::lock_state(&path)?;
        Ok(Self { path, _lock: lock })
    }
    fn receipt(&self, index: usize) -> PathBuf {
        let mut p = self.path.as_os_str().to_owned();
        p.push(".receipts");
        PathBuf::from(p).join(format!("{index}.json"))
    }
    fn save(&self, s: &State) -> Result<()> {
        Ok(atomic_write(&self.path, &serde_json::to_vec_pretty(s)?)?)
    }
}
fn intervals(rows: &[Observation], target: f64, gaps: &[[f64; 2]]) -> Vec<[f64; 2]> {
    rows.windows(2)
        .filter(|p| (p[0].value < target) != (p[1].value < target))
        .filter(|p| !gaps.iter().any(|[lo, hi]| p[0].x <= *hi && *lo <= p[1].x))
        .map(|p| [p[0].x, p[1].x])
        .collect()
}
fn insert(rows: &mut Vec<Observation>, point: Observation) -> Result<()> {
    if let Some(prior) = rows.iter_mut().find(|r| r.x == point.x) {
        ensure!(
            (prior.value - point.value).abs() <= 0.5 * (prior.resolution + point.resolution),
            "conflicting observations at {}: {} and {}",
            point.x,
            prior.value,
            point.value
        );
        if point.resolution < prior.resolution {
            *prior = point;
        }
    } else {
        rows.push(point);
        rows.sort_by(|a, b| a.x.total_cmp(&b.x));
    }
    Ok(())
}
impl Job {
    fn contains(&self, x: f64) -> bool {
        x >= self.bounds[0]
            && x <= self.bounds[1]
            && !self.excluded.iter().any(|[a, b]| x >= *a && x <= *b)
    }
    fn valid_edges(&self) -> Result<[f64; 2]> {
        let [mut left, mut right] = self.bounds;
        for &[a, b] in &self.excluded {
            if left >= a && left <= b {
                left = b.next_up();
            }
        }
        for &[a, b] in self.excluded.iter().rev() {
            if right >= a && right <= b {
                right = a.next_down();
            }
        }
        ensure!(
            left < right && self.contains(left) && self.contains(right),
            "insufficient valid input domain"
        );
        Ok([left, right])
    }
    fn request(&self, s: &BatchSolver, x: f64) -> Result<ntk_core::EvaluationRequest> {
        let mut p = self.fixed.clone();
        p.insert(self.input.clone(), x);
        let mut r = s.request(p)?;
        r.requested_outputs = vec![self.output.clone()];
        Ok(r)
    }
    fn observe(&self, result: &EvaluationResult, source: String) -> Observation {
        let ms = result
            .metadata
            .get("source_elapsed_ms")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(result.elapsed_ms);
        Observation {
            x: result.inputs[&self.input].value,
            value: result.outputs[&self.output].value,
            source,
            resolution: 0.,
            cold_seconds: (ms > 0).then_some(ms as f64 / 1000.),
        }
    }
    fn propose(&self, rows: &[Observation]) -> Result<(f64, String)> {
        let [lo, hi] = self.valid_edges()?;
        if rows.is_empty() {
            return Ok((lo, "range_endpoint".into()));
        }
        if rows.len() == 1 {
            return Ok((
                if rows[0].x - lo > hi - rows[0].x {
                    lo
                } else {
                    hi
                },
                "range_endpoint".into(),
            ));
        }
        let samples: Vec<_> = rows
            .iter()
            .map(|r| Sample {
                point: vec![r.x],
                value: r.value,
            })
            .collect();
        let model = Fitted::fit(&samples, &Covariance::Rbf, Trend::Linear, false, 0.4)?;
        let times: Vec<_> = rows
            .iter()
            .filter_map(|r| r.cold_seconds.filter(|s| *s > 0.).map(|s| (r.x, s)))
            .collect();
        let closest = rows
            .iter()
            .map(|r| (r.value - self.target).abs())
            .fold(f64::INFINITY, f64::min);
        let mut candidates = vec![lo, hi];
        let mut knots: Vec<_> = rows.iter().map(|r| r.x).collect();
        knots.extend([lo, hi]);
        knots.extend(
            self.excluded
                .iter()
                .flatten()
                .copied()
                .filter(|x| *x >= lo && *x <= hi),
        );
        knots.sort_by(f64::total_cmp);
        candidates.extend(knots.windows(2).map(|p| p[0] + (p[1] - p[0]) * 0.5));
        for i in 1..128 {
            candidates.push(lo + (hi - lo) * i as f64 / 128.);
        }
        let mut best = None;
        for x in candidates {
            if !self.contains(x) || rows.iter().any(|r| r.x == x) {
                continue;
            }
            let p = model.predict(&[x])?;
            let score = match self.acquisition {
                Acquisition::MaxUncertainty => p.std_dev,
                Acquisition::CostAware => {
                    // Use measured cold costs only. With less than two timings every location costs one.
                    let cost = if times.len() < 2 {
                        1.
                    } else {
                        let (sum, weights) = times.iter().fold((0., 0.), |(s, w), (v, t)| {
                            let weight = 1. / ((x - v).abs() / (hi - lo)).max(1e-6);
                            (s + weight * t, w + weight)
                        });
                        sum / weights
                    };
                    ntk_surrogate::bayes::target_improvement(
                        p.mean,
                        p.std_dev,
                        self.target,
                        closest,
                    ) / cost
                }
            };
            if best.is_none_or(|(_, s)| score > s) {
                best = Some((x, score));
            }
        }
        let x = best
            .context("no distinct representable candidate in range")?
            .0;
        Ok((
            x,
            match self.acquisition {
                Acquisition::CostAware => "gp_target_benefit_per_second",
                Acquisition::MaxUncertainty => "gp_max_uncertainty",
            }
            .into(),
        ))
    }
    fn proposal(&self, s: &mut State) -> Result<(Option<(f64, String)>, &'static str)> {
        if s.rows
            .iter()
            .any(|r| (r.value - self.target).abs() + r.resolution / 2. <= self.tolerance)
        {
            return Ok((None, "residual_tolerance"));
        }
        if let Some(r) = s.rows.iter().find(|r| {
            r.resolution > 0. && (r.value - self.target).abs() <= self.tolerance + r.resolution / 2.
        }) {
            return Ok((
                Some((r.x, "verify_rounded_measurement".into())),
                "needs_measurement",
            ));
        }
        let brackets = intervals(&s.rows, self.target, &self.excluded);
        if s.root.is_none() && !brackets.is_empty() {
            if brackets.len() > 1 && self.interval_index.is_none() {
                return Ok((None, "select_interval"));
            }
            let b = brackets
                .get(self.interval_index.unwrap_or(0))
                .context("interval_index out of range")?;
            s.root = Some(RootSession::new(
                Method::BrentDekker,
                b[0],
                b[1],
                RootOptions {
                    x_abs_tol: self.x_tolerance,
                    x_rel_tol: 0.,
                    f_abs_tol: 0.,
                    max_iterations: usize::MAX,
                    max_evaluations: usize::MAX,
                },
            )?);
        }
        if let Some(root) = &mut s.root {
            while let Some(x) = root.ask()? {
                ensure!(self.contains(x), "root proposal outside valid domain");
                if let Some(r) = s.rows.iter().find(|r| r.x == x) {
                    root.tell(x, r.value - self.target)?
                } else {
                    return Ok((Some((x, "brent_dekker".into())), "bracketed"));
                }
            }
            return Ok((
                None,
                if root.report().stop_reason == Some(ntk_roots::StopReason::BracketTolerance) {
                    "bracket_tolerance"
                } else {
                    "stagnation"
                },
            ));
        }
        Ok((Some(self.propose(&s.rows)?), "missing_bracket"))
    }
    fn initialize(&self, solver: Option<&BatchSolver>, definition: Value) -> Result<State> {
        let mut rows = Vec::new();
        for r in &self.archive {
            ensure!(
                r.x.is_finite()
                    && r.resolution.is_finite()
                    && r.resolution >= 0.
                    && r.value.is_finite()
                    && r.cold_seconds.is_none_or(|s| s.is_finite() && s > 0.),
                "invalid historical observation"
            );
            if self.contains(r.x) {
                insert(
                    &mut rows,
                    Observation {
                        x: r.x,
                        value: r.value,
                        source: "archive".into(),
                        cold_seconds: r.cold_seconds,
                        resolution: r.resolution,
                    },
                )?;
            }
        }
        if let Some(s) = solver {
            ensure!(
                rows.is_empty() || self.archive_identity.as_deref() == Some(s.identity()),
                "archive_identity must match the reviewed live profile"
            );
            for (r, value) in s.history()? {
                if let Some(x) = r.parameters.get(&self.input) {
                    let expected = self.request(s, x.value)?;
                    if self.contains(x.value)
                        && r.parameters == expected.parameters
                        && r.requested_accuracy == expected.requested_accuracy
                        && r.study == expected.study
                        && r.time_limit_ms == expected.time_limit_ms
                        && r.requested_outputs.contains(&self.output)
                    {
                        insert(&mut rows, self.observe(&value, "cached_archive".into()))?;
                    }
                }
            }
        }
        Ok(State {
            version: 1,
            identity: solver.map(|s| s.identity().into()),
            definition,
            rows,
            attempts: vec![],
            root: None,
            wall_seconds: 0.,
        })
    }
    pub(super) fn run(
        &self,
        workspace: &Path,
        profile: Option<&Path>,
        cancel: Arc<AtomicBool>,
        progress: &dyn Fn(&str),
    ) -> Result<(Value, bool)> {
        ensure!(
            self.bounds[0] < self.bounds[1]
                && (self.bounds[1] - self.bounds[0]).is_finite()
                && self.tolerance >= 0.
                && self.x_tolerance > 0.
                && !self.input_unit.is_empty()
                && !self.output_unit.is_empty()
                && !self.input.is_empty()
                && !self.output.is_empty(),
            "invalid operating point specification"
        );
        ensure!(
            self.excluded
                .iter()
                .all(|[a, b]| self.bounds[0] <= *a && a <= b && *b <= self.bounds[1])
                && self.excluded.windows(2).all(|p| p[0][1] < p[1][0]),
            "excluded intervals must be sorted, disjoint and in bounds"
        );
        let edges = self.valid_edges()?;
        let solver = profile
            .map(|p| BatchSolver::open(p, workspace, cancel.clone()))
            .transpose()?;
        if let Some(s) = &solver {
            ensure!(
                s.profile().inputs.get(&self.input) == Some(&self.input_unit)
                    && s.profile().outputs.get(&self.output) == Some(&self.output_unit)
                    && !self.fixed.contains_key(&self.input),
                "input/output or units differ from profile"
            );
            s.validate(&self.request(s, edges[0])?)?;
        }
        let journal = solver
            .as_ref()
            .map(|_| {
                Journal::open(
                    workspace.join(
                        self.checkpoint
                            .as_deref()
                            .unwrap_or(Path::new("experiments/operating-point.json")),
                    ),
                )
            })
            .transpose()?;
        let definition = serde_json::to_value(self)?;
        let mut state = if let Some(j) = journal.as_ref().filter(|j| j.path.is_file()) {
            let mut s: State = serde_json::from_slice(&fs::read(&j.path)?)?;
            // Let the caller choose a reported sign-changing interval before Brent starts.
            if let Some(index) = self.interval_index {
                if s.root.is_none()
                    && s.definition["interval_index"].is_null()
                    && intervals(&s.rows, self.target, &self.excluded).len() > 1
                {
                    s.definition["interval_index"] = index.into();
                }
            }
            ensure!(
                s.version == 1
                    && s.definition == definition
                    && s.identity.as_deref() == solver.as_ref().map(|s| s.identity()),
                "checkpoint profile, model or job settings changed"
            );
            if let Some(r) = &s.root {
                r.validate()?;
            }
            s
        } else {
            self.initialize(solver.as_ref(), definition)?
        };
        let start = Instant::now();
        let previous = state.wall_seconds;
        let mut next = None;
        let stop = loop {
            if let Some(j) = &journal {
                state.wall_seconds = previous + start.elapsed().as_secs_f64();
                j.save(&state)?;
            }
            let pending = state.attempts.last().is_some_and(|a| a.status == "pending");
            let (proposal, reason) = self.proposal(&mut state)?;
            let Some((x, method)) = proposal else {
                break reason;
            };
            next = Some(json!({"x":x,"unit":self.input_unit,"method":method}));
            let (Some(s), Some(j)) = (&solver, &journal) else {
                break if self.budget == 0 { "budget" } else { reason };
            };
            if !pending && cancel.load(Ordering::Relaxed) {
                break "cancelled";
            }
            if !pending && state.attempts.len() >= self.budget {
                break "budget";
            }
            let request = self.request(s, x)?;
            let index = if pending {
                state.attempts.len() - 1
            } else {
                state.attempts.len()
            };
            let receipt = j.receipt(index);
            if pending {
                ensure!(
                    state.attempts[index].x == x,
                    "pending point differs from restored algorithm"
                );
                if !receipt.is_file() {
                    let a = &mut state.attempts[index];
                    a.status = "interrupted".into();
                    a.launched = receipt.with_extension("launched").is_file();
                    a.diagnostic =
                        Some("Process stopped before a verified receipt was committed".into());
                    continue;
                }
            } else {
                ensure!(
                    !receipt.exists() && !receipt.with_extension("launched").exists(),
                    "old receipts share this checkpoint name"
                );
                state.attempts.push(Attempt {
                    x,
                    method: method.clone(),
                    status: "pending".into(),
                    launched: false,
                    cache_hit: false,
                    elapsed_seconds: 0.,
                    diagnostic: None,
                    failure_code: None,
                });
                j.save(&state)?;
            }
            progress(&format!(
                "{method}: {} = {x} {}, elapsed {:.3} s, remaining requests {}",
                self.input,
                self.input_unit,
                previous + start.elapsed().as_secs_f64(),
                self.budget - state.attempts.len()
            ));
            let tick = Instant::now();
            let result = s.evaluate_recorded(&request, &receipt);
            let a = &mut state.attempts[index];
            a.launched = receipt.with_extension("launched").is_file();
            a.elapsed_seconds = tick.elapsed().as_secs_f64();
            match result {
                Ok(v) => {
                    a.cache_hit = v.metadata.get("cache").is_some_and(|v| v == "hit");
                    a.status = "accepted".into();
                    let source = if a.cache_hit {
                        "cache"
                    } else {
                        match s.profile().driver {
                            ntk_adapters::batch::Driver::ComsolBatch { .. }
                            | ntk_adapters::batch::Driver::ComsolMethod { .. } => "new_comsol",
                            _ => "external_solver",
                        }
                    };
                    let row = self.observe(&v, source.into());
                    progress(&format!(
                        "{} = {} {}, residual {:+} {}, {} ({:.3} s)",
                        self.output,
                        row.value,
                        self.output_unit,
                        row.value - self.target,
                        self.output_unit,
                        source,
                        a.elapsed_seconds
                    ));
                    insert(&mut state.rows, row)?;
                    next = None;
                }
                Err(e) => {
                    a.status = if cancel.load(Ordering::Relaxed) {
                        "cancelled"
                    } else {
                        "solver_error"
                    }
                    .into();
                    a.failure_code = Some(ntk_adapters::batch::ExecutionFailure::code(&e));
                    a.diagnostic = Some(format!("{e:#}"));
                    break if cancel.load(Ordering::Relaxed) {
                        "cancelled"
                    } else {
                        "solver_error"
                    };
                }
            }
        };
        state.wall_seconds = previous + start.elapsed().as_secs_f64();
        if let Some(j) = &journal {
            j.save(&state)?;
        }
        let best = state
            .rows
            .iter()
            .filter(|r| (r.value - self.target).abs() + r.resolution / 2. <= self.tolerance)
            .min_by(|a, b| {
                (a.value - self.target)
                    .abs()
                    .total_cmp(&(b.value - self.target).abs())
            });
        let observations=state.rows.iter().map(|r|json!({"x":r.x,"value":r.value,"residual":r.value-self.target,"source":r.source,"cold_seconds":r.cold_seconds})).collect::<Vec<_>>();
        let below = state
            .rows
            .iter()
            .filter(|r| r.value < self.target)
            .max_by(|a, b| a.value.total_cmp(&b.value));
        let above = state
            .rows
            .iter()
            .filter(|r| r.value > self.target)
            .min_by(|a, b| a.value.total_cmp(&b.value));
        let confirmed = stop == "residual_tolerance";
        progress(&format!("stop={stop}, wall {:.3} s", state.wall_seconds));
        Ok((
            json!({"kind":"operating_point","report":{"stop":stop,"confirmed":confirmed,"operating_point":best.filter(|_|confirmed),"next":next,"nearest_below":below,"nearest_above":above,"intervals":intervals(&state.rows,self.target,&self.excluded),"last_bracket":state.root.as_ref().and_then(|r|r.report().bracket),"observations":observations,"attempts":state.attempts,"requests":state.attempts.len(),"solver_calls":state.attempts.iter().filter(|a|a.launched).count(),"cache_hits":state.attempts.iter().filter(|a|a.cache_hit).count(),"wall_seconds":state.wall_seconds,"input_unit":self.input_unit,"output_unit":self.output_unit}}),
            confirmed,
        ))
    }
}
