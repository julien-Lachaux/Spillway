//! What the client knows of one environment: its version, checked before any action, its
//! answers, and the last state read, kept on the workstation for when it cannot be reached.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use spillway_common::envelope::{ContractError, Event, Reply, VersionInfo, CONTRACT};
use spillway_common::environment::EnvironmentInfo;
use spillway_common::request::{Actor, Request};
use spillway_common::workspace::Workspace;
use spillway_routing::plain;

use crate::environments::{self, Named};
use crate::programs;
use crate::transport::{self, Ended, Pin, Program, Target, Verb};

pub const VERSION_LIMIT: Duration = Duration::from_secs(30);
pub const READ_LIMIT: Duration = Duration::from_secs(60);
/// `workspace up` and `down`, over SSH. The environment goes on if the client stops waiting.
const LONG_LIMIT: Duration = Duration::from_secs(60 * 60);
/// A local call is never cut short: killing it would stop the command itself.
const LOCAL_LONG_LIMIT: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_CACHE_BYTES: u64 = 16 * 1024 * 1024;

/// An environment the client can act on.
#[derive(Debug, Clone)]
pub struct Environment {
    pub name: String,
    /// `None`: the local one.
    pub remote: Option<Named>,
}

/// The code of an environment that gave no answer, without a more precise cause.
pub const UNREACHABLE: &str = "unreachable";
/// The code of this workstation without its own `spillway-env`.
pub const NOT_INSTALLED: &str = "not_installed";

/// Why no answer came back.
#[derive(Debug)]
pub struct Silence {
    /// What the operator can act on: a code of `specs/spec-ui-data.md`.
    pub code: &'static str,
    pub why: String,
}

impl<T: Into<String>> From<T> for Silence {
    fn from(why: T) -> Self {
        let why = why.into();
        // Said of a local call only: nothing is searched on another machine.
        let code = if programs::is_missing(&why, Program::Env.name()) {
            NOT_INSTALLED
        } else {
            UNREACHABLE
        };
        Self { code, why }
    }
}

impl Silence {
    fn of(ended: &Ended, program: Program) -> Self {
        Self {
            code: cause(ended, program).0,
            why: ended.no_result(),
        }
    }
}

/// Why a call has no result, as a code and in words: a machine that answered is not an
/// unreachable one.
pub(crate) fn cause(ended: &Ended, program: Program) -> (&'static str, &'static str) {
    let said = |text: &str| ended.errors.contains(text);
    match ended.status {
        // The status of ssh itself.
        Some(255) if said("Permission denied (") || said("Too many authentication failures") => (
            "ssh_key_refused",
            "the machine answered and refused the SSH key",
        ),
        Some(255) if said("Host key verification failed") => (
            "host_key_changed",
            "the machine answered with another host key than the confirmed one",
        ),
        Some(255) if said("Could not resolve hostname") => {
            ("server_unknown", "no machine has this name")
        }
        Some(255) | None => (UNREACHABLE, "unreachable"),
        _ if program != Program::Env => (UNREACHABLE, "unreachable"),
        // The status of a shell that does not find the program.
        Some(127) => (
            "spillway_env_missing",
            "the machine answered, without a spillway-env for this account",
        ),
        _ if said("unknown command: version") => (
            "legacy_spillway_env",
            "the machine answered with the spillway-env from before the binaries",
        ),
        _ => (
            "unexpected_answer",
            "the machine answered something else than its version",
        ),
    }
}

#[derive(Debug)]
pub enum Problem {
    Unreachable(Silence),
    /// The contract ranges do not meet: every action is blocked.
    Incompatible(String),
    Refused(ContractError),
}

impl Problem {
    pub fn exit_status(&self) -> u8 {
        match self {
            Self::Unreachable(_) => 4,
            Self::Incompatible(_) => 3,
            Self::Refused(error) => error.code.exit_status(),
        }
    }

    pub fn text(&self) -> String {
        match self {
            Self::Unreachable(silence) => format!("unreachable: {}", silence.why),
            Self::Incompatible(why) => why.clone(),
            Self::Refused(error) => format!("{} ({})", plain(&error.message), error.code),
        }
    }
}

impl Environment {
    pub fn local() -> Self {
        Self {
            name: environments::LOCAL.into(),
            remote: None,
        }
    }

    /// The local environment, or the one of the list of `folder` under this name.
    pub fn listed(folder: &std::path::Path, name: &str) -> Result<Option<Self>, String> {
        if name == environments::LOCAL {
            return Ok(Some(Self::local()));
        }
        let entries = environments::read(folder)?;
        Ok(entries.into_iter().find_map(|entry| match entry {
            environments::Entry::Named(n) if n.name == name => Some(Self {
                name: n.name.clone(),
                remote: Some(n),
            }),
            _ => None,
        }))
    }

