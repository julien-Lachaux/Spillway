//! Why an operation of the client failed: the exit status of the command line, a code for the
//! desktop application, and a message for both.

use spillway_routing::plain;

use crate::client::Problem;
use crate::github::Refused;

#[derive(Debug)]
pub struct Failure {
    pub status: u8,
    pub code: String,
    pub message: String,
    /// What it is about, when the message names something the reader must act on.
    pub subject: Option<String>,
}

/// What was asked is malformed.
pub fn usage(message: impl Into<String>) -> Failure {
    Failure {
        status: 2,
        code: "invalid_request".into(),
        message: message.into(),
        subject: None,
    }
}

pub fn failed(message: impl Into<String>) -> Failure {
    Failure {
        status: 1,
        code: "failed".into(),
        message: message.into(),
        subject: None,
    }
}

/// A failure the desktop application tells apart from the others.
pub fn coded(code: &str, message: impl Into<String>) -> Failure {
    Failure {
        code: code.into(),
        ..failed(message)
    }
}

impl From<Refused> for Failure {
    fn from(refused: Refused) -> Self {
        Self {
            code: refused.code.into(),
            ..failed(refused.message)
        }
    }
}

/// A problem of the environment `name`.
pub fn of(name: &str, problem: &Problem) -> Failure {
    let code = match problem {
        Problem::Unreachable(_) => "unreachable".into(),
        Problem::Incompatible(_) => "incompatible_contract".into(),
        Problem::Refused(error) => plain(error.code.as_str()),
    };
    Failure {
        status: problem.exit_status(),
        code,
        message: format!("{name}: {}", problem.text()),
        subject: None,
    }
}
