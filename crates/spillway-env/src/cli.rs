//! The command line: `spillway-env <group> <verb> [args]`, turned into the same [`Request`] as
//! an RPC call.

use std::ffi::OsString;

use serde_json::Map;
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::request::{Actor, Request};

use crate::local;

pub const HELP: &str = "\
spillway-env: CLI of one Spillway environment

Usage: spillway-env <group> <verb> [--json] [--actor <actor>]
       spillway-env version
       spillway-env rpc
       spillway-env gate orchestrator <project>...

Commands:
  environment info    name, roles, limits and use of this environment
  environment check   what works and what does not on this environment
  environment stats   CPU and memory in use, one sample
  environment request-limit --max-workspaces <n>|--max-runs <n>
                      change a limit (remote: request for the root service)
  environment request-update <version>
  environment request-roles <role,...>
  environment request-runner <name>|--none
                      remote: requests for the root service; local: applied at once
  install --version <x.y.z> [--roles <role,...>]
                      the binaries of this environment's roles, from the release, checksum
                      verified, and signature when /etc/spillway/release.pub is there: as
                      root on a remote environment, without root on a local one
  setup [--name <name>] [--operator <name>] [--port <port>] [--image <ref>]
        [--runner <name>]
                      local environment: settings, proxy and metrics, without root
  setup [--runner <name>] [--agent-user <name>]
                      remote environment, as root: missing roles and runner settings,
                      and the update service
  self-update [--agent-user <name>]
                      as root, run by that service: requests and verified releases
  environment history --from <time> --to <time> [--step <seconds>]
                      CPU and memory over a period, 2000 points at most
  metrics install     user service that collects that history (no root)
  metrics collect     what the service runs: one record per minute
  repo prepare <url> [--rotate]
                      deploy key of a repository, to add on the forge
  repo clone <url>    clone or fetch with that key, and test write access
  repo list           repositories of this environment
  repo check <project>
                      test what the forge accepts now
  repo remove <project> [--force]
                      delete the clone, its worktrees, key and SSH alias
  repo move <project> <group>|--root
                      move a project into a group, or back to the root
  trust list          repositories whose agents may run without isolation here
  trust add|remove <github.com/owner/repo>
                      change that list: under the operator account on a remote
                      environment, --actor operator on a local one
  group list          groups of projects and their shared context
  group set <name> --description <text> --context <url>|--no-context
                      create a group, or replace what it says
  group sync <name> --context <url>
                      clone or update its shared context, when it is that repository
  identity show <model>|--human
                      Git identity of a model or of the operator
  identity export <model>|--human
                      the same as a shell line: eval \"$(spillway-env identity export ...)\"
  identity status     whether the Git identity is configured
  identity setup --github-email <address> --gitlab-email <address>
                      configure Git to use it
  project review [<project>] [--workspace <slug>] [--pending] [--contents]
                      the project's up, down, test and rule commands and the files they
                      cover: what the operator account approves on a remote environment
  project approve <project> [--workspace <slug>] [--fingerprint <fingerprint>]
                      local environment, operator only (--actor operator): show these
                      commands and their fingerprint; with it, approve them
  project approve --from <file|-> [--fingerprint <fingerprint>]
                      remote environment, under the operator account: the same for a copy
                      made by `project review --contents --json`
  workspace list [--project <project>]
  workspace show <slug>
  workspace up <project> <branch> [--base <ref>]
                      worktree, the project's up command, route; prints the URL
  workspace down <slug> [--force]
  workspace stats <slug>
  workspace logs <slug> [--container <name>] [--tail <n>]
  worktree list [--project <project>]
  worktree remove <path> [--force]
  route list [--probe]
  route remove <host or URL>
  agent start <slug> --role <role> --provider <name> --model <model>
              --brief-file <path> --attempt <n> --timeout-seconds <n> [--top-level]
                      detached agent session in the worktree (operator, orchestrator)
  agent show <slug>   state, outcome and tokens of the session
  agent stop <slug>   end the session and its processes (operator, orchestrator)
  agent logs <slug> [--tail <n>]
  project definition <project> [--base <branch>] [--fetch]
  project run-settings <project> [--base <branch>]
                      the definition, agent overlays and rules of the base branch
  project refs <project>
                      branches and pull requests of the forge, read with the deploy key
  rule start <project> <rule> --base <branch> --commit <commit> --id <id>
                      run the command of a rule on the runner (operator, orchestrator)
  rule show <id> [--tail <n>]
  workspace tests-start <slug> --base <branch>
                      run the declared tests on the runner (operator, orchestrator)
  workspace tests-show <slug> [--tail <n>]
  workspace changes <slug> --base <ref>
                      head commit, clean or not, files changed since the base
  provider check [--test] [--provider <name>]
                      providers of agents configured here; --test runs their test
  provider show       commands, models and keys files of these providers, never a key
  provider set <name> --from <file|-> [--dry-run]
                      local environment, operator only (--actor operator): add or replace a
                      provider, described in JSON; --dry-run only prints what would be written
  provider set-key <name>
                      local environment, operator only: keep the key read on stdin
  provider remove <name>
                      local environment, operator only: with the key set-key kept
  journal export [--since YYYY-MM-DD]
                      events of the attempt journal (read-only)
  run list [--project <project>] [--limit <n>]
                      runs of this runner, the last to arrive first (50 by default)
  run output <id> [--tail <n>]
                      end of the output of a run (200 lines by default)
  version             version and supported contracts, one JSON line
  rpc                 read one JSON request on stdin, answer in JSON lines
  gate orchestrator <project>...
                      what sshd runs for the key of a remote orchestrator: only version and
                      the rpc commands an orchestrator needs, for these projects, as the
                      actor orchestrator

