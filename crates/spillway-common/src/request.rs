//! What a caller sends to `spillway-env` (`spec-spillway-env`, sections 2 and 4). A request is
//! untrusted: bounded in size, and every value is checked before use.

use std::fmt;
use std::str::FromStr;

use serde_json::{json, Map, Value};

use crate::envelope::{ContractError, CONTRACT, CONTRACT_MAX, CONTRACT_MIN};

/// Largest request read, in bytes.
pub const MAX_REQUEST_BYTES: usize = 64 * 1024;
/// Largest request of [`LONG_COMMANDS`]: a brief alone may hold 64 KiB, which JSON
/// can write on six bytes each, a task holds its instructions and log, an approval may name
/// many files, and a configuration holds a whole matrix.
pub const MAX_LONG_REQUEST_BYTES: usize = 512 * 1024;
const LONG_COMMANDS: [&str; 4] = [
    "agent.start",
    "configuration.import",
    "project.approve",
    "project.import",
];
/// Every command `spillway-orchestrator` sends to `spillway-env`, and no other: all that the SSH key
/// of a remote orchestrator may run.
pub const ORCHESTRATOR_COMMANDS: [&str; 17] = [
    "agent.logs",
    "agent.show",
    "agent.start",
    "agent.stop",
    "environment.info",
    "project.definition",
    "project.refs",
    "provider.check",
    "repo.list",
    "rule.show",
    "rule.start",
    "workspace.changes",
    "workspace.down",
    "workspace.list",
    "workspace.tests-show",
    "workspace.tests-start",
    "workspace.up",
];
const MAX_COMMAND_LEN: usize = 64;
const MAX_ACTOR_LEN: usize = 128;

/// Who is calling. Declared by the caller, not verified.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Actor {
    Operator,
    Orchestrator,
    /// `provider/model@version`.
    Model(String),
    #[default]
    Unknown,
}

impl fmt::Display for Actor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Operator => "operator",
            Self::Orchestrator => "orchestrator",
            Self::Model(id) => id,
            Self::Unknown => "unknown",
        })
    }
}

impl FromStr for Actor {
    type Err = ContractError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "operator" => Ok(Self::Operator),
            "orchestrator" => Ok(Self::Orchestrator),
            "unknown" => Ok(Self::Unknown),
            id if is_model_id(id) => Ok(Self::Model(id.into())),
            _ => Err(ContractError::invalid(
                "invalid actor: expected operator, orchestrator or provider/model@version",
            )),
        }
    }
}

/// `provider/model@version`, the syntax of `spillway-git-identity`.
pub fn is_model_id(text: &str) -> bool {
    let part = |s: &str, upper: bool, colon: bool| {
        let alnum = |c: char| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || (upper && c.is_ascii_uppercase())
        };
        s.starts_with(alnum)
            && s.chars()
                .all(|c| alnum(c) || matches!(c, '.' | '_' | '-') || (colon && c == ':'))
    };
    text.len() <= MAX_ACTOR_LEN
        && text.split_once('/').is_some_and(|(provider, rest)| {
            rest.split_once('@').is_some_and(|(model, version)| {
                part(provider, false, false)
                    && part(model, true, true)
                    && part(version, true, false)
            })
        })
}

/// One command to run, whichever form (CLI or RPC) it came in.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// `<group>.<verb>`, or `version`.
    pub command: String,
    pub actor: Actor,
    pub args: Map<String, Value>,
}

