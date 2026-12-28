//! How the commands reach the environments. [`SshFleet`] is the client's own list and transport;
//! the tests use a made-up one.

use std::process::Command;

use serde_json::{Map, Value};
use spillway::client::{Environment, Problem};
use spillway::environments::{self, Entry, LOCAL};
use spillway::operator::{self, Key, Refused, Unlock};
use spillway::programs;
use spillway::transport::Program;
use spillway::versions;
use spillway_common::envelope::VersionInfo;
use spillway_common::request::Actor;

/// One environment of the workstation's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// `None`: listed by address only, without a confirmed host key: never contacted.
    pub name: Option<String>,
    /// `None` for the local environment.
    pub address: Option<String>,
    /// The confirmed host key of a remote environment, as kept in the list.
    pub fingerprint: Option<String>,
}

pub trait Fleet: Send + Sync {
    /// The local environment first.
    fn members(&self) -> Result<Vec<Member>, String>;

    /// `version` of a program of an environment; fails when no contract is shared.
    fn version(&self, environment: &str, program: Program) -> Result<VersionInfo, Problem>;

    /// One command, as the operator.
    fn call(
        &self,
        environment: &str,
        program: Program,
        command: &str,
        args: Map<String, Value>,
    ) -> Result<Value, Problem>;

    /// The newest stable release published, asked without any account. `None`: none is.
    fn latest_release(&self) -> Result<Option<String>, String>;
    /// One command under the operator account of a remote environment: what only the operator
    /// decides.
    fn operator_call(
        &self,
        environment: &str,
        key: &Key,
        unlock: &Unlock,
        program: Program,
        command: &str,
        args: Map<String, Value>,
    ) -> Result<Value, Refused>;

    /// A web address, already checked, in the browser of the workstation.
    fn open_url(&self, url: &str) -> Result<(), String>;

    /// The orchestrator of the workstation, that ends once its standard input is closed.
    fn orchestrator(&self) -> Result<Command, String>;
}

/// Directly for the local environment, over SSH with its confirmed host key for the others.
pub struct SshFleet;

impl SshFleet {
    fn entries() -> Result<Vec<Entry>, String> {
        environments::folder().and_then(|folder| environments::read(&folder))
    }

    /// Read at each call: the list may change while the application runs.
    fn find(name: &str) -> Result<Environment, Problem> {
        environments::folder()
            .and_then(|folder| Environment::listed(&folder, name))
            .map_err(|e| Problem::Unreachable(e.into()))?
            .ok_or_else(|| Problem::Unreachable("it is not in the list any more".into()))
    }
}

impl Fleet for SshFleet {
    fn members(&self) -> Result<Vec<Member>, String> {
        let local = Member {
            name: Some(LOCAL.into()),
            address: None,
            fingerprint: None,
        };
        let listed = Self::entries()?.into_iter().map(|entry| match entry {
            Entry::Named(n) => Member {
                name: Some(n.name),
                address: Some(n.address),
                fingerprint: Some(n.fingerprint),
            },
            Entry::Destination(address) => Member {
                name: None,
                address: Some(address),
                fingerprint: None,
            },
        });
        Ok(std::iter::once(local).chain(listed).collect())
    }

    fn version(&self, environment: &str, program: Program) -> Result<VersionInfo, Problem> {
        let environment = Self::find(environment)?;
        match program {
            Program::Env => environment.version(),
            Program::Orchestrator => environment.orchestrator_version(),
        }
    }

    fn call(
        &self,
        environment: &str,
        program: Program,
        command: &str,
        args: Map<String, Value>,
    ) -> Result<Value, Problem> {
        let environment = Self::find(environment)?;
        let actor = Actor::Operator;
        match program {
            Program::Orchestrator => environment.orchestrator(command, args, &actor),
            // These run a project's hook, clone a repository, ask every route or download a binary:
            // they may take long.
            Program::Env
                if matches!(
                    command,
                    // A local update downloads the binaries: it must not be cut short.
                    "workspace.up"
                        | "workspace.down"
                        | "agent.stop"
                        | "group.sync"
                        | "environment.request-update"
                        | "environment.request-roles"
                ) || (command == "route.list" && args.contains_key("probe")) =>
            {
                environment.long(command, args, &actor, |_| {})
            }
            Program::Env => environment.read(command, args, &actor),
        }
    }

    fn latest_release(&self) -> Result<Option<String>, String> {
        Ok(versions::latest()?.map(|v| v.to_string()))
    }

    fn operator_call(
        &self,
        environment: &str,
        key: &Key,
        unlock: &Unlock,
        program: Program,
        command: &str,
        args: Map<String, Value>,
    ) -> Result<Value, Refused> {
        let entries =
            Self::entries().map_err(|e| Refused::Problem(Problem::Unreachable(e.into())))?;
        let named = entries.into_iter().find_map(|entry| match entry {
            Entry::Named(named) if named.name == environment => Some(named),
            _ => None,
        });
        let named = named.ok_or_else(|| {
            Refused::Problem(Problem::Unreachable(
                "it is not in the list any more".into(),
            ))
        })?;
        operator::call(&named, key, unlock, program, command, args)
    }

    fn open_url(&self, url: &str) -> Result<(), String> {
        crate::open::in_browser(url)
    }

    fn orchestrator(&self) -> Result<Command, String> {
        let name = Program::Orchestrator.name();
        let path = programs::find(name).map_err(|trouble| trouble.of(name).message)?;
        // It looks for `spillway-env` in the `PATH`, which a desktop may not have set: both are
        // found as the application finds them.
        let env = programs::find(Program::Env.name())
            .map_err(|trouble| trouble.of(Program::Env.name()).message)?;
        let own = [&env, &path].map(|p| p.parent().map(Into::into).unwrap_or_default());
        let known = std::env::var_os("PATH").unwrap_or_default();
        let search = own.into_iter().chain(std::env::split_paths(&known));
        let search = std::env::join_paths(search).map_err(|e| e.to_string())?;
        let mut command = Command::new(path);
        programs::quiet(&mut command);
        command.args(["serve", "--attached"]).env("PATH", search);
        Ok(command)
    }
}