Options:
  --json              print the result as JSON (the same as rpc)
  --actor <actor>     who is calling: operator, orchestrator or provider/model@version
                      (default: $SPILLWAY_MODEL, else unknown)
  -h, --help          print this help
  -V, --version       print the version (shared by all Spillway binaries)

Exit status: 0 success, 1 failure, 2 invalid request or usage, 3 incompatible contract.
Results go to stdout, messages to stderr. Never run it as root,
except setup, install and self-update on a remote environment.
";

#[derive(Debug, PartialEq)]
pub enum Invocation {
    Help,
    /// `--version`: the line shared by all the binaries.
    Version,
    /// `version`: the frozen line of the contract.
    ContractVersion,
    Rpc,
    /// `gate orchestrator`: the forced command of an SSH key.
    Gate {
        projects: Vec<String>,
    },
    /// `setup`: the command line only, never a request.
    Setup(local::setup::Options),
    /// `install`: the command line only, never a request.
    Install(crate::install::Options),
    /// `metrics collect`, on the command line only.
    MetricsCollect,
    /// `metrics install`, on the command line only.
    MetricsInstall,
    /// `tests supervise <slug>`, run by `workspace.tests-start`.
    SuperviseTests {
        slug: String,
    },
    /// `rule supervise <id>`, run by `rule.start`.
    SuperviseRule {
        id: String,
    },
    /// `agent supervise <slug>`, run by `agent.start`: the command line only.
    Supervise {
        slug: String,
    },
    /// `self-update`, run by the root service: the command line only.
    SelfUpdate {
        agent_user: String,
    },
    /// `egress <list> [<socket>]`, run by a gateway: the command line only.
    Egress {
        list: String,
        socket: Option<String>,
    },
    /// `confined <socket> <argv...>`, the first process of a sandbox: the command line only.
    Confined {
        socket: String,
        argv: Vec<String>,
    },
    /// `forward <name>:<port>`, run by the front of an isolated workspace: the command line only.
    Forward {
        target: String,
    },
    Run(Request),
}

/// Whether results and failures are printed as JSON. Known even when the rest is wrong.
pub fn wants_json(args: &[OsString]) -> bool {
    args.first().is_some_and(|a| a == "rpc" || a == "gate") || args.iter().any(|a| a == "--json")
}

