//! Solver-independent, serializable contracts. No process, GUI or storage dependencies.
#![forbid(unsafe_code)]
pub mod fidelity;
pub mod mesh;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A scalar physical quantity. Adapters define accepted units; NTK never silently converts them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quantity {
    pub value: f64,
    pub unit: String,
}

impl Quantity {
    pub fn new(value: f64, unit: impl Into<String>) -> Self {
        Self {
            value,
            unit: unit.into(),
        }
    }

    pub fn validate(&self) -> Result<(), SolverError> {
        if !self.value.is_finite() {
            return Err(SolverError::Validation("quantity must be finite".into()));
        }
        if self.unit.trim().is_empty() {
            return Err(SolverError::Validation(
                "quantity unit must be explicit (use '1' for dimensionless values)".into(),
            ));
        }
        Ok(())
    }
}

/// All inputs that can affect a solver evaluation, including model identity.
/// `model_hash` must change whenever the physical model changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvaluationRequest {
    pub parameters: BTreeMap<String, Quantity>,
    pub model_id: String,
    pub model_hash: String,
    /// Absolute requested output accuracy in the output quantity's unit.
    pub requested_accuracy: Option<f64>,
    /// Adapter-specific study settings; retained unchanged in experiment snapshots.
    pub study: serde_json::Value,
    pub time_limit_ms: Option<u64>,
    pub requested_outputs: Vec<String>,
}