    fn target(&self) -> Result<Target, Problem> {
        let Some(named) = &self.remote else {
            return Ok(Target::Local);
        };
        let folder = environments::folder().map_err(|e| Problem::Unreachable(e.into()))?;
        Ok(Target::Remote {
            address: named.address.clone(),
            pin: Pin {
                name: named.name.clone(),
                file: environments::key_file(&folder, &named.name),
                learn: false,
            },
            key: None,
        })
    }

    /// `spillway-env version`, refused if its contracts do not include this client's.
    pub fn version(&self) -> Result<VersionInfo, Problem> {
        let version = version_of(&self.target()?)?;
        compatible(&version)?;
        Ok(version)
    }

    /// `spillway-orchestrator version` of this environment, refused like [`Environment::version`].
    pub fn orchestrator_version(&self) -> Result<VersionInfo, Problem> {
        let version = program_version(&self.target()?, Program::Orchestrator)?;
        compatible(&version)?;
        Ok(version)
    }

    /// What `program` answers there, whatever contracts it speaks: to show it, not to act.
    pub fn installed(&self, program: Program) -> Result<VersionInfo, Problem> {
        program_version(&self.target()?, program)
    }

    /// One command of the orchestrator of this environment.
    pub fn orchestrator(
        &self,
        command: &str,
        args: Map<String, Value>,
        actor: &Actor,
    ) -> Result<Value, Problem> {
        self.send(
            Program::Orchestrator,
            command,
            args,
            actor,
            READ_LIMIT,
            |_| {},
        )
    }

    /// One request. `progress` gets the events of a long command.
    fn send(
        &self,
        program: Program,
        command: &str,
        args: Map<String, Value>,
        actor: &Actor,
        limit: Duration,
        mut progress: impl FnMut(Event),
    ) -> Result<Value, Problem> {
        let request = Request {
            command: command.into(),
            actor: actor.clone(),
            args,
        }
        .to_json();
        let ended = transport::call(
            &self.target()?,
            program,
            Verb::Rpc,
            Some(&request),
            limit,
            |line| {
                if let Ok(event) = serde_json::from_str::<Event>(line) {
                    progress(event);
                }
            },
        )
        .map_err(|e| Problem::Unreachable(e.into()))?;
        reply(&ended, program)
    }

    pub fn read(
        &self,
        command: &str,
        args: Map<String, Value>,
        actor: &Actor,
    ) -> Result<Value, Problem> {
        self.send(Program::Env, command, args, actor, READ_LIMIT, |_| {})
    }

    pub fn long(
        &self,
        command: &str,
        args: Map<String, Value>,
        actor: &Actor,
        progress: impl FnMut(Event),
    ) -> Result<Value, Problem> {
        let limit = if self.remote.is_some() {
            LONG_LIMIT
        } else {
            LOCAL_LONG_LIMIT
        };
        self.send(Program::Env, command, args, actor, limit, progress)
    }

    pub fn info(&self, actor: &Actor) -> Result<EnvironmentInfo, Problem> {
        typed(self.read("environment.info", Map::new(), actor)?)
    }

    pub fn workspaces(&self, actor: &Actor) -> Result<Vec<Workspace>, Problem> {
        let mut data = self.read("workspace.list", Map::new(), actor)?;
        // `get_mut`, not an index: indexing anything but an object for writing panics.
        typed(
            data.get_mut("workspaces")
                .map(Value::take)
                .unwrap_or_default(),
        )
    }
}

/// The result of a call that ended.
pub(crate) fn reply(ended: &Ended, program: Program) -> Result<Value, Problem> {
    match ended.last.as_deref().and_then(Reply::parse_line) {
        // 255 is SSH's own failure: what came before cannot be trusted to be complete.
        Some(Reply::Success(data)) if ended.status == Some(0) => Ok(data),
        Some(Reply::Failure(error)) if ended.status != Some(255) => Err(Problem::Refused(error)),
        _ => Err(Problem::Unreachable(Silence::of(ended, program))),
    }
}

/// An answer is validated before it is shown or kept.
pub fn typed<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, Problem> {
    serde_json::from_value(value).map_err(|_| {
        Problem::Unreachable(Silence {
            code: "unexpected_answer",
            why: "its answer does not follow the contract".into(),
        })
    })
}

pub fn version_of(target: &Target) -> Result<VersionInfo, Problem> {
    program_version(target, Program::Env)
}

fn program_version(target: &Target, program: Program) -> Result<VersionInfo, Problem> {
    let ended = transport::call(target, program, Verb::Version, None, VERSION_LIMIT, |_| {})
        .map_err(|e| Problem::Unreachable(e.into()))?;
    version_in(&ended, program).ok_or_else(|| Problem::Unreachable(Silence::of(&ended, program)))
}