/// `model` is `$SPILLWAY_MODEL`.
pub fn parse(args: &[OsString], model: Option<&str>) -> Result<Invocation, ContractError> {
    // First: what follows is the command of an agent, whose options are its own.
    if args.first().is_some_and(|a| a == "confined") {
        let given: Option<Vec<&str>> = args[1..].iter().map(|a| a.to_str()).collect();
        let Some([socket, argv @ ..]) = given.as_deref() else {
            return Err(usage("confined takes <socket> <argv...>, in UTF-8".into()));
        };
        return Ok(Invocation::Confined {
            socket: (*socket).into(),
            argv: argv.iter().map(ToString::to_string).collect(),
        });
    }
    let mut words = Vec::new();
    let mut actor = None;
    let mut args = args.iter().map(|a| {
        a.to_str()
            .ok_or_else(|| ContractError::invalid("an argument is not valid UTF-8"))
    });
    while let Some(arg) = args.next() {
        match arg? {
            "-h" | "--help" => return Ok(Invocation::Help),
            // `install --version` names the release to install.
            "-V" | "--version" if words.first() != Some(&"install") => {
                return Ok(Invocation::Version)
            }
            "--json" => {}
            "--actor" => {
                let value = args
                    .next()
                    .ok_or_else(|| ContractError::invalid("--actor needs a value"))??;
                actor = Some(value.parse()?);
            }
            option if option.starts_with("--actor=") => {
                actor = Some(option["--actor=".len()..].parse()?);
            }
            // Words and the options of a command, sorted out below.
            word => words.push(word),
        }
    }
    if let ["setup", ref rest @ ..] = words[..] {
        return local::setup::Options::parse(rest)
            .map(Invocation::Setup)
            .map_err(usage);
    }
    if let ["install", ref rest @ ..] = words[..] {
        return crate::install::Options::parse(rest)
            .map(Invocation::Install)
            .map_err(usage);
    }
    if let ["self-update", ref rest @ ..] = words[..] {
        let agent_user = match rest {
            [] => local::setup::DEFAULT_AGENT_USER,
            ["--agent-user", name] => name,
            _ => return Err(usage("self-update takes --agent-user <name>".into())),
        };
        return Ok(Invocation::SelfUpdate {
            agent_user: agent_user.into(),
        });
    }
    if let ["egress", list, ref socket @ ..] = words[..] {
        if socket.len() < 2 {
            return Ok(Invocation::Egress {
                list: list.into(),
                socket: socket.first().map(ToString::to_string),
            });
        }
    }
    if let ["forward", target] = words[..] {
        return Ok(Invocation::Forward {
            target: target.into(),
        });
    }
    if let ["agent", "supervise", slug] = words[..] {
        return Ok(Invocation::Supervise { slug: slug.into() });
    }
    if let ["rule", "supervise", id] = words[..] {
        return Ok(Invocation::SuperviseRule { id: id.into() });
    }
    if let ["tests", "supervise", slug] = words[..] {
        return Ok(Invocation::SuperviseTests { slug: slug.into() });
    }
    // These groups and command sort their own options out.
    let own_options = matches!(
        words.first(),
        Some(
            &("repo"
                | "trust"
                | "group"
                | "identity"
                | "project"
                | "workspace"
                | "worktree"
                | "route"
                | "agent"
                | "provider"
                | "rule"
                | "run")
        )
    ) || words
        .get(..2)
        .is_some_and(|w| w[0] == "environment" && w[1].starts_with("request-"))
        || words.starts_with(&["environment", "history"])
        || words.starts_with(&["journal", "export"]);
    if !own_options {
        if let Some(option) = words.iter().find(|w| w.starts_with('-')) {
            return Err(usage(format!("unknown option {option:?}")));
        }
    }
    match words[..] {
        [] | ["help"] => Ok(Invocation::Help),
        ["version"] => Ok(Invocation::ContractVersion),
        ["rpc"] if actor.is_some() => Err(ContractError::invalid(
            "the actor of an rpc call is in the request",
        )),
        ["rpc"] => Ok(Invocation::Rpc),
        ["gate", "orchestrator", ref projects @ ..] if actor.is_none() && !projects.is_empty() => {
            Ok(Invocation::Gate {
                projects: projects.iter().map(|p| p.to_string()).collect(),
            })
        }
        ["gate", ..] => Err(usage("expected 'gate orchestrator <project>...'".into())),
        ["metrics", "collect"] => Ok(Invocation::MetricsCollect),
        ["metrics", "install"] => Ok(Invocation::MetricsInstall),
        ["version" | "rpc", extra, ..] => Err(usage(format!("unexpected argument {extra:?}"))),
        [word] => Err(ContractError::new(
            ErrorCode::UnknownCommand,
            format!("unknown command {word:?}, or its verb is missing (see spillway-env --help)"),
        )),
        [group, verb, ref rest @ ..] => {
            let mut request = Request {
                command: format!("{group}.{verb}"),
                actor: actor.unwrap_or_else(|| declared_actor(model)),
                args: Map::new(),
            };
            let flags = matches!(group, "repo" | "group" | "identity" | "trust")
                || request.command.starts_with("environment.request-");
            if flags && crate::command::is_known(&request.command) {
                request.args = crate::command_line::args(&request.command, rest).map_err(usage)?;
                return Ok(Invocation::Run(request));
            }
            if request.command == "environment.history" {
                request.args = crate::metrics::history::from_cli(rest).map_err(usage)?;
                return Ok(Invocation::Run(request));
            }
            if request.command == "journal.export" {
                request.args = crate::journal::from_cli(rest).map_err(usage)?;
                return Ok(Invocation::Run(request));
            }
            if matches!(request.command.as_str(), "run.list" | "run.output") {
                request.args = crate::runs::from_cli(&request.command, rest).map_err(usage)?;
                return Ok(Invocation::Run(request));
            }
            if group == "provider" && crate::command::is_known(&request.command) && verb != "check"
            {
                request.args = crate::providers::from_cli(verb, rest).map_err(usage)?;
                return Ok(Invocation::Run(request));
            }
            if crate::workspaces::handles(&request.command) {
                request.args = crate::workspaces::args::from_cli(&request.command, rest)?;
                return Ok(Invocation::Run(request));
            }
            // The other commands take no argument yet; an unknown command says so itself.
            match rest.first() {
                Some(extra) if crate::command::is_known(&request.command) => {
                    Err(usage(format!("unexpected argument {extra:?}")))
                }
                _ => Ok(Invocation::Run(request)),
            }
        }
    }
}

