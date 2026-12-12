//! Weighted multichannel time-series calibration with one common simulation grid.
use super::*;
use ntk_interpolation::{Interpolant, Method as Interpolation};
use ntk_optimize::calibration::{calibrate, Parameter, Settings};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    model: Model,
    parameters: BTreeMap<String, Parameter>,
    times: Vec<f64>,
    interpolation: Interpolation,
    measurements: Vec<Measurement>,
    settings: Settings,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Model {
    Cooling,
    External {
        time_input: String,
        #[serde(default)]
        fixed: BTreeMap<String, f64>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Measurement {
    output: String,
    time: f64,
    value: Option<f64>,
    sigma: f64,
    #[serde(default)]
    holdout: bool,
}

fn statistics(r: &[f64]) -> Result<Option<Value>> {
    if r.is_empty() {
        return Ok(None);
    }
    let n = r.len() as f64;
    let rms = r.iter().map(|x| x * x / n).sum::<f64>().sqrt();
    let mean = r.iter().map(|x| x / n).sum::<f64>();
    ensure!(
        rms.is_finite() && mean.is_finite(),
        "residual statistics overflow"
    );
    Ok(Some(
        json!({"count":r.len(),"weighted_rmse":rms,"weighted_bias":mean,
        "max_abs_standardized":r.iter().map(|x|x.abs()).fold(0.,f64::max)}),
    ))
}

impl Job {
    pub(super) fn run(
        &self,
        workspace: &Path,
        profile: Option<&Path>,
        cancel: Arc<AtomicBool>,
    ) -> Result<(Value, bool)> {
        ensure!(
            (2..=100_000).contains(&self.times.len())
                && self.times.windows(2).all(|t| t[0] < t[1])
                && self.measurements.len() <= 100_000
                && self.settings.max_evaluations > 1,
            "invalid simulation grid, observations or evaluation limit"
        );
        let obs = self
            .measurements
            .iter()
            .filter(|m| m.value.is_some())
            .collect::<Vec<_>>();
        let names = self.parameters.keys().cloned().collect::<Vec<_>>();
        let outputs = obs
            .iter()
            .map(|m| m.output.clone())
            .collect::<BTreeSet<_>>();
        ensure!(
            obs.iter().any(|m| !m.holdout)
                && obs.iter().all(|m| m.sigma > 0.
                    && self.times[0] <= m.time
                    && m.time <= self.times[self.times.len() - 1])
                && self.times.len().saturating_mul(outputs.len()) <= 1_000_000,
            "require training data, positive standard deviations and in-domain times"
        );
        let mut solver = profile
            .map(|p| BatchSolver::open(p, workspace, cancel.clone()))
            .transpose()?;
        match &self.model {
            Model::Cooling => {
                ensure!(solver.is_none() && names==["ambient","initial","rate"] && self.parameters["rate"].bounds[0]>=0.
                    && self.times[0]>=0. && outputs.iter().all(|k|matches!(k.as_str(),"temperature"|"slope")),
                    "cooling requires ambient, initial, nonnegative rate and times, temperature or slope");
            }
            Model::External { time_input, fixed } => {
                let s = solver
                    .as_ref()
                    .context("external calibration requires a profile")?;
                let inputs = names
                    .iter()
                    .chain(fixed.keys())
                    .chain([time_input])
                    .collect::<BTreeSet<_>>();
                ensure!(
                    inputs.len() == names.len() + fixed.len() + 1
                        && inputs.into_iter().eq(s.profile().inputs.keys())
                        && outputs.iter().all(|k| s.profile().outputs.contains_key(k)),
                    "time, fixed and fitted parameters must be distinct and match the profile"
                );
            }
        }
        let mut requests = 0;
        let mut hits = 0;
        let mut simulate = |values: &[f64]| -> Result<Vec<f64>> {
            ensure!(!cancel.load(Ordering::Relaxed), "calibration cancelled");
            let mut columns = outputs
                .iter()
                .cloned()
                .map(|k| (k, Vec::with_capacity(self.times.len())))
                .collect::<BTreeMap<_, _>>();
            for &t in &self.times {
                match &self.model {
                    Model::Cooling => {
                        let delta = (values[1] - values[0]) * (-values[2] * t).exp();
                        for (name, column) in &mut columns {
                            column.push([
                                t,
                                if name == "temperature" {
                                    values[0] + delta
                                } else {
                                    -values[2] * delta
                                },
                            ]);
                        }
                    }
                    Model::External { time_input, fixed } => {
                        let s = solver.as_mut().context("missing solver")?;
                        let mut inputs = fixed.clone();
                        inputs.extend(names.iter().cloned().zip(values.iter().copied()));
                        inputs.insert(time_input.clone(), t);
                        let mut request = s.request(inputs)?;
                        request.requested_outputs = outputs.iter().cloned().collect();
                        let result = s.evaluate(&request)?;
                        requests += 1;
                        hits +=
                            usize::from(result.metadata.get("cache").is_some_and(|v| v == "hit"));
                        for (name, column) in &mut columns {
                            column.push([t, result.outputs[name].value]);
                        }
                    }
                }
            }
            let curves = columns
                .into_iter()
                .map(|(k, y)| Ok((k, Interpolant::new(&y, self.interpolation)?)))
                .collect::<Result<BTreeMap<_, _>>>()?;
            obs.iter()
                .map(|m| curves[&m.output].evaluate(m.time))
                .collect()
        };
        let params = self.parameters.values().copied().collect::<Vec<_>>();
        // Reserve a final forward calculation so every residual, including holdouts, is auditable.
        let mut settings = self.settings.clone();
        settings.max_evaluations -= 1;
        let fit = calibrate(&params, &settings, |x| {
            let y = simulate(x)?;
            Ok(y.into_iter()
                .zip(&obs)
                .filter(|(_, m)| !m.holdout)
                .map(|(yp, m)| (yp - m.value.unwrap()) / m.sigma)
                .collect())
        })?;
        let y = simulate(&fit.estimates)?;
        let mut residuals = vec![];
        let mut train = vec![];
        let mut validation = vec![];
        for (pred, m) in y.into_iter().zip(&obs) {
            let err = pred - m.value.unwrap();
            let standardized = err / m.sigma;
            ensure!(standardized.is_finite(), "residual overflow");
            if m.holdout {
                validation.push(standardized);
            } else {
                train.push(standardized);
            }
            residuals.push(json!({"time":m.time,"output":m.output,"holdout":m.holdout,
                "prediction":pred,"error":err,"standardized":standardized}));
        }
        let estimates = names.iter().zip(&fit.estimates).collect::<BTreeMap<_, _>>();
        let train_stats = statistics(&train)?;
        let holdout_stats = statistics(&validation)?;
        let gap = holdout_stats
            .as_ref()
            .zip(train_stats.as_ref())
            .map(|(h, t)| {
                h["weighted_rmse"].as_f64().unwrap() - t["weighted_rmse"].as_f64().unwrap()
            });
        let complete = fit.stop == "gradient_tolerance";
        let report = json!({"names":names,"estimates":estimates,"evaluations":fit.evaluations+1,
            "solver_calls":requests-hits,"cache_hits":hits,"fit":fit,"residuals":residuals,
            "training":train_stats,"holdout":holdout_stats,"holdout_rmse_gap":gap,
            "missing":self.measurements.len()-obs.len()});
        Ok((json!({"kind":"calibrate","report":report}), complete))
    }
}