/// The version `program` gave, unless what answered is not that program.
pub(crate) fn version_in(ended: &Ended, program: Program) -> Option<VersionInfo> {
    ended
        .last
        .as_deref()
        .filter(|_| ended.status == Some(0))
        .and_then(|line| serde_json::from_str::<VersionInfo>(line).ok())
        .filter(|v| v.name == program.name())
}

/// By contract range only: a different version alone blocks nothing.
pub fn compatible(version: &VersionInfo) -> Result<(), Problem> {
    if version.supports(CONTRACT) {
        return Ok(());
    }
    let side = if version.contract_max < CONTRACT {
        "update Spillway on the environment"
    } else {
        "update the spillway client"
    };
    Err(Problem::Incompatible(format!(
        "incompatible: it speaks contracts {} to {}, this client {CONTRACT}; {side}",
        version.contract_min, version.contract_max
    )))
}

/// The last data read from one environment.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    /// UTC, RFC 3339.
    pub last_contact: Option<String>,
    pub version: Option<String>,
    pub info: Option<EnvironmentInfo>,
    pub workspaces: Option<Vec<Workspace>>,
}

fn cache_file(name: &str) -> Option<PathBuf> {
    let absolute = |var: &str| {
        std::env::var_os(var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base =
        absolute("XDG_STATE_HOME").or_else(|| absolute("HOME").map(|h| h.join(".local/state")))?;
    Some(base.join("spillway/client").join(format!("{name}.json")))
}

pub fn cached(name: &str) -> State {
    cache_file(name)
        .filter(|path| {
            std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_CACHE_BYTES)
        })
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn forget(name: &str) {
    if let Some(path) = cache_file(name) {
        let _ = std::fs::remove_file(path);
    }
}

fn keep(name: &str, state: &State) {
    let written = cache_file(name)
        .ok_or_else(|| "no state folder".to_string())
        .and_then(|path| {
            let text = serde_json::to_string(state).map_err(|e| e.to_string())?;
            environments::write_private(&path, &text)
        });
    if let Err(why) = written {
        eprintln!("spillway: warning: the state of '{name}' is not kept: {why}");
    }
}

/// Read an environment now. What cannot be read keeps its last known value.
pub fn refresh(environment: &Environment, actor: &Actor) -> (State, Option<Problem>) {
    let mut state = cached(&environment.name);
    let version = match environment.version() {
        Ok(version) => version,
        Err(problem) => return (state, Some(problem)),
    };
    state.version = Some(version.version);
    let mut problem = None;
    let mut answered = false;
    match environment.info(actor) {
        Ok(info) => (state.info, answered) = (Some(info), true),
        Err(why) => problem = Some(why),
    }
    match environment.workspaces(actor) {
        Ok(list) => (state.workspaces, answered) = (Some(list), true),
        Err(why) => problem = Some(why),
    }
    if answered {
        state.last_contact = Some(now());
        keep(&environment.name, &state);
    }
    (state, problem)
}

fn now() -> String {
    jiff::Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_that_answered_is_told_from_an_unreachable_one() {
        for (status, errors, code) in [
            (
                Some(255),
                "agent@dev-1: Permission denied (publickey).",
                "ssh_key_refused",
            ),
            (
                Some(255),
                "Received disconnect from 192.0.2.1 port 22:2: Too many authentication failures\n\
                 Disconnected from 192.0.2.1 port 22",
                "ssh_key_refused",
            ),
            (
                Some(255),
                "ssh: Could not resolve hostname dev-1: Name or service not known",
                "server_unknown",
            ),
            (
                Some(255),
                "ssh: connect to host dev-1 port 22: Connection refused",
                "unreachable",
            ),
            (
                Some(255),
                "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\n\
                 Host key verification failed.",
                "host_key_changed",
            ),
            (None, "", "unreachable"),
            (
                Some(127),
                "bash: line 1: spillway-env: command not found",
                "spillway_env_missing",
            ),
            (
                Some(1),
                "[spillway-env] ERROR: unknown command: version (up, down, ls, stats)",
                "legacy_spillway_env",
            ),
            (Some(0), "", "unexpected_answer"),
            (
                Some(1),
                "Permission denied (os error 13)",
                "unexpected_answer",
            ),
        ] {
            let ended = Ended {
                status,
                last: None,
                said: String::new(),
                errors: errors.into(),
            };
            assert_eq!(cause(&ended, Program::Env).0, code, "{status:?} {errors}");
        }
        // Another program that is missing there says nothing of `spillway-env`.
        let ended = Ended {
            status: Some(127),
            last: None,
            said: String::new(),
            errors: String::new(),
        };
        assert_eq!(cause(&ended, Program::Orchestrator).0, UNREACHABLE);
    }
}