/// Who calls a command that is not a [`Request`]: as for one, on an already parsed line.
pub fn actor(args: &[OsString], model: Option<&str>) -> Actor {
    let mut args = args.iter().filter_map(|a| a.to_str());
    let mut actor = None;
    while let Some(arg) = args.next() {
        let value = match arg.strip_prefix("--actor") {
            Some("") => args.next(),
            Some(attached) => attached.strip_prefix('='),
            None => continue,
        };
        actor = value.and_then(|v| v.parse().ok());
    }
    actor.unwrap_or_else(|| declared_actor(model))
}

/// `$SPILLWAY_MODEL`, set by the Git identity: a model id, or `human` for the operator. A wrong
/// value declares nothing.
fn declared_actor(model: Option<&str>) -> Actor {
    match model {
        Some("human") => Actor::Operator,
        Some(model) => model.parse().unwrap_or_default(),
        None => Actor::Unknown,
    }
}

fn usage(message: String) -> ContractError {
    ContractError::invalid(format!("{message} (see spillway-env --help)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<OsString> {
        line.split_whitespace().map(OsString::from).collect()
    }

    fn run(line: &str, model: Option<&str>) -> Request {
        match parse(&args(line), model) {
            Ok(Invocation::Run(request)) => request,
            other => panic!("{line}: {other:?}"),
        }
    }

    #[test]
    fn group_and_verb_make_the_command() {
        let r = run("environment info --json", None);
        assert_eq!(
            (r.command.as_str(), r.actor),
            ("environment.info", Actor::Unknown)
        );
        assert!(wants_json(&args("environment info --json")));
        assert!(!wants_json(&args("environment info")));
        assert!(wants_json(&args("rpc")));
    }

    #[test]
    fn the_actor_is_the_option_then_the_model_then_unknown() {
        let id = "mistral/devstral-2@25.12";
        let model = Some(id);
        let info = "environment info";
        assert_eq!(run(info, model).actor.to_string(), id);
        assert_eq!(run(info, Some("human")).actor, Actor::Operator);
        assert_eq!(run(info, Some("$(id)")).actor, Actor::Unknown);
        for line in [
            "--actor operator environment info",
            "environment info --actor=operator",
        ] {
            assert_eq!(run(line, model).actor, Actor::Operator);
        }
    }

    #[test]
    fn special_words() {
        for (line, expected) in [
            ("", Invocation::Help),
            ("help", Invocation::Help),
            ("environment --help", Invocation::Help),
            ("-V", Invocation::Version),
            ("version", Invocation::ContractVersion),
            ("version --json", Invocation::ContractVersion),
            ("rpc", Invocation::Rpc),
            (
                "gate orchestrator demo shop/api",
                Invocation::Gate {
                    projects: vec!["demo".into(), "shop/api".into()],
                },
            ),
        ] {
            assert_eq!(parse(&args(line), None), Ok(expected), "{line}");
        }
    }

    #[test]
    fn wrong_usage_has_the_code_of_its_cause() {
        for (line, code) in [
            ("environment", ErrorCode::UnknownCommand),
            ("up", ErrorCode::UnknownCommand),
            ("environment info extra", ErrorCode::InvalidRequest),
            ("environment info --force", ErrorCode::InvalidRequest),
            ("environment info --actor", ErrorCode::InvalidRequest),
            ("environment info --actor root", ErrorCode::InvalidRequest),
            ("rpc extra", ErrorCode::InvalidRequest),
            ("rpc --actor operator", ErrorCode::InvalidRequest),
            ("version extra", ErrorCode::InvalidRequest),
        ] {
            assert_eq!(parse(&args(line), None).unwrap_err().code, code, "{line}");
        }
    }
}
