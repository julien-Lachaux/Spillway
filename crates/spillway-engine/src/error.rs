//! The errors of every engine. `spillway-env` maps them to its contract code
//! `runtime_error`, with [`EngineError::variant`] in the details.

use std::fmt;

use crate::CapabilityName;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// The engine cannot be reached or started.
    Unavailable(String),
    /// The named object does not exist.
    NotFound(String),
    /// The object already exists, or is in use by another one.
    Conflict(String),
    /// The engine lacks a capability the request needs. Nothing was created.
    Unsupported(CapabilityName),
    /// The request itself is refused. Nothing was created.
    InvalidSpec(String),
    /// The engine did not answer in time. The operation may still have taken effect.
    Timeout(String),
    /// The engine's output failed validation.
    UntrustedOutput(String),
    /// Any other failure reported by the engine (message cleaned and capped).
    Runtime { message: String },
}

impl EngineError {
    /// Stable name of the variant, for error details.
    pub fn variant(&self) -> &'static str {
        match self {
            Self::Unavailable(_) => "unavailable",
            Self::NotFound(_) => "not_found",
            Self::Conflict(_) => "conflict",
            Self::Unsupported(_) => "unsupported",
            Self::InvalidSpec(_) => "invalid_spec",
            Self::Timeout(_) => "timeout",
            Self::UntrustedOutput(_) => "untrusted_output",
            Self::Runtime { .. } => "runtime",
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(m) => write!(f, "container engine unavailable: {m}"),
            Self::NotFound(m) => write!(f, "not found: {m}"),
            Self::Conflict(m) => write!(f, "conflict: {m}"),
            Self::Unsupported(c) => write!(f, "the container engine does not support {c}"),
            Self::InvalidSpec(m) => write!(f, "invalid request: {m}"),
            Self::Timeout(m) => write!(f, "timed out: {m}"),
            Self::UntrustedOutput(m) => write!(f, "invalid engine output: {m}"),
            Self::Runtime { message } => write!(f, "container engine error: {message}"),
        }
    }
}

impl std::error::Error for EngineError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_have_stable_distinct_names_and_messages() {
        let all = [
            EngineError::Unavailable("x".into()),
            EngineError::NotFound("x".into()),
            EngineError::Conflict("x".into()),
            EngineError::Unsupported(CapabilityName::Rootless),
            EngineError::InvalidSpec("x".into()),
            EngineError::Timeout("x".into()),
            EngineError::UntrustedOutput("x".into()),
            EngineError::Runtime {
                message: "x".into(),
            },
        ];
        let mut names: Vec<_> = all.iter().map(EngineError::variant).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all.len());
        assert!(all[3].to_string().contains("rootless"));
    }
}
