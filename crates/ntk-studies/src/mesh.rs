//! Evaluate a reviewed family of similar grids from coarse to fine.
use super::*;
use ntk_convergence::series;
use serde::Serialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    source: Source,
    levels: Vec<Level>,
    similar_grids: bool,
    max_dofs: usize,
    tolerance: f64,
    order_tolerance: f64,
    safety_factor: f64,
    minimize: Objective,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Source {
    Poisson,
    Recorded {
        physics_id: String,
    },
    External {
        input: String,
        output: String,
        #[serde(default)]
        fixed: BTreeMap<String, f64>,
    },
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Objective {
    Dofs,
    Cost,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Level {
    spacing: f64,
    dofs: usize,
    control: Option<f64>,
    value: Option<f64>,
    cost: Option<f64>,
}

#[derive(Serialize)]
struct Row {
    spacing: f64,
    dofs: usize,
    value: f64,
    cost: f64,
    cache_hit: bool,
    elapsed_ms: u64,
}

impl Job {
    fn validate(&self, solver: Option<&BatchSolver>) -> Result<()> {
        ensure!(self.similar_grids && (4..=1024).contains(&self.levels.len()) &&
            self.tolerance>0. && self.order_tolerance>=0. && self.safety_factor>=1.
            && self.levels.iter().all(|l|l.spacing>0. && l.dofs>0)
            && self.levels.windows(2).all(|p|p[0].spacing>p[1].spacing && p[0].dofs<p[1].dofs),
            "require at least four similar coarse-to-fine grids with increasing dofs and valid tolerances");
        ensure!(
            matches!(self.source, Source::External { .. }) == solver.is_some(),
            "external grid study needs exactly one profile"
        );
        match &self.source {
            Source::Poisson => ensure!(
                self.levels.iter().all(|l| (3..=1_000_001).contains(&l.dofs)
                    && (l.spacing * (l.dofs - 1) as f64 - 1.).abs() <= 1e-12
                    && l.value.is_none()
                    && l.cost.is_none()
                    && l.control.is_none()),
                "Poisson grids require spacing=1/(dofs-1)"
            ),
            Source::Recorded { physics_id } => ensure!(
                !physics_id.trim().is_empty()
                    && self.levels.iter().all(|l| l.value.is_some()
                        && l.cost.is_some_and(|c| c > 0.)
                        && l.control.is_none()),
                "recorded grids require compatible physics, finite values and positive costs"
            ),
            Source::External {
                input,
                output,
                fixed,
            } => {
                let s = solver.context("missing profile")?;
                ensure!(
                    s.profile().outputs.contains_key(output) && !fixed.contains_key(input),
                    "invalid mesh input or output"
                );
                for (i, l) in self.levels.iter().enumerate() {
                    let control = l.control.context("external levels require controls")?;
                    ensure!(
                        l.value.is_none()
                            && l.cost.is_none()
                            && self.levels[..i]
                                .iter()
                                .all(|prev| prev.control != l.control),
                        "duplicate control or supplied solver result"
                    );
                    let mut p = fixed.clone();
                    p.insert(input.clone(), control);
                    s.request(p)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn run(
        &self,
        workspace: &Path,
        profile: Option<&Path>,
        cancel: Arc<AtomicBool>,
    ) -> Result<(Value, bool)> {
        let mut solver = profile
            .map(|p| BatchSolver::open(p, workspace, cancel.clone()))
            .transpose()?;
        self.validate(solver.as_ref())?;
        let mut rows = Vec::new();
        let mut diagnostics = vec![];
        let mut selected: Option<(usize, f64)> = None;
        let mut stop = "levels_exhausted";
        for l in &self.levels {
            ensure!(!cancel.load(Ordering::Relaxed), "mesh study cancelled");
            if l.dofs > self.max_dofs {
                stop = "max_dofs";
                break;
            }
            let mut cache_hit = false;
            let mut elapsed_ms = 0;
            let (value, cost) = match &self.source {
                Source::Poisson => (
                    ntk_convergence::mesh::poisson_integral(l.dofs - 1)?,
                    (l.dofs - 1) as f64,
                ),
                Source::Recorded { .. } => (
                    l.value.context("missing value")?,
                    l.cost.context("missing cost")?,
                ),
                Source::External {
                    input,
                    output,
                    fixed,
                } => {
                    let s = solver.as_mut().context("missing solver")?;
                    let mut p = fixed.clone();
                    p.insert(input.clone(), l.control.context("missing grid control")?);
                    let mut request = s.request(p)?;
                    request.requested_outputs = vec![output.clone()];
                    let result = s.evaluate(&request)?;
                    cache_hit = result.metadata.get("cache").is_some_and(|v| v == "hit");
                    elapsed_ms = result.elapsed_ms;
                    let cold = result
                        .metadata
                        .get("source_elapsed_ms")
                        .and_then(|v| v.parse::<u64>().ok())
                        .unwrap_or(elapsed_ms);
                    (result.outputs[output].value, cold.max(1) as f64 / 1000.)
                }
            };
            rows.push(Row {
                spacing: l.spacing,
                dofs: l.dofs,
                value,
                cost,
                cache_hit,
                elapsed_ms,
            });
            if rows.len() < 4 {
                continue;
            }
            let window = rows
                .iter()
                .rev()
                .take(4)
                .map(|r| [r.spacing, r.value])
                .collect::<Vec<_>>();
            let index = rows.len() - 1;
            let noise = 64. * f64::EPSILON * window.iter().map(|p| p[1].abs()).fold(0., f64::max);
            if window
                .windows(2)
                .any(|p| (p[0][1] - p[1][1]).abs() <= noise)
            {
                diagnostics.push(json!({"index":index,"eligible":false,"reason":"differences at roundoff scale"}));
                continue;
            }
            match series(&window, self.safety_factor, self.order_tolerance) {
                Err(e) => {
                    diagnostics.push(json!({"index":index,"eligible":false,"reason":e.to_string()}))
                }
                Ok(s) => {
                    let fine = &s.estimates[0];
                    let consistent = s.consecutive_orders_consistent == Some(true)
                        && fine.refinement_ratio >= 1.1;
                    let eligible = consistent && fine.gci_fine_absolute <= self.tolerance;
                    diagnostics.push(json!({"index":index,"eligible":eligible,"applicable":consistent,"series":s}));
                    let price = match self.minimize {
                        Objective::Dofs => l.dofs as f64,
                        Objective::Cost => cost,
                    };
                    if eligible && selected.is_none_or(|(_, best)| price < best) {
                        selected = Some((index, price));
                        if matches!(self.minimize, Objective::Dofs) {
                            stop = "target_reached";
                            break;
                        }
                    }
                }
            }
        }
        let index = selected.map(|s| s.0);
        let unit = match self.source {
            Source::Poisson => "elements",
            Source::External { .. } => "cold_seconds",
            Source::Recorded { .. } => "declared",
        };
        let report = json!({"levels":rows,"diagnostics":diagnostics,"stop":stop,"selected_index":index,
            "selected":index.map(|i|&rows[i]),"cost_unit":unit,"evaluations":rows.len(),
            "solver_calls":if solver.is_some(){rows.iter().filter(|r|!r.cache_hit).count()}else{0}});
        Ok((
            json!({"kind":"mesh_convergence","report":report}),
            selected.is_some(),
        ))
    }
}
