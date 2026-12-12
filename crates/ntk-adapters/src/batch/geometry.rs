//! A cooperative model driver must wait for each acknowledgement before proceeding.
use super::{read_json, run_id};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    pub selections: BTreeMap<String, Selection>,
    pub min_quality: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub area_m2: Option<[f64; 2]>,
    pub volume_m3: Option<[f64; 2]>,
    pub centroid_m: [[f64; 2]; 3],
    pub adjacent: BTreeSet<String>,
    pub material: String,
    pub boundaries: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observed {
    area_m2: Option<f64>,
    volume_m3: Option<f64>,
    centroid_m: [f64; 3],
    adjacent: BTreeSet<String>,
    material: String,
    boundaries: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Built {
    run_id: String,
    selections: BTreeMap<String, Observed>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mesh {
    run_id: String,
    model_valid: bool,
    elements: usize,
    min_quality: f64,
}

fn inside([lo, hi]: [f64; 2], x: f64) -> bool {
    x >= lo && x <= hi
}

fn valid_size(bounds: Option<[f64; 2]>, observed: Option<f64>) -> bool {
    bounds.is_none_or(|b| observed.is_some_and(|x| x > 0. && inside(b, x)))
}

impl Geometry {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            !self.selections.is_empty() && (0.0..=1.0).contains(&self.min_quality),
            "invalid geometry policy"
        );
        for (name, s) in &self.selections {
            ensure!(
                !name.trim().is_empty()
                    && !s.material.trim().is_empty()
                    && (s.area_m2.is_some() || s.volume_m3.is_some())
                    && s.area_m2
                        .iter()
                        .chain(&s.volume_m3)
                        .all(|[a, b]| *a >= 0. && *b > 0. && a <= b)
                    && s.centroid_m.iter().all(|[a, b]| a <= b)
                    && s.boundaries
                        .iter()
                        .chain(&s.adjacent)
                        .all(|n| !n.trim().is_empty()),
                "invalid named selection {name}"
            );
        }
        Ok(())
    }

    fn check_selections(&self, dir: &Path) -> Result<()> {
        let built: Built = read_json(&dir.join("geometry.json"))?;
        ensure!(
            built.run_id == run_id(dir) && built.selections.keys().eq(self.selections.keys()),
            "stale geometry or changed named selections"
        );
        for (name, expected) in &self.selections {
            let got = &built.selections[name];
            ensure!(
                valid_size(expected.area_m2, got.area_m2)
                    && valid_size(expected.volume_m3, got.volume_m3)
                    && expected
                        .centroid_m
                        .iter()
                        .zip(got.centroid_m)
                        .all(|(&b, x)| inside(b, x))
                    && got.material == expected.material
                    && got.adjacent == expected.adjacent
                    && got.boundaries == expected.boundaries,
                "topology or assignment changed for selection {name}"
            );
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Gates {
    geometry: bool,
    mesh: bool,
}

impl Gates {
    pub(super) fn poll(&mut self, policy: &Geometry, dir: &Path, finished: bool) -> Result<()> {
        if !self.geometry && dir.join("geometry.json").try_exists()? {
            policy.check_selections(dir)?;
            ntk_runtime::atomic_write(&dir.join("geometry.ok"), run_id(dir).as_bytes())?;
            self.geometry = true;
        }
        if !self.mesh && dir.join("mesh.json").try_exists()? {
            ensure!(self.geometry, "mesh supplied before geometry validation");
            let mesh: Mesh = read_json(&dir.join("mesh.json"))?;
            ensure!(
                mesh.run_id == run_id(dir)
                    && mesh.model_valid
                    && mesh.elements > 0
                    && mesh.min_quality > 0.
                    && (policy.min_quality..=1.).contains(&mesh.min_quality),
                "invalid model or mesh quality"
            );
            ntk_runtime::atomic_write(&dir.join("mesh.ok"), run_id(dir).as_bytes())?;
            self.mesh = true;
        }
        ensure!(
            !finished || self.mesh,
            "missing geometry or mesh validation evidence"
        );
        Ok(())
    }
}
