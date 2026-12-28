//! `spillway-env`: the CLI of one environment, installed on every environment
//! (workstation or remote server). `spillway` drives it over SSH. It owns the
//! workspaces of the projects hosted on its machine (one branch = one workspace:
//! worktree + running app + URL) and reports its role and limits.
//!
//! This Rust binary replaces the Bash `spillway-env` (scripts/vps-dev-setup/) under
//! the same name. How to call it: `docs/en/spillway-env.md`.

mod calls;
mod cli;
mod command;
mod command_line;
#[cfg(unix)]
mod confined;
mod connections;
mod egress;
mod engine;
mod environment;
mod forward;
mod gate;
mod identity;
mod install;
mod journal;
mod lifeline;
mod linux;
mod local;
mod machine;
mod metrics;
mod process;
mod projects;
mod providers;
mod repo;
mod requests;
mod runs;
mod sandbox;
mod settings;
mod trust;
mod update;
mod workspaces;

use std::ffi::OsString;
use std::io::{IsTerminal, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

use serde_json::{json, Map};
use spillway_common::envelope::{ContractError, ErrorCode, Reply, VersionInfo};
use spillway_common::request::{Request, MAX_LONG_REQUEST_BYTES};
use spillway_engine::clean_text;

use cli::Invocation;
use command::Answer;
use machine::Machine;
use workspaces::Events;

const MAX_LOG_CHARS: usize = 2000;

/// What goes to stdout when the command succeeds.
enum Output {
    Text(String),
    Answer(Answer),
    /// Nothing to print: the exit status of what ran.
    Status(u8),
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let json = cli::wants_json(&args);
    // A bug is reported like any other failure: callers count on the last line and on the exit
    // status. The panic message itself goes to stderr.
    let result = catch_unwind(AssertUnwindSafe(|| execute(&args)))
        .unwrap_or_else(|_| Err(ContractError::new(ErrorCode::Internal, "internal error")));
    let (text, status) = match result {
        Ok(Output::Text(text)) => (text, 0),
        Ok(Output::Status(status)) => (String::new(), status),
        Ok(Output::Answer(answer)) if json => {
            (Reply::Success(answer.to_json()).to_line() + "\n", 0)
        }
        Ok(Output::Answer(answer)) => (answer.to_text(), 0),
        Err(error) => {
            let status = error.code.exit_status();
            if json {
                (Reply::Failure(error).to_line() + "\n", status)
            } else {
                log(&format!("error: {error}"));
                (String::new(), status)
            }
        }
    };
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => ExitCode::from(status),
        // The caller did not get the result: not a success.
        Err(_) => ExitCode::from(status.max(1)),
    }
}

