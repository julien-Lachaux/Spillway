//! What `spillway-env` prints on stdout: event lines, then one result line
//! (`spec-spillway-env`, sections 3 and 4).

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// The contract this version of the programs speaks.
pub const CONTRACT: i64 = 1;
/// The oldest and newest contracts this version of `spillway-env` answers.
pub const CONTRACT_MIN: i64 = 1;
pub const CONTRACT_MAX: i64 = 1;

/// The line printed by `spillway-env version`. These four fields are frozen for ever.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionInfo {
    pub name: String,
    pub version: String,
    pub contract_min: i64,
    pub contract_max: i64,
}

impl VersionInfo {
    pub fn current() -> Self {
        Self {
            name: "spillway-env".into(),
            version: crate::version().into(),
            contract_min: CONTRACT_MIN,
            contract_max: CONTRACT_MAX,
        }
    }

    /// Whether this environment answers requests of `contract`.
    pub fn supports(&self, contract: i64) -> bool {
        (self.contract_min..=self.contract_max).contains(&contract)
    }
}

macro_rules! error_codes {
    ($($variant:ident => $code:literal,)*) => {
        /// Stable error codes: for programs, unlike the message.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum ErrorCode {
            $(#[serde(rename = $code)] $variant,)*
            /// A code added by a newer `spillway-env`. Only ever read, never sent.
            #[serde(other)]
            Unrecognised,
        }

        impl ErrorCode {
            /// Every code of the contract.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $code,)*
                    Self::Unrecognised => "unrecognised",
                }
            }
        }
    };
}

error_codes! {
    InvalidRequest => "invalid_request",
    SessionMismatch => "session_mismatch",
    PostureViolation => "posture_violation",
    UnknownCommand => "unknown_command",
    IncompatibleContract => "incompatible_contract",
    NotConfigured => "not_configured",
    NotPermitted => "not_permitted",
    Busy => "busy",
    LimitReached => "limit_reached",
    LimitAboveCeiling => "limit_above_ceiling",
    UnknownWorkspace => "unknown_workspace",
    UnknownRepo => "unknown_repo",
    UnknownWorktree => "unknown_worktree",
    UnknownRun => "unknown_run",
    InvalidBranch => "invalid_branch",
    HookFailed => "hook_failed",
    CommandNotApproved => "command_not_approved",
    RouteInUse => "route_in_use",
    UpdateRefused => "update_refused",
    WorkspaceNotReady => "workspace_not_ready",
    Interrupted => "interrupted",
    WorktreeDirty => "worktree_dirty",
    WorktreeInUse => "worktree_in_use",
    RepoInUse => "repo_in_use",
    UnsupportedUrl => "unsupported_url",
    DeployKeyRejected => "deploy_key_rejected",
    CloneFailed => "clone_failed",
    ProjectRequiresNewer => "project_requires_newer",
    RuntimeError => "runtime_error",
    Internal => "internal",
    // The codes `spillway-orchestrator` adds to the above (`spec-orchestrator`).
    UnknownTask => "unknown_task",
    InvalidState => "invalid_state",
    AgentInactive => "agent_inactive",
    UnknownLevel => "unknown_level",
    ApprovalRequired => "approval_required",
    NoModel => "no_model",
    TooManyAttempts => "too_many_attempts",
    JournalUnavailable => "journal_unavailable",
    ProjectNotAssigned => "project_not_assigned",
    ProjectAlreadyAssigned => "project_already_assigned",
    TasksRunning => "tasks_running",
}

impl ErrorCode {
    /// 2: invalid request or usage. 3: incompatible contract. 1: any other failure.
    /// 255 is SSH's own failure and is never used.
    pub fn exit_status(self) -> u8 {
        match self {
            Self::InvalidRequest | Self::UnknownCommand => 2,
            Self::IncompatibleContract => 3,
            _ => 1,
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The `error` object of a failure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContractError {
    pub code: ErrorCode,
    /// English text for people; may change.
    pub message: String,
    #[serde(default)]
    pub details: Map<String, Value>,
}

impl ContractError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: Map::new(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidRequest, message)
    }

    pub fn detail(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.details.insert(key.into(), value.into());
        self
    }

    /// The frozen answer to a request of a contract outside the supported range.
    pub fn incompatible(contract: &Value) -> Self {
        Self::new(
            ErrorCode::IncompatibleContract,
            format!(
                "contract {contract} is not supported: this environment supports {CONTRACT_MIN} to {CONTRACT_MAX}"
            ),
        )
        .detail("contract_min", CONTRACT_MIN)
        .detail("contract_max", CONTRACT_MAX)
    }
}

impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for ContractError {}

/// The result of a command: the last line on stdout.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Success(Value),
    Failure(ContractError),
}

impl Reply {
    pub fn exit_status(&self) -> u8 {
        match self {
            Self::Success(_) => 0,
            Self::Failure(error) => error.code.exit_status(),
        }
    }

    /// One JSON object on one line, without the line ending.
    pub fn to_line(&self) -> String {
        match self {
            Self::Success(data) => json!({"ok": true, "contract": CONTRACT, "data": data}),
            Self::Failure(error) => json!({"ok": false, "contract": CONTRACT, "error": error}),
        }
        .to_string()
    }