impl Request {
    /// Read an RPC request. `contract` and `command` are frozen: they are looked at first, so a
    /// request of another contract is refused as such even if the rest makes no sense here.
    pub fn parse(bytes: &[u8]) -> Result<Self, ContractError> {
        let too_large = || {
            ContractError::invalid(format!(
                "the request is larger than {MAX_REQUEST_BYTES} bytes"
            ))
        };
        if bytes.len() > MAX_LONG_REQUEST_BYTES {
            return Err(too_large());
        }
        // The parser's own message only holds a position, never the content.
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|e| ContractError::invalid(format!("the request is not valid JSON: {e}")))?;
        let Value::Object(mut fields) = value else {
            return Err(ContractError::invalid("the request is not a JSON object"));
        };
        let contract = fields
            .get("contract")
            .filter(|v| v.is_i64() || v.is_u64())
            .ok_or_else(|| ContractError::invalid("`contract` must be an integer"))?;
        if !contract
            .as_i64()
            .is_some_and(|c| (CONTRACT_MIN..=CONTRACT_MAX).contains(&c))
        {
            return Err(ContractError::incompatible(contract));
        }
        let command = match fields.remove("command") {
            Some(Value::String(c)) if !c.is_empty() && c.len() <= MAX_COMMAND_LEN => c,
            _ => {
                return Err(ContractError::invalid(format!(
                    "`command` must be a string of 1 to {MAX_COMMAND_LEN} bytes"
                )))
            }
        };
        if bytes.len() > MAX_REQUEST_BYTES && !LONG_COMMANDS.contains(&command.as_str()) {
            return Err(too_large());
        }
        let actor = match fields.remove("actor") {
            None => Actor::Unknown,
            Some(Value::String(actor)) => actor.parse()?,
            Some(_) => return Err(ContractError::invalid("`actor` must be a string")),
        };
        let args = match fields.remove("args") {
            None => Map::new(),
            Some(Value::Object(args)) => args,
            Some(_) => return Err(ContractError::invalid("`args` must be an object")),
        };
        Ok(Self {
            command,
            actor,
            args,
        })
    }

    /// The JSON a client writes on the standard input of `spillway-env rpc`.
    pub fn to_json(&self) -> String {
        json!({
            "contract": CONTRACT,
            "command": self.command,
            "actor": self.actor.to_string(),
            "args": self.args,
        })
        .to_string()
    }

    /// Refuse an argument the command does not know: ignoring it could change what the caller
    /// asked for.
    pub fn allow_args(&self, known: &[&str]) -> Result<(), ContractError> {
        match self.args.keys().find(|k| !known.contains(&k.as_str())) {
            None => Ok(()),
            Some(name) => {
                let name: String = name.chars().take(MAX_COMMAND_LEN).collect();
                Err(
                    ContractError::invalid(format!("{}: unknown argument {name:?}", self.command))
                        .detail("argument", name),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::ErrorCode;

    fn code(request: &str) -> ErrorCode {
        Request::parse(request.as_bytes()).unwrap_err().code
    }

    #[test]
    fn a_request_is_read_and_written_the_same() {
        let text = r#"{"contract":1,"command":"workspace.up","actor":"operator",
            "args":{"repo":"acme/demo-site","branch":"fix/login"}}"#;
        let request = Request::parse(text.as_bytes()).unwrap();
        assert_eq!(request.command, "workspace.up");
        assert_eq!(request.actor, Actor::Operator);
        assert_eq!(request.args["branch"], "fix/login");
        assert_eq!(Request::parse(request.to_json().as_bytes()), Ok(request));
    }

    #[test]
    fn only_a_brief_may_make_a_request_long() {
        let request = |command: &str, len: usize| {
            let brief = "x".repeat(len);
            format!(r#"{{"contract":1,"command":"{command}","args":{{"brief":"{brief}"}}}}"#)
        };
        assert!(Request::parse(request("agent.start", MAX_REQUEST_BYTES).as_bytes()).is_ok());
        assert_eq!(
            code(&request("workspace.up", MAX_REQUEST_BYTES)),
            ErrorCode::InvalidRequest
        );
        assert_eq!(
            code(&request("agent.start", MAX_LONG_REQUEST_BYTES)),
            ErrorCode::InvalidRequest
        );
    }

    #[test]
    fn actor_and_args_are_optional_and_added_fields_are_ignored() {
        let r = Request::parse(br#"{"contract":1,"command":"x","added_later":true}"#).unwrap();
        assert_eq!((r.actor, r.args.len()), (Actor::Unknown, 0));
    }

    #[test]
    fn malformed_requests_are_invalid() {
        for bad in [
            "",
            "not json",
            "[]",
            "null",
            "{}",
            r#"{"contract":1}"#,
            r#"{"command":"x"}"#,
            r#"{"contract":"1","command":"x"}"#,
            r#"{"contract":1.5,"command":"x"}"#,
            r#"{"contract":null,"command":"x"}"#,
            r#"{"contract":1,"command":""}"#,
            r#"{"contract":1,"command":7}"#,
            r#"{"contract":1,"command":"x","actor":1}"#,
            r#"{"contract":1,"command":"x","actor":"root"}"#,
            r#"{"contract":1,"command":"x","args":[]}"#,
            r#"{"contract":1,"command":"x"} {}"#,
        ] {
            assert_eq!(code(bad), ErrorCode::InvalidRequest, "{bad}");
        }
        assert_eq!(
            code(&format!(
                r#"{{"contract":1,"command":"{}"}}"#,
                "x".repeat(MAX_COMMAND_LEN + 1)
            )),
            ErrorCode::InvalidRequest
        );
        assert_eq!(code(&"[".repeat(10_000)), ErrorCode::InvalidRequest);
        assert!(Request::parse(b"{\"contract\":1,\"command\":\"\xff\"}").is_err());
    }

    #[test]
    fn the_size_limit_is_exact() {
        let mut text = r#"{"contract":1,"command":"x"}"#.to_string();
        text.push_str(&" ".repeat(MAX_REQUEST_BYTES - text.len()));
        assert!(Request::parse(text.as_bytes()).is_ok());
        text.push(' ');
        assert_eq!(code(&text), ErrorCode::InvalidRequest);
    }

    #[test]
    fn another_contract_is_refused_before_anything_else_is_read() {
        for contract in ["0", "2", "-1", "18446744073709551615"] {
            let bad = format!(r#"{{"contract":{contract},"command":{{}},"actor":[],"args":3}}"#);
            assert_eq!(code(&bad), ErrorCode::IncompatibleContract, "{contract}");
        }
    }

    #[test]
    fn model_ids_follow_the_syntax_of_the_git_identity() {
        for good in [
            "mistral/devstral-2@25.12",
            "anthropic/claude-opus-5-5@20261101",
            "a/B:c@1",
        ] {
            assert_eq!(good.parse(), Ok(Actor::Model(good.into())));
            assert_eq!(good.parse::<Actor>().unwrap().to_string(), good);
        }
        for bad in [
            "",
            "human",
            "a/b",
            "a@1",
            "A/b@1",
            "/b@1",
            "a/@1",
            "a/b@",
            "a/b@1@2",
            "a/b/c@1",
            "a/b@1\n",
            "a/b@$(id)",
            "-a/b@1",
        ] {
            assert!(bad.parse::<Actor>().is_err(), "{bad:?}");
        }
        assert!(!is_model_id(&format!("a/b@{}", "1".repeat(MAX_ACTOR_LEN))));
    }

    #[test]
    fn unknown_arguments_are_named() {
        let r = Request::parse(br#"{"contract":1,"command":"x","args":{"a":1,"b":2}}"#).unwrap();
        assert!(r.allow_args(&["a", "b"]).is_ok());
        let error = r.allow_args(&["a"]).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert_eq!(error.details["argument"], "b");
    }
}
