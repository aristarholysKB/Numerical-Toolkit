use super::profile::Output;
use anyhow::{ensure, Context, Result};
use ntk_core::{ConvergenceInfo, EvaluationStatus, Quantity};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireResult {
    pub status: EvaluationStatus,
    pub convergence: ConvergenceInfo,
    pub outputs: BTreeMap<String, Quantity>,
    #[serde(default)]
    pub diagnostics: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    run_id: String,
    dataset: String,
    expressions: BTreeMap<String, String>,
    units: BTreeMap<String, String>,
    sha256: String,
}

pub(super) fn read(dir: &Path, profile: &super::Profile) -> Result<WireResult> {
    let format = &profile.output_format;
    let units = &profile.outputs;
    let path = dir.join(&profile.output_file);
    use std::io::Read;
    let attrs = path
        .symlink_metadata()
        .with_context(|| format!("expected output {}", path.display()))?;
    ensure!(
        attrs.file_type().is_file(),
        "expected a regular solver output file"
    );
    let mut bytes = Vec::new();
    std::fs::File::open(&path)?
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 4 * 1024 * 1024,
        "solver output exceeds 4 MiB"
    );
    if let Some(export) = &profile.export {
        use sha2::{Digest, Sha256};
        let proof: Proof = super::read_json(&dir.join("export.json"))?;
        ensure!(
            proof.run_id == super::run_id(dir),
            "stale export from a different run"
        );
        ensure!(proof.dataset == export.dataset, "unexpected dataset");
        ensure!(
            proof.expressions == export.expressions,
            "unexpected export expressions"
        );
        ensure!(proof.units == *units, "unexpected export units");
        ensure!(
            proof.sha256 == format!("{:x}", Sha256::digest(&bytes)),
            "export digest mismatch"
        );
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    match format {
        Output::Json => Ok(serde_json::from_slice(bytes).context("invalid result JSON")?),
        Output::Table {
            status_column,
            convergence_column,
            columns,
            ..
        }
        | Output::NumericTable {
            status_column,
            convergence_column,
            columns,
        } => {
            let (header, record) = if let Output::Table {
                delimiter, select, ..
            } = format
            {
                let mut reader = csv::ReaderBuilder::new()
                    .delimiter(*delimiter as u8)
                    .trim(csv::Trim::All)
                    .from_reader(bytes);
                let header = reader.headers()?.clone();
                let keys = select
                    .iter()
                    .map(|(key, wanted)| {
                        ensure!(wanted.is_finite(), "nonfinite table selector");
                        let mut matches = header.iter().enumerate().filter(|(_, name)| name == key);
                        let (i, _) = matches
                            .next()
                            .with_context(|| format!("missing selector {key}"))?;
                        ensure!(matches.next().is_none(), "ambiguous selector column {key}");
                        Ok((i, *wanted))
                    })
                    .collect::<Result<Vec<_>>>()?;
                let mut selected = None;
                for row in reader.records() {
                    let row = row?;
                    let mut matches = true;
                    for &(i, wanted) in &keys {
                        let found = row[i]
                            .parse::<f64>()
                            .context("non-numeric sweep or time coordinate")?;
                        ensure!(found.is_finite(), "invalid sweep or time coordinate");
                        matches &= found == wanted;
                    }
                    if matches {
                        ensure!(selected.is_none(), "expected exactly one output row");
                        selected = Some(row);
                    }
                }
                let row = selected.context("missing output row matching selectors")?;
                (header, row)
            } else {
                let mut lines = std::str::from_utf8(bytes)?
                    .lines()
                    .filter(|l| !l.trim().is_empty());
                let header: csv::StringRecord = lines
                    .next()
                    .context("missing header")?
                    .split_whitespace()
                    .collect();
                let row: csv::StringRecord = lines
                    .next()
                    .context("missing output row")?
                    .split_whitespace()
                    .collect();
                ensure!(
                    lines.next().is_none() && header.len() == row.len(),
                    "expected one complete numeric row"
                );
                (header, row)
            };
            let get = |name: &str| -> Result<&str> {
                let mut matches = header.iter().enumerate().filter(|(_, key)| *key == name);
                let (i, _) = matches
                    .next()
                    .with_context(|| format!("missing column {name}"))?;
                ensure!(matches.next().is_none(), "duplicate column {name}");
                Ok(&record[i])
            };
            let converged = if matches!(format, Output::NumericTable { .. }) {
                ensure!(
                    get(status_column)?.parse::<f64>()? == 1.0,
                    "numeric success flag must equal one"
                );
                get(convergence_column)?.parse::<f64>()? == 1.0
            } else {
                let status: EvaluationStatus = serde_json::from_value(get(status_column)?.into())
                    .context("unrecognized table evaluation status")?;
                if status != EvaluationStatus::Succeeded {
                    return Err(
                        super::ExecutionFailure::new(status.into(), get(status_column)?).into(),
                    );
                }
                get(convergence_column)?
                    .parse::<bool>()
                    .context("convergence field must be true or false")?
            };
            let mut outputs = BTreeMap::new();
            for (key, col) in columns {
                outputs.insert(
                    key.clone(),
                    Quantity::new(get(col)?.parse::<f64>()?, &units[key]),
                );
            }
            Ok(WireResult {
                status: EvaluationStatus::Succeeded,
                convergence: ConvergenceInfo {
                    converged,
                    residual: None,
                    iterations: None,
                },
                outputs,
                diagnostics: vec![],
            })
        }
    }
}
