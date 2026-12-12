//! Constrained NSGA-II with elitist survival, binary tournaments and crowding distance.
use super::Goal;
use anyhow::{ensure, Context, Result};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha12Rng;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Variable {
    pub bounds: [f64; 2],
    #[serde(default)]
    pub integer: bool,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Objective {
    pub output: String,
    pub goal: Goal,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Constraint {
    pub output: String,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
    pub scale: f64,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Problem {
    pub variables: BTreeMap<String, Variable>,
    pub objectives: Vec<Objective>,
    pub constraints: Vec<Constraint>,
}
#[derive(Clone, Serialize)]
pub struct Solution {
    pub point: BTreeMap<String, f64>,
    pub outputs: BTreeMap<String, f64>,
    pub violation: f64,
    pub feasible: bool,
}
impl Problem {
    pub fn validate(&self, population: usize, budget: usize) -> Result<()> {
        ensure!(
            (4..=1024).contains(&population) && budget >= population,
            "population must be 4..1024 and fit the budget"
        );
        ensure!(
            self.objectives.len() >= 2,
            "declare variables and at least two objectives"
        );
        self.validate_domain()
    }
    pub fn validate_domain(&self) -> Result<()> {
        ensure!(
            !self.variables.is_empty() && !self.objectives.is_empty(),
            "declare variables and objectives"
        );
        for v in self.variables.values() {
            let [lo, hi] = v.bounds;
            ensure!(
                lo < hi && (hi - lo).is_finite() && (!v.integer || lo.ceil() <= hi.floor()),
                "invalid variable domain"
            );
        }
        for c in &self.constraints {
            ensure!(
                c.scale.is_finite()
                    && c.scale > 0.
                    && (c.lower.is_some() || c.upper.is_some())
                    && c.lower.unwrap_or(f64::NEG_INFINITY) <= c.upper.unwrap_or(f64::INFINITY),
                "invalid constraint"
            );
        }
        Ok(())
    }
    /// Reassess feasibility against this problem, including rows supplied by another caller.
    pub fn front(&self, rows: &[Solution]) -> Result<Vec<Solution>> {
        let checked = rows
            .iter()
            .map(|r| self.assess(r.point.clone(), r.outputs.clone()))
            .collect::<Result<Vec<_>>>()?;
        Ok(checked
            .iter()
            .filter(|row| row.feasible && !checked.iter().any(|other| self.dominates(other, row)))
            .cloned()
            .collect())
    }
    pub fn assess(
        &self,
        point: BTreeMap<String, f64>,
        outputs: BTreeMap<String, f64>,
    ) -> Result<Solution> {
        ensure!(outputs.values().all(|v| v.is_finite()), "nonfinite output");
        for o in &self.objectives {
            ensure!(
                outputs.contains_key(&o.output),
                "missing objective {}",
                o.output
            );
        }
        let mut violation = 0.;
        for c in &self.constraints {
            let v = *outputs
                .get(&c.output)
                .with_context(|| format!("missing constraint {}", c.output))?;
            violation += (c.lower.map_or(0., |lo| (lo - v).max(0.))
                + c.upper.map_or(0., |hi| (v - hi).max(0.)))
                / c.scale;
        }
        ensure!(violation.is_finite(), "nonfinite violation");
        Ok(Solution {
            point,
            outputs,
            violation,
            feasible: violation == 0.,
        })
    }
    fn dominates(&self, a: &Solution, b: &Solution) -> bool {
        if !a.feasible || !b.feasible {
            return a.violation < b.violation;
        }
        let mut strict = false;
        for o in &self.objectives {
            let ord = a.outputs[&o.output]
                .partial_cmp(&b.outputs[&o.output])
                .unwrap();
            let ord = if matches!(o.goal, Goal::Maximize) {
                ord.reverse()
            } else {
                ord
            };
            if ord.is_gt() {
                return false;
            }
            strict |= ord.is_lt();
        }
        strict
    }
    fn rank(&self, p: &[Solution]) -> (Vec<usize>, Vec<f64>) {
        let n = p.len();
        let mut beaten = vec![vec![]; n];
        let mut losses = vec![0; n];
        for i in 0..n {
            for j in i + 1..n {
                if self.dominates(&p[i], &p[j]) {
                    beaten[i].push(j);
                    losses[j] += 1;
                } else if self.dominates(&p[j], &p[i]) {
                    beaten[j].push(i);
                    losses[i] += 1;
                }
            }
        }
        let mut front: Vec<_> = (0..n).filter(|&i| losses[i] == 0).collect();
        let mut rank = vec![0; n];
        let mut distances = vec![0.; n];
        let mut depth = 0;
        while !front.is_empty() {
            for o in &self.objectives {
                front.sort_by(|&a, &b| p[a].outputs[&o.output].total_cmp(&p[b].outputs[&o.output]));
                let value = |i: usize| p[front[i]].outputs[&o.output];
                let end = front.len() - 1;
                let span = value(end) - value(0);
                if span > 0. {
                    distances[front[0]] = f64::INFINITY;
                    distances[front[end]] = f64::INFINITY;
                    for k in 1..end {
                        let gap = if span.is_finite() {
                            (value(k + 1) - value(k - 1)) / span
                        } else {
                            let scale = value(end).abs().max(value(0).abs());
                            (value(k + 1) / scale - value(k - 1) / scale)
                                / (value(end) / scale - value(0) / scale)
                        };
                        distances[front[k]] += gap;
                    }
                }
            }
            let mut next = Vec::new();
            for &i in &front {
                rank[i] = depth;
                for &j in &beaten[i] {
                    losses[j] -= 1;
                    if losses[j] == 0 {
                        next.push(j)
                    }
                }
            }
            front = next;
            depth += 1;
        }
        (rank, distances)
    }
}
impl Variable {
    fn bound(&self, v: f64) -> f64 {
        let [a, b] = self.bounds;
        if self.integer {
            v.round().clamp(a.ceil(), b.floor())
        } else {
            v.clamp(a, b)
        }
    }
}
#[derive(Serialize)]
pub struct Report {
    pub front: Vec<Solution>,
    pub evaluations: usize,
    pub generations: usize,
    pub feasible_evaluations: usize,
}
pub fn nsga2(
    problem: &Problem,
    population: usize,
    budget: usize,
    seed: u64,
    evaluate: impl FnMut(&BTreeMap<String, f64>) -> Result<BTreeMap<String, f64>>,
) -> Result<Report> {
    nsga2_recorded(problem, population, budget, seed, evaluate, |_| Ok(()))
}

/// A generation boundary can be reconstructed from the seed and verified receipts.
/// Record the stream position explicitly so incompatible RNG replays fail closed.
#[derive(Serialize)]
pub struct Generation<'a> {
    pub population: &'a [Solution],
    pub evaluations: usize,
    pub budget: usize,
    pub generation: usize,
    pub seed: u64,
    pub chacha12_word_position: u64,
}

pub fn nsga2_recorded(
    problem: &Problem,
    population: usize,
    budget: usize,
    seed: u64,
    mut evaluate: impl FnMut(&BTreeMap<String, f64>) -> Result<BTreeMap<String, f64>>,
    mut record: impl FnMut(Generation<'_>) -> Result<()>,
) -> Result<Report> {
    problem.validate(population, budget)?;
    let mut rng = ChaCha12Rng::seed_from_u64(seed);
    let mut p = Vec::new();
    let mut feasible = 0;
    let mut score = |point| -> Result<Solution> {
        let outputs = evaluate(&point)?;
        let s = problem.assess(point, outputs)?;
        feasible += usize::from(s.feasible);
        Ok(s)
    };
    for _ in 0..population {
        let x = problem
            .variables
            .iter()
            .map(|(name, v)| {
                (
                    name.clone(),
                    v.bound(rng.gen_range(v.bounds[0]..=v.bounds[1])),
                )
            })
            .collect();
        p.push(score(x)?);
    }
    let mut calls = p.len();
    let mut generations = 0;
    loop {
        record(Generation {
            population: &p,
            evaluations: calls,
            budget,
            generation: generations,
            seed,
            chacha12_word_position: rng.get_word_pos().try_into()?,
        })?;
        if calls == budget {
            break;
        }
        let (rank, dist) = problem.rank(&p);
        let tournament = |rng: &mut ChaCha12Rng| {
            let a = rng.gen_range(0..population);
            let b = rng.gen_range(0..population);
            if (rank[a], -dist[a]) < (rank[b], -dist[b]) {
                a
            } else {
                b
            }
        };
        let mut children = Vec::new();
        for _ in 0..population.min(budget - calls) {
            let a = &p[tournament(&mut rng)];
            let b = &p[tournament(&mut rng)];
            let mut x = BTreeMap::new();
            for (name, v) in &problem.variables {
                let w = rng.gen_range(-0.25..1.25);
                let span = v.bounds[1] - v.bounds[0];
                let mut value = a.point[name] * w + b.point[name] * (1. - w);
                if rng.gen_bool(1. / problem.variables.len() as f64) {
                    value += rng.gen_range(-0.15..=0.15) * span;
                }
                x.insert(name.clone(), v.bound(value));
            }
            children.push(score(x)?);
        }
        calls += children.len();
        p.extend(children);
        let (rank, dist) = problem.rank(&p);
        let mut idx: Vec<_> = (0..p.len()).collect();
        idx.sort_by(|&i, &j| rank[i].cmp(&rank[j]).then(dist[j].total_cmp(&dist[i])));
        p = idx[..population].iter().map(|&i| p[i].clone()).collect();
        generations += 1;
    }
    let (rank, _) = problem.rank(&p);
    let mut front = Vec::new();
    for (s, r) in p.into_iter().zip(rank) {
        if r == 0 && s.feasible && !front.iter().any(|a: &Solution| a.point == s.point) {
            front.push(s)
        }
    }
    Ok(Report {
        front,
        evaluations: calls,
        generations,
        feasible_evaluations: feasible,
    })
}