fn execute(args: &[OsString]) -> Result<Output, ContractError> {
    let wants_json = cli::wants_json(args);
    let model = std::env::var("SPILLWAY_MODEL").ok();
    let mut invocation = cli::parse(args, model.as_deref())?;
    // The projects of the key, when `sshd` runs this for one.
    let mut gated = None;
    if let Invocation::Gate { projects } = invocation {
        invocation = gate::asked(std::env::var_os(gate::ASKED).as_deref())?;
        gated = Some(projects);
    }
    // These read nothing on the machine and answer anywhere, also for root: the update service
    // checks a new binary with `version`.
    match invocation {
        Invocation::Help => return Ok(Output::Text(cli::HELP.into())),
        Invocation::Version => {
            let line = format!(
                "{} {}\n",
                env!("CARGO_PKG_NAME"),
                spillway_common::version()
            );
            return Ok(Output::Text(line));
        }
        Invocation::ContractVersion => {
            return Ok(Output::Text(
                Answer::Version(VersionInfo::current()).to_text(),
            ));
        }
        // In a gateway container: there is no machine to look at.
        Invocation::Egress { list, socket } => {
            return egress::run(&list, socket.as_deref()).map(|()| Output::Text(String::new()));
        }
        Invocation::Forward { target } => {
            return forward::run(&target).map(|()| Output::Text(String::new()));
        }
        #[cfg(unix)]
        Invocation::Confined { socket, argv } => {
            return confined::run(&socket, &argv).map(Output::Status);
        }
        #[cfg(not(unix))]
        Invocation::Confined { .. } => {
            return Err(ContractError::invalid("there is no sandbox on this system"));
        }
        Invocation::Rpc
        | Invocation::Gate { .. }
        | Invocation::Setup(_)
        | Invocation::Install(_)
        | Invocation::Run(_)
        | Invocation::Supervise { .. }
        | Invocation::SuperviseTests { .. }
        | Invocation::SuperviseRule { .. }
        | Invocation::MetricsCollect
        | Invocation::MetricsInstall
        | Invocation::SelfUpdate { .. } => {}
    }
    let mut machine = Machine::current();
    let actor = cli::actor(args, model.as_deref());
    // `setup` and `install` write files of root on a remote environment: they sort that out.
    // `self-update` is the service of root.
    let as_root = matches!(
        invocation,
        Invocation::Setup(_) | Invocation::Install(_) | Invocation::SelfUpdate { .. }
    );
    if machine.is_root() && !as_root {
        let refusal = ContractError::new(
            ErrorCode::NotPermitted,
            "spillway-env does not run as root: use the agent account",
        );
        // What `rpc` would have asked is not read.
        let pending = match &invocation {
            Invocation::Run(request) => calls::begin(&machine, request),
            Invocation::MetricsInstall => {
                calls::begin_local(&machine, "metrics.install", actor, Map::new())
            }
            _ => None,
        };
        if let Some(pending) = pending {
            pending.finish(Err(&refusal));
        }
        return Err(refusal);
    }
    let request = match invocation {
        Invocation::MetricsCollect => {
            return metrics::collect::run(&machine).map(|()| Output::Text(String::new()));
        }
        Invocation::SuperviseTests { slug } => {
            let settings = settings::Settings::load(&machine);
            return block_on(workspaces::supervise_tests(&machine, settings, &slug))?
                .map(|()| Output::Text(String::new()));
        }
        Invocation::SuperviseRule { id } => {
            let settings = settings::Settings::load(&machine);
            return block_on(workspaces::supervise_rule(&machine, settings, &id))?
                .map(|()| Output::Text(String::new()));
        }
        Invocation::Supervise { slug } => {
            let settings = settings::Settings::load(&machine);
            return block_on(workspaces::supervise(&machine, settings, &slug))?
                .map(|()| Output::Text(String::new()));
        }
        Invocation::MetricsInstall => {
            let pending = calls::begin_local(&machine, "metrics.install", actor, Map::new());
            let result = block_on(linux::install_collector(&machine)).and_then(|installed| {
                installed.map_err(|why| ContractError::new(ErrorCode::RuntimeError, why))
            });
            calls::end(pending, result.as_ref().map(|_| None));
            return result.map(Output::Text);
        }
        Invocation::SelfUpdate { agent_user } => {
            let pending = calls::begin_local(&machine, "self-update", actor, Map::new());
            let result = block_on(update::run(&machine, &agent_user)).and_then(|r| r);
            match (pending, &result) {
                // The service runs every few minutes: a run with nothing to do is not a line.
                (Some(pending), Ok(answer)) if answer.to_json()["handled"] == json!([]) => {
                    pending.discard();
                }
                (pending, result) => calls::end(pending, result.as_ref().map(Some)),
            }
            return result.map(Output::Answer);
        }
        Invocation::Setup(options) => {
            let pending = calls::begin_local(&machine, "setup", actor, options.recorded());
            let result = block_on(local::setup::run(&machine, &options)).and_then(|r| r);
            calls::end(pending, result.as_ref().map(Some));
            return result.map(Output::Answer);
        }
        Invocation::Install(options) => {
            let pending = calls::begin_local(&machine, "install", actor, options.recorded());
            let result = install::run(&machine, &options);
            calls::end(pending, result.as_ref().map(|_| None));
            let report = result?;
            return Ok(Output::Text(if wants_json {
                Reply::Success(report.to_json()).to_line() + "\n"
            } else {
                report.to_text()
            }));
        }
        Invocation::Run(request) => {
            // A folder that no longer exists cannot be told apart: it is not checked.
            machine.session = std::env::current_dir().ok();
            request
        }
        _ => {
            let request = read_request()?;
            if request.command == "identity.export" {
                return Err(ContractError::invalid(
                    "identity.export prints shell code: command line only (use identity.show)",
                ));
            }
            request
        }
    };
    // Dropped before the result is printed: every event line comes first.
    let events = Events::new(wants_json);
    let pending = calls::begin(&machine, &request);
    let result = match &gated {
        Some(projects) => gate::run(&machine, &request, &events, projects),
        None => block_on(command::run(&machine, &request, &events)).and_then(|r| r),
    };
    calls::end(pending, result.as_ref().map(Some));
    result.map(Output::Answer)
}

fn block_on<T>(work: impl std::future::Future<Output = T>) -> Result<T, ContractError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| ContractError::new(ErrorCode::Internal, format!("cannot start: {e}")))?;
    Ok(runtime.block_on(work))
}

/// One request, up to the end of stdin.
fn read_request() -> Result<Request, ContractError> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err(ContractError::invalid(
            "rpc reads a JSON request on stdin, not from a terminal",
        ));
    }
    let mut bytes = Vec::new();
    stdin
        .lock()
        .take(MAX_LONG_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| ContractError::invalid(format!("cannot read the request: {e}")))?;
    Request::parse(&bytes)
}

/// Diagnostics go to stderr, one clean line each.
fn log(message: &str) {
    let line = clean_text(message, MAX_LOG_CHARS);
    let _ = writeln!(std::io::stderr(), "spillway-env: {line}");
}