    /// Read a result line. `None` when it is not one: the caller treats the environment as
    /// unreachable, never as an empty answer.
    pub fn parse_line(line: &str) -> Option<Self> {
        let mut value: Value = serde_json::from_str(line).ok()?;
        value.get("contract")?.as_i64()?;
        if value.get("ok")?.as_bool()? {
            Some(Self::Success(value.get_mut("data")?.take()))
        } else {
            let error = value.get_mut("error")?.take();
            serde_json::from_value(error).ok().map(Self::Failure)
        }
    }
}

/// A progress line of a long command, before the result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum Event {
    Step {
        step: String,
        message: String,
    },
    Output {
        stream: String,
        line: String,
    },
    /// Something that does not stop the command (`limit_exceeded`).
    Warning {
        code: String,
        message: String,
    },
    /// A kind added by a newer `spillway-env`: to be ignored. Only ever read, never sent.
    #[serde(other)]
    Unrecognised,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_line_is_frozen() {
        assert_eq!(
            serde_json::to_string(&VersionInfo::current()).unwrap(),
            format!(
                r#"{{"name":"spillway-env","version":"{}","contract_min":1,"contract_max":1}}"#,
                crate::version()
            )
        );
        // Fields added later are ignored.
        let newer =
            r#"{"name":"spillway-env","version":"9.0.0","contract_min":2,"contract_max":4,"x":[]}"#;
        let newer: VersionInfo = serde_json::from_str(newer).unwrap();
        let answers: Vec<_> = (1..=5).filter(|c| newer.supports(*c)).collect();
        assert_eq!(answers, [2, 3, 4]);
    }

    #[test]
    fn codes_have_one_name_everywhere_and_a_documented_exit_status() {
        for code in ErrorCode::ALL {
            assert_eq!(serde_json::to_value(code).unwrap(), code.as_str());
            assert_eq!(
                serde_json::from_value::<ErrorCode>(code.as_str().into()).unwrap(),
                *code
            );
            let status = match code.as_str() {
                "invalid_request" | "unknown_command" => 2,
                "incompatible_contract" => 3,
                _ => 1,
            };
            assert_eq!(code.exit_status(), status, "{code}");
        }
        assert_eq!(ErrorCode::ALL.len(), 41);
        assert_eq!(
            serde_json::from_str::<ErrorCode>(r#""added_later""#).unwrap(),
            ErrorCode::Unrecognised
        );
    }

    #[test]
    fn a_refusal_of_the_orchestrator_keeps_its_code() {
        for code in [
            "unknown_task",
            "invalid_state",
            "agent_inactive",
            "unknown_level",
            "approval_required",
            "no_model",
            "too_many_attempts",
            "journal_unavailable",
            "project_not_assigned",
            "project_already_assigned",
            "tasks_running",
        ] {
            let line =
                format!(r#"{{"ok":false,"contract":1,"error":{{"code":"{code}","message":"m"}}}}"#);
            let Some(Reply::Failure(error)) = Reply::parse_line(&line) else {
                panic!("not a failure: {line}");
            };
            assert_eq!(error.code.as_str(), code);
            assert_eq!(error.code.exit_status(), 1, "{code}");
        }
    }

    #[test]
    fn replies_have_the_shape_of_the_contract() {
        let success = Reply::Success(json!({"a": 1}));
        assert_eq!(
            serde_json::from_str::<Value>(&success.to_line()).unwrap(),
            json!({"ok": true, "contract": 1, "data": {"a": 1}})
        );
        assert_eq!(success.exit_status(), 0);

        let failure = Reply::Failure(
            ContractError::new(ErrorCode::LimitReached, "two\nlines").detail("max", 4),
        );
        let line = failure.to_line();
        assert!(!line.contains('\n'), "one line: {line}");
        assert_eq!(
            serde_json::from_str::<Value>(&line).unwrap(),
            json!({"ok": false, "contract": 1, "error":
                {"code": "limit_reached", "message": "two\nlines", "details": {"max": 4}}})
        );
        for reply in [success, failure] {
            assert_eq!(Reply::parse_line(&reply.to_line()), Some(reply));
        }
    }

    #[test]
    fn the_incompatible_contract_failure_is_frozen() {
        let error = ContractError::incompatible(&json!(7));
        assert_eq!(error.code.exit_status(), 3);
        assert_eq!(
            Value::Object(error.details),
            json!({"contract_min": 1, "contract_max": 1})
        );
    }

    #[test]
    fn a_line_that_is_not_a_result_is_not_an_answer() {
        for line in [
            "",
            "Connection closed",
            "{}",
            "[]",
            r#"{"ok":true,"contract":1}"#,
            r#"{"ok":true,"data":{}}"#,
            r#"{"ok":false,"contract":1}"#,
            r#"{"ok":false,"contract":1,"error":"x"}"#,
            r#"{"event":"step","step":"hook","message":"m"}"#,
        ] {
            assert_eq!(Reply::parse_line(line), None, "{line}");
        }
    }

    #[test]
    fn events_round_trip_and_unknown_kinds_are_tolerated() {
        let step = Event::Step {
            step: "hook".into(),
            message: "m".into(),
        };
        let line = serde_json::to_string(&step).unwrap();
        assert_eq!(line, r#"{"event":"step","step":"hook","message":"m"}"#);
        assert_eq!(serde_json::from_str::<Event>(&line).unwrap(), step);
        let output = r#"{"event":"output","stream":"hook","line":"l","added":1}"#;
        assert!(matches!(
            serde_json::from_str(output).unwrap(),
            Event::Output { .. }
        ));
        assert_eq!(
            serde_json::from_str::<Event>(r#"{"event":"later","x":1}"#).unwrap(),
            Event::Unrecognised
        );
    }
}
