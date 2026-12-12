pub use ntk_core::FailureCode;
use std::fmt;
#[derive(Debug)]
pub struct ExecutionFailure {
    pub status: FailureCode,
    pub message: String,
}
impl ExecutionFailure {
    pub fn new(status: FailureCode, message: impl fmt::Display) -> Self {
        Self {
            status,
            message: message.to_string(),
        }
    }
    pub fn code(error: &anyhow::Error) -> FailureCode {
        error
            .downcast_ref::<Self>()
            .map_or(FailureCode::UnknownError, |e| e.status)
    }
}
impl fmt::Display for ExecutionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.status, self.message)
    }
}
impl std::error::Error for ExecutionFailure {}

pub(super) fn classify(error: anyhow::Error, code: FailureCode) -> anyhow::Error {
    if error.is::<ExecutionFailure>() {
        error
    } else {
        ExecutionFailure::new(code, format!("{error:#}")).into()
    }
}
