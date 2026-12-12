//! A rule reads either control settings or observed outputs. Terms share one exact unit.
use super::{ExecutionFailure, FailureCode, Profile};
use anyhow::{ensure, Context, Result};
use ntk_core::Quantity;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Control,
    Measurement,
    Response,
    Objective,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub name: String,
    pub source: Source,
    pub terms: BTreeMap<String, f64>,
    pub unit: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    #[serde(default)]
    pub positive: bool,
    /// Absent means final check only. One requests an immediate stop.
    pub persistence: Option<u32>,
    #[serde(default)]
    pub hysteresis: f64,
}

#[derive(Debug, Serialize)]
pub struct Violation {
    pub rule: String,
    pub value: f64,
    pub unit: String,
    pub source: Source,
}

type Values = BTreeMap<String, Quantity>;

pub(super) fn validate(rules: &[Rule], profile: &Profile) -> Result<()> {
    let mut names = BTreeSet::new();
    for rule in rules {
        let control = rule.source == Source::Control;
        let available = if control {
            &profile.inputs
        } else {
            &profile.outputs
        };
        ensure!(
            !rule.name.trim().is_empty()
                && names.insert(&rule.name)
                && !rule.terms.is_empty()
                && rule.terms.iter().all(|(name, coefficient)| {
                    available.get(name) == Some(&rule.unit)
                        && coefficient.is_finite()
                        && *coefficient != 0.
                }),
            "missing quantity, incompatible unit or invalid terms for rule {}",
            rule.name
        );
        let lo = rule.min.unwrap_or(f64::NEG_INFINITY);
        let hi = rule.max.unwrap_or(f64::INFINITY);
        ensure!(
            (rule.min.is_some() || rule.max.is_some() || rule.positive)
                && rule.min.is_none_or(f64::is_finite)
                && rule.max.is_none_or(f64::is_finite)
                && lo <= hi
                && (!rule.positive || hi > 0.)
                && rule.persistence.is_none_or(|n| !control && n > 0)
                && rule.hysteresis.is_finite()
                && rule.hysteresis >= 0.
                && (rule.hysteresis == 0. || rule.persistence.is_some())
                && (if rule.positive { lo.max(0.) } else { lo }) + rule.hysteresis
                    <= hi - rule.hysteresis,
            "inconsistent bounds or early-stop settings for rule {}",
            rule.name
        );
    }
    Ok(())
}

impl Rule {
    fn value(&self, values: &Values) -> Result<f64> {
        let mut sum = 0.;
        let mut correction = 0.;
        for (name, weight) in &self.terms {
            let quantity = values
                .get(name)
                .with_context(|| format!("{} requires {name}", self.name))?;
            ensure!(
                quantity.unit == self.unit,
                "wrong unit for {name} in {}",
                self.name
            );
            // Neumaier summation retains small residuals between large energy terms.
            let term = quantity.value * weight;
            let next: f64 = sum + term;
            correction += if sum.abs() >= term.abs() {
                (sum - next) + term
            } else {
                (term - next) + sum
            };
            sum = next;
        }
        let result = sum + correction;
        ensure!(result.is_finite(), "non-finite balance for {}", self.name);
        Ok(result)
    }

    fn accepts(&self, value: f64, margin: f64) -> bool {
        (!self.positive || value > margin)
            && self.min.is_none_or(|x| value >= x + margin)
            && self.max.is_none_or(|x| value <= x - margin)
    }

    fn violation(&self, value: f64) -> Violation {
        Violation {
            rule: self.name.clone(),
            value,
            unit: self.unit.clone(),
            source: self.source,
        }
    }
}

pub(super) fn check(rules: &[Rule], values: &Values, controls: bool) -> Result<()> {
    for rule in rules
        .iter()
        .filter(|r| (r.source == Source::Control) == controls)
    {
        let value = rule
            .value(values)
            .map_err(|e| ExecutionFailure::new(FailureCode::InvalidPhysics, e))?;
        if !rule.accepts(value, 0.) {
            return Err(ExecutionFailure::new(
                FailureCode::InvalidPhysics,
                serde_json::to_string(&rule.violation(value))?,
            )
            .into());
        }
    }
    Ok(())
}

/// Count distinct, verified observations. The dead band holds a count without increasing it.
#[derive(Default)]
pub(super) struct Tracker {
    counts: BTreeMap<String, u32>,
}

impl Tracker {
    pub(super) fn observe(&mut self, rules: &[Rule], values: &Values) -> Result<Option<Violation>> {
        for rule in rules {
            let Some(limit) = rule.persistence else {
                continue;
            };
            if !rule.terms.keys().all(|key| values.contains_key(key)) {
                continue;
            }
            let value = rule.value(values)?;
            let count = self.counts.entry(rule.name.clone()).or_default();
            if !rule.accepts(value, 0.) {
                *count += 1;
                if *count >= limit {
                    return Ok(Some(rule.violation(value)));
                }
            } else if rule.accepts(value, rule.hysteresis) {
                *count = 0;
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn energy_balance_uses_measured_values_and_retains_small_residuals() {
        let mut rule: Rule = serde_json::from_value(json!({
            "source":"measurement","name":"energy","unit":"W",
            "terms":{"absorbed":1,"losses":-1,"stored":-1},"min":-0.01,"max":0.01
        }))
        .unwrap();
        let data = BTreeMap::from([
            ("absorbed".into(), Quantity::new(1e16, "W")),
            ("losses".into(), Quantity::new(1.0, "W")),
            ("stored".into(), Quantity::new(1e16, "W")),
        ]);
        assert_eq!(rule.value(&data).unwrap(), -1.);
        assert!(check(&[rule.clone()], &data, false).is_err());
        rule.unit = "kW".into();
        assert!(rule.value(&data).is_err());
    }

    #[test]
    fn persistence_counts_violations_and_requires_reentry_to_reset() {
        let rules: Vec<Rule> = serde_json::from_value(json!([{
            "name":"temperature","source":"response","terms":{"T":1},"unit":"K",
            "max":500,"persistence":2,"hysteresis":5
        }]))
        .unwrap();
        let mut tracker = Tracker::default();
        for (value, stop) in [
            (501., false),
            (490., false),
            (510., false),
            (499., false),
            (505., true),
        ] {
            let values = BTreeMap::from([("T".into(), Quantity::new(value, "K"))]);
            assert_eq!(tracker.observe(&rules, &values).unwrap().is_some(), stop);
        }
    }
}