impl EvaluationRequest {
    pub fn validate(&self) -> Result<(), SolverError> {
        if self.model_id.trim().is_empty() || self.model_hash.trim().is_empty() {
            return Err(SolverError::Validation(
                "model_id and model_hash must be nonempty".into(),
            ));
        }
        if self.parameters.is_empty() {
            return Err(SolverError::Validation(
                "at least one input parameter is required".into(),
            ));
        }
        for (name, value) in &self.parameters {
            if name.trim().is_empty() {
                return Err(SolverError::Validation(
                    "parameter names must be nonempty".into(),
                ));
            }
            value.validate()?;
        }
        if let Some(accuracy) = self.requested_accuracy {
            if !accuracy.is_finite() || accuracy <= 0.0 {
                return Err(SolverError::Validation(
                    "requested_accuracy must be finite and positive".into(),
                ));
            }
        }
        if self.time_limit_ms == Some(0) {
            return Err(SolverError::Validation(
                "time_limit_ms must be positive".into(),
            ));
        }
        if self.requested_outputs.is_empty() {
            return Err(SolverError::Validation(
                "at least one output quantity is required".into(),
            ));
        }
        let mut unique = BTreeSet::new();
        for output in &self.requested_outputs {
            if output.trim().is_empty() || !unique.insert(output) {
                return Err(SolverError::Validation(
                    "output names must be nonempty and unique".into(),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvaluationStatus {
    Succeeded,
    Failed,
    Cancelled,
    #[serde(alias = "timeout")]
    TimedOut,
    NonConverged,
    OutOfMemory,
    InvalidGeometry,
    InvalidPhysics,
    InvalidInput,
    ExportFailed,
    LicenseError,
    LaunchFailed,
    UnknownError,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FailureCode {
    Succeeded,
    NonConverged,
    Timeout,
    OutOfMemory,
    InvalidGeometry,
    InvalidPhysics,
    InvalidInput,
    ExportFailed,
    LicenseError,
    LaunchFailed,
    Cancelled,
    UnknownError,
}
impl From<EvaluationStatus> for FailureCode {
    fn from(status: EvaluationStatus) -> Self {
        use EvaluationStatus as S;
        match status {
            S::Succeeded => Self::Succeeded,
            S::Failed | S::UnknownError => Self::UnknownError,
            S::TimedOut => Self::Timeout,
            S::Cancelled => Self::Cancelled,
            S::NonConverged => Self::NonConverged,
            S::OutOfMemory => Self::OutOfMemory,
            S::InvalidGeometry => Self::InvalidGeometry,
            S::InvalidPhysics => Self::InvalidPhysics,
            S::InvalidInput => Self::InvalidInput,
            S::ExportFailed => Self::ExportFailed,
            S::LicenseError => Self::LicenseError,
            S::LaunchFailed => Self::LaunchFailed,
        }
    }
}
impl FailureCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::NonConverged => "non_converged",
            Self::Timeout => "timeout",
            Self::OutOfMemory => "out_of_memory",
            Self::InvalidGeometry => "invalid_geometry",
            Self::InvalidPhysics => "invalid_physics",
            Self::InvalidInput => "invalid_input",
            Self::ExportFailed => "export_failed",
            Self::LicenseError => "license_error",
            Self::LaunchFailed => "launch_failed",
            Self::Cancelled => "cancelled",
            Self::UnknownError => "unknown_error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConvergenceInfo {
    pub converged: bool,
    pub residual: Option<f64>,
    pub iterations: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvaluationResult {
    pub inputs: BTreeMap<String, Quantity>,
    pub outputs: BTreeMap<String, Quantity>,
    pub status: EvaluationStatus,
    pub elapsed_ms: u64,
    pub convergence: ConvergenceInfo,
    pub diagnostics: Vec<String>,
    pub metadata: BTreeMap<String, String>,
}

impl EvaluationResult {
    /// Reject failed, unconverged, mismatched and non-finite evaluations before numerical use.
    /// Correct output *units* are adapter-specific and must also be checked by the consumer.
    pub fn validate_for(&self, request: &EvaluationRequest) -> Result<(), SolverError> {
        request.validate()?;
        if self.status != EvaluationStatus::Succeeded {
            return Err(SolverError::InvalidResult(format!(
                "evaluation status is {:?}",
                self.status
            )));
        }
        if !self.convergence.converged {
            return Err(SolverError::InvalidResult("solver did not converge".into()));
        }
        if self.inputs != request.parameters {
            return Err(SolverError::InvalidResult(
                "result inputs do not match request".into(),
            ));
        }
        if let Some(residual) = self.convergence.residual {
            if !residual.is_finite() || residual < 0.0 {
                return Err(SolverError::InvalidResult(
                    "convergence residual must be finite and nonnegative".into(),
                ));
            }
        }
        for (name, value) in &self.outputs {
            if name.trim().is_empty() {
                return Err(SolverError::InvalidResult(
                    "output names must be nonempty".into(),
                ));
            }
            value
                .validate()
                .map_err(|error| SolverError::InvalidResult(error.to_string()))?;
        }
        for name in &request.requested_outputs {
            if !self.outputs.contains_key(name) {
                return Err(SolverError::InvalidResult(format!(
                    "missing requested output {name}"
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolverCapabilities {
    pub name: String,
    /// Adapter version is part of reproducible experiment identity.
    pub version: String,
    pub supports_batch: bool,
    pub supports_cancellation: bool,
}

#[derive(Debug, Error)]
pub enum SolverError {
    #[error("{code:?}: {message}")]
    Execution { code: FailureCode, message: String },
    #[error("invalid solver request: {0}")]
    Validation(String),
    #[error("solver failed: {0}")]
    Failed(String),
    #[error("invalid solver result: {0}")]
    InvalidResult(String),
}

/// Synchronous external-solver contract. Numerical algorithms never depend on an adapter.
pub trait Solver {
    fn capabilities(&self) -> SolverCapabilities;
    fn validate(&self, request: &EvaluationRequest) -> Result<(), SolverError>;
    fn evaluate(&mut self, request: &EvaluationRequest) -> Result<EvaluationResult, SolverError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> EvaluationRequest {
        EvaluationRequest {
            parameters: BTreeMap::from([("x".into(), Quantity::new(1.0, "1"))]),
            model_id: "test".into(),
            model_hash: "revision-1".into(),
            requested_accuracy: Some(1e-6),
            study: serde_json::json!({"study": "stationary"}),
            time_limit_ms: Some(1000),
            requested_outputs: vec!["y".into()],
        }
    }

    fn result(request: &EvaluationRequest) -> EvaluationResult {
        EvaluationResult {
            inputs: request.parameters.clone(),
            outputs: BTreeMap::from([("y".into(), Quantity::new(2.0, "1"))]),
            status: EvaluationStatus::Succeeded,
            elapsed_ms: 0,
            convergence: ConvergenceInfo {
                converged: true,
                residual: Some(0.0),
                iterations: Some(1),
            },
            diagnostics: vec![],
            metadata: BTreeMap::new(),
        }
    }

    #[test]
    fn rejects_nonfinite_quantities_and_bad_units() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut request = request();
            request.parameters.get_mut("x").unwrap().value = value;
            assert!(request.validate().is_err());
        }
        assert!(Quantity::new(0.0, " ").validate().is_err());
        assert!(Quantity::new(0.0, "1").validate().is_ok());
    }

    #[test]
    fn validates_request_identity_outputs_accuracy_and_time() {
        let valid = request();
        assert!(valid.validate().is_ok());
        let mut invalid = valid.clone();
        invalid.model_hash.clear();
        assert!(invalid.validate().is_err());
        let mut invalid = valid.clone();
        invalid.requested_outputs.push("y".into());
        assert!(invalid.validate().is_err());
        let mut invalid = valid.clone();
        invalid.requested_outputs.clear();
        assert!(invalid.validate().is_err());
        let mut invalid = valid.clone();
        invalid.time_limit_ms = Some(0);
        assert!(invalid.validate().is_err());
        for accuracy in [-1.0, 0.0, f64::NAN, f64::INFINITY] {
            let mut invalid = valid.clone();
            invalid.requested_accuracy = Some(accuracy);
            assert!(invalid.validate().is_err());
        }
    }

    #[test]
    fn never_accepts_failed_or_unconverged_result() {
        let request = request();
        let valid = result(&request);
        assert!(valid.validate_for(&request).is_ok());
        for status in [
            EvaluationStatus::Failed,
            EvaluationStatus::TimedOut,
            EvaluationStatus::Cancelled,
        ] {
            let mut invalid = valid.clone();
            invalid.status = status;
            assert!(invalid.validate_for(&request).is_err());
        }
        let mut invalid = valid.clone();
        invalid.convergence.converged = false;
        assert!(invalid.validate_for(&request).is_err());
        let mut invalid = valid.clone();
        invalid.convergence.residual = Some(f64::NAN);
        assert!(invalid.validate_for(&request).is_err());
    }

    #[test]
    fn rejects_missing_nonfinite_and_mismatched_results() {
        let request = request();
        let valid = result(&request);
        let mut invalid = valid.clone();
        invalid.outputs.clear();
        assert!(invalid.validate_for(&request).is_err());
        let mut invalid = valid.clone();
        invalid.inputs.get_mut("x").unwrap().value = 2.0;
        assert!(invalid.validate_for(&request).is_err());
        let mut invalid = valid.clone();
        invalid.outputs.get_mut("y").unwrap().value = f64::INFINITY;
        assert!(invalid.validate_for(&request).is_err());
    }

    #[test]
    fn request_and_result_round_trip() {
        let request = request();
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(
            request,
            serde_json::from_str::<EvaluationRequest>(&json).unwrap()
        );
        let result = result(&request);
        let json = serde_json::to_string(&result).unwrap();
        assert_eq!(
            result,
            serde_json::from_str::<EvaluationResult>(&json).unwrap()
        );
    }
}
