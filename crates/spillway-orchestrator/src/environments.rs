//! The environments, as the orchestrator talks to them: `spillway-env` requests, to the local
//! one or over SSH to those of `environments.toml` (the file and host keys of the client).

use std::time::Duration;

use serde_json::{Map, Value};
use spillway::environments::{self, Entry, LOCAL};
use spillway::transport::{self, Pin, Program, Target, Verb};
use spillway_common::envelope::{ContractError, Reply};
use spillway_common::request::{Actor, Request};

use crate::configuration;

const LIMIT: Duration = Duration::from_secs(60);
/// `workspace.up` runs the project's command and waits for its URL.
const UP_LIMIT: Duration = Duration::from_secs(45 * 60);

/// Why a call gave no result.
#[derive(Debug, Clone, PartialEq)]
pub enum CallError {
    /// No result: what was asked may or may not have been done.
    Unreachable(String),
    Refused(ContractError),
}

pub trait Environments: Sync {
    /// Whether the orchestrator has what it needs to call this environment.
    fn knows(&self, _environment: &str) -> bool {
        true
    }

    fn call(&self, environment: &str, command: &str, args: Value) -> Result<Value, CallError>;
}

/// The real ones.
pub struct Remote;

fn target(name: &str) -> Result<Target, String> {
    if name == LOCAL {
        return Ok(Target::Local);
    }
    let folder = environments::folder()?;
    let named = environments::read(&folder)?
        .into_iter()
        .find_map(|entry| match entry {
            Entry::Named(named) if named.name == name => Some(named),
            _ => None,
        })
        .ok_or("no environment of this name with a confirmed host key in environments.toml")?;
    Ok(Target::Remote {
        pin: Pin {
            file: environments::key_file(&folder, &named.name),
            name: named.name,
            learn: false,
        },
        address: named.address,
        // Only on a remote orchestrator: elsewhere, the keys of the account.
        key: Some(configuration::key_file(&folder)).filter(|key| key.exists()),
    })
}

impl Environments for Remote {
    fn knows(&self, environment: &str) -> bool {
        target(environment).is_ok()
    }

    fn call(&self, environment: &str, command: &str, args: Value) -> Result<Value, CallError> {
        let limit = if command == "workspace.up" {
            UP_LIMIT
        } else {
            LIMIT
        };
        let args = match args {
            Value::Object(args) => args,
            _ => Map::new(),
        };
        let request = Request {
            command: command.into(),
            actor: Actor::Orchestrator,
            args,
        }
        .to_json();
        let target = target(environment).map_err(CallError::Unreachable)?;
        let ended = transport::call(
            &target,
            Program::Env,
            Verb::Rpc,
            Some(&request),
            limit,
            |_| {},
        )
        .map_err(CallError::Unreachable)?;
        match ended.last.as_deref().and_then(Reply::parse_line) {
            Some(Reply::Success(data)) if ended.status == Some(0) => Ok(data),
            // 255 is SSH's own failure.
            Some(Reply::Failure(error)) if ended.status != Some(255) => {
                Err(CallError::Refused(error))
            }
            _ => Err(CallError::Unreachable(ended.no_result())),
        }
    }
}
