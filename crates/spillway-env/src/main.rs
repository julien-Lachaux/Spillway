//! `spillway-env`: the CLI of one environment, installed on every environment
//! (workstation or remote server). `spillway` drives it over SSH. It owns the
//! workspaces of the projects hosted on its machine (one branch = one workspace:
//! worktree + running app + URL) and reports its role and limits.
//!
//! This Rust binary replaces the Bash `spillway-env` (scripts/vps-dev-setup/) under
//! the same name. How to call it: `docs/spillway-env.md`.

mod cli;
mod command;
mod command_line;
mod engine;
mod environment;
mod identity;
mod install;
mod journal;
mod linux;
mod local;
mod machine;
mod metrics;
mod process;
mod projects;
mod repo;
mod requests;
mod settings;
mod update;
mod workspaces;

use std::ffi::OsString;
use std::io::{IsTerminal, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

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
    let invocation = cli::parse(args, model.as_deref())?;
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
        Invocation::Rpc
        | Invocation::Setup(_)
        | Invocation::Install(_)
        | Invocation::Run(_)
        | Invocation::Supervise { .. }
        | Invocation::MetricsCollect
        | Invocation::MetricsInstall
        | Invocation::SelfUpdate { .. } => {}
    }
    let mut machine = Machine::current();
    // `setup` and `install` write files of root on a remote environment: they sort that out.
    // `self-update` is the service of root.
    let as_root = matches!(
        invocation,
        Invocation::Setup(_) | Invocation::Install(_) | Invocation::SelfUpdate { .. }
    );
    if machine.is_root() && !as_root {
        return Err(ContractError::new(
            ErrorCode::NotPermitted,
            "spillway-env does not run as root: use the agent account",
        ));
    }
    let request = match invocation {
        Invocation::MetricsCollect => {
            return metrics::collect::run(&machine).map(|()| Output::Text(String::new()));
        }
        Invocation::Supervise { slug } => {
            let settings = settings::Settings::load(&machine);
            return block_on(workspaces::supervise(&machine, settings, &slug))?
                .map(|()| Output::Text(String::new()));
        }
        Invocation::MetricsInstall => {
            return block_on(linux::install_collector(&machine))?
                .map(Output::Text)
                .map_err(|why| ContractError::new(ErrorCode::RuntimeError, why));
        }
        Invocation::SelfUpdate { agent_user } => {
            return block_on(update::run(&machine, &agent_user))?.map(Output::Answer);
        }
        Invocation::Setup(options) => {
            return block_on(local::setup::run(&machine, &options))?.map(Output::Answer);
        }
        Invocation::Install(options) => {
            let report = install::run(&machine, &options)?;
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
    block_on(command::run(&machine, &request, &events))?.map(Output::Answer)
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
