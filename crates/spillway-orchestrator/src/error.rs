//! Failures of the orchestrator's `rpc`: the envelope of `spillway-env`, with the codes of the
//! orchestrator beside those of the envelope.

use serde_json::{json, Map, Value};
use spillway_common::envelope::{ContractError, ErrorCode, CONTRACT};

#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
    pub details: Map<String, Value>,
}

impl Failure {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: Map::new(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_request", message)
    }

    pub fn runtime(message: impl Into<String>) -> Self {
        Self::new("runtime_error", message)
    }

    /// As for `spillway-env`: 2 invalid request, 3 incompatible contract, 1 otherwise.
    pub fn exit_status(&self) -> u8 {
        match self.code {
            "invalid_request" => ErrorCode::InvalidRequest.exit_status(),
            "unknown_command" => ErrorCode::UnknownCommand.exit_status(),
            "incompatible_contract" => ErrorCode::IncompatibleContract.exit_status(),
            _ => 1,
        }
    }
}

impl From<ContractError> for Failure {
    fn from(e: ContractError) -> Self {
        Self {
            code: e.code.as_str(),
            message: e.message,
            details: e.details,
        }
    }
}

/// The result line and the exit status of an answer.
pub fn line(answer: &Result<Value, Failure>) -> (String, u8) {
    match answer {
        Ok(data) => (
            json!({"ok": true, "contract": CONTRACT, "data": data}).to_string(),
            0,
        ),
        Err(f) => (
            json!({"ok": false, "contract": CONTRACT, "error":
                {"code": f.code, "message": f.message, "details": f.details}})
            .to_string(),
            f.exit_status(),
        ),
    }
}
