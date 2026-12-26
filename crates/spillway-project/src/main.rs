//! `spillway-project`: the base layer installed in every project. It checks the files managed by
//! Spillway in the project against the lock file `.spillway/lock.toml`, which pins the version;
//! the binary on `PATH` hands over to that version. No GUI: it also runs in CI and on headless
//! environments.

// Errors are rare and end the program: their size does not matter, readable signatures do.
#![allow(clippy::result_large_err)]

mod agents;
mod brief_command;
mod cache;
mod check;
mod cli;
mod commands;
mod files;
mod fingerprint;
mod git;
mod launcher;
mod lock;
mod managed;
mod output;
mod paths;
mod release;
mod signature;
mod tree;
mod validator;

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use semver::Version;

use cli::Args;
use launcher::Plan;
use output::{Problem, Report};
use tree::{CommitTree, Tree, WorkTree};

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let json = args.iter().any(|a| a == "--json");
    // A bug must not look like a result: Rust's own status for a panic (101) is not in the table.
    let status = std::panic::catch_unwind(|| run(&args)).unwrap_or_else(|_| {
        output::print_failure(
            &Problem::error(
                "internal",
                "",
                "a bug in spillway-project: please report it.",
            ),
            json,
        )
    });
    ExitCode::from(status)
}

fn run(raw: &[OsString]) -> u8 {
    match raw.first().and_then(|a| a.to_str()) {
        None if raw.is_empty() => {
            print!("{}", cli::HELP);
            return 0;
        }
        Some("-V" | "--version") => {
            output::out(&format!(
                "{} {}",
                env!("CARGO_PKG_NAME"),
                spillway_common::version()
            ));
            return 0;
        }
        _ => {}
    }
    let args = Args::read(raw);
    if args.help {
        print!("{}", cli::HELP);
        return 0;
    }
    match args.command.as_deref() {
        Some("version") => match args.strict() {
            Ok(()) => {
                output::out(&version_line());
                0
            }
            Err(p) => output::print_failure(&p, args.json),
        },
        Some(cmd @ ("init" | "sync" | "upgrade" | "fetch" | "prune")) => {
            commands::run(cmd, &args, raw)
        }
        Some("check") => match check_command(&args, raw) {
            Ok(status) => status,
            Err(p) if p.code == "invalid_usage" => output::print_failure(&p, args.json),
            Err(p) => Report::new(String::new(), 0, vec![p]).print(args.json, args.quiet),
        },
        Some("agents") => in_project(&args, raw, |tree, _| {
            let version = spillway_common::version();
            Ok(agents::command(tree, version, args.json, args.quiet))
        })
        .unwrap_or_else(|p| output::print_failure(&p, args.json)),
        Some("brief") => {
            let p = args
                .strict()
                .err()
                .unwrap_or_else(|| Problem::usage("The command brief needs 'prompt' or 'import'."));
            output::print_failure(&p.fix("See 'spillway-project --help'."), args.json)
        }
        Some("brief prompt" | "brief import") => {
            in_project(&args, raw, |_, _| brief_command::run(&args))
                .unwrap_or_else(|p| output::print_failure(&p, args.json))
        }
        Some(cmd) => {
            // The pinned version may know a command that this launcher does not.
            if let Ok((_, _, plan @ Plan::Start(_), version)) = open_project(&args) {
                match hand_over(&plan, &version, raw) {
                    Ok(Some(status)) => return status,
                    Ok(None) => {}
                    Err(p) => return output::print_failure(&p, args.json),
                }
            }
            let p = Problem::usage(format!("Unknown command '{cmd}'."));
            output::print_failure(&p.fix("See 'spillway-project --help'."), args.json)
        }
        None => {
            let p = args
                .strict()
                .err()
                .unwrap_or_else(|| Problem::usage("No command given."));
            output::print_failure(&p, args.json)
        }
    }
}

/// Frozen one-line JSON: needs no project and no network.
fn version_line() -> String {
    format!(
        r#"{{"name":"spillway-project","version":"{}","lock_format_max":{},"contract":{}}}"#,
        spillway_common::version(),
        lock::FORMAT,
        output::CONTRACT
    )
}

/// Find the project, read its lock and decide which version runs.
fn open_project(args: &Args) -> Result<(Box<dyn Tree>, String, Plan, Version), Problem> {
    let dir = args.project_dir.as_deref().unwrap_or(".".as_ref());
    let root = git::project_root(Path::new(dir))?;
    let tree: Box<dyn Tree> = match &args.rev {
        Some(rev) => Box::new(CommitTree::new(&root, rev)?),
        None => Box::new(WorkTree { root }),
    };
    let lock_text = check::read_lock(tree.as_ref())?;
    let header = lock::Header::parse(&lock_text)?;
    let own = Version::parse(spillway_common::version()).expect("the workspace version is semver");
    let plan = launcher::plan(
        &own,
        std::env::var_os(launcher::DISPATCHED).is_some(),
        &header,
        &cache::on_this_machine,
        &cache::target(),
        // No release source: the commands that open a project this way never download. Those that
        // may (init, sync, upgrade, fetch) are in `commands`.
        None,
        &|| signature::load(&signature::key_files()),
    )?;
    Ok((tree, lock_text, plan, header.version))
}

fn hand_over(plan: &Plan, version: &Version, raw: &[OsString]) -> Result<Option<u8>, Problem> {
    match plan {
        Plan::RunHere => Ok(None),
        Plan::Start(binary) => launcher::start(binary, version, raw).map(Some),
    }
}

fn check_command(args: &Args, raw: &[OsString]) -> Result<u8, Problem> {
    in_project(args, raw, |tree, lock_text| {
        Ok(check::check(tree, lock_text).print(args.json, args.quiet))
    })
}

/// Run a command at the version the project pins: `run` when it is this one.
fn in_project(
    args: &Args,
    raw: &[OsString],
    run: impl FnOnce(&dyn Tree, &str) -> Result<u8, Problem>,
) -> Result<u8, Problem> {
    let opened = open_project(args);
    if let Ok((_, _, plan, version)) = &opened {
        if let Some(status) = hand_over(plan, version, raw)? {
            return Ok(status);
        }
    }
    // Options are judged by the version that runs the command; a usage error comes first.
    args.strict()?;
    let (tree, lock_text, _, _) = opened?;
    run(tree.as_ref(), &lock_text)
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_the_shared_workspace_version() {
        assert_eq!(spillway_common::version(), env!("CARGO_PKG_VERSION"));
    }
}
