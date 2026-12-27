//! `spillway-env gate orchestrator`: the forced command of the SSH key of a remote orchestrator.
//! Whatever that key asks for, it gets `version`, or an `rpc` limited to what the scheduler
//! needs, for the projects named in the forced command, as the actor `orchestrator`. So a stolen
//! key can neither open a shell, act as the operator, change this environment, nor ask anything
//! about its other projects.

use std::ffi::OsStr;

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::request::{Actor, Request, ORCHESTRATOR_COMMANDS};

use crate::cli::Invocation;
use crate::command::{self, Answer};
use crate::machine::Machine;
use crate::settings::Settings;
use crate::workspaces::{Covered, Events};

/// Where `sshd` puts the command line the client asked for.
pub const ASKED: &str = "SSH_ORIGINAL_COMMAND";

fn refused(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::NotPermitted, message)
}

/// The asked command line is compared, never run.
pub fn asked(line: Option<&OsStr>) -> Result<Invocation, ContractError> {
    match line.and_then(OsStr::to_str) {
        Some("spillway-env version") => Ok(Invocation::ContractVersion),
        Some("spillway-env rpc") => Ok(Invocation::Rpc),
        _ => Err(refused(
            "this key only runs 'spillway-env version' and 'spillway-env rpc'",
        )),
    }
}

fn check(request: &Request) -> Result<(), ContractError> {
    if request.actor != Actor::Orchestrator {
        return Err(refused("this key only acts as the orchestrator"));
    }
    if !ORCHESTRATOR_COMMANDS.contains(&request.command.as_str()) {
        return Err(refused("this key may not run this command"));
    }
    Ok(())
}

/// Run a request of the key, whose line names `projects`.
pub fn run(
    machine: &Machine,
    request: &Request,
    events: &Events,
    projects: &[String],
) -> Result<Answer, ContractError> {
    check(request)?;
    let covered = Covered::check(machine, Settings::load(machine), projects, request)?;
    let answer = crate::block_on(command::run(machine, request, events))??;
    Ok(Answer::Other {
        json: covered.only(answer.to_json()),
        text: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_exact_command_lines_pass() {
        let ask = |line: &str| asked(Some(OsStr::new(line)));
        assert_eq!(ask("spillway-env version"), Ok(Invocation::ContractVersion));
        assert_eq!(ask("spillway-env rpc"), Ok(Invocation::Rpc));
        for line in [
            "",
            "bash",
            "spillway-env",
            "spillway-env rpc ",
            "spillway-env rpc; id",
            "spillway-env rpc\nid",
            "/tmp/spillway-env rpc",
            "spillway-env gate orchestrator",
            "spillway-env project approve demo --actor operator",
        ] {
            assert_eq!(
                ask(line).unwrap_err().code,
                ErrorCode::NotPermitted,
                "{line:?}"
            );
        }
        // A shell was asked for.
        assert!(asked(None).is_err());
    }

    #[test]
    fn a_request_is_one_the_orchestrator_makes_under_its_own_name() {
        let request = |command: &str, actor| Request {
            command: command.into(),
            actor,
            args: Default::default(),
        };
        for command in ORCHESTRATOR_COMMANDS {
            assert!(crate::command::is_known(command), "{command}");
            assert!(
                check(&request(command, Actor::Orchestrator)).is_ok(),
                "{command}"
            );
        }
        for actor in [
            Actor::Operator,
            Actor::Unknown,
            Actor::Model("a/b@1".into()),
        ] {
            assert!(check(&request("workspace.list", actor)).is_err());
        }
        for command in [
            "project.approve",
            "environment.request-roles",
            "repo.remove",
            "trust.add",
            "identity.setup",
            "worktree.remove",
            "run.output",
        ] {
            assert!(
                check(&request(command, Actor::Orchestrator)).is_err(),
                "{command}"
            );
        }
    }
}
