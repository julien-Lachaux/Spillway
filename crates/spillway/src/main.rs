//! `spillway`: the management interface, installed on the operator's workstation
//! (the unique sensei environment: interface, GitHub token, control). It drives the
//! other binaries, the environments (dev / runner / orchestrator roles) and the
//! projects.

mod collect;
mod env;
mod orchestrator;
mod project;
mod review;
mod routing;
mod schedule;
mod task;

use spillway::{
    client, deploy, enroll, environments, failure, github, github_app, mode, moving, publish, said,
    transport, versions,
};
use std::ffi::OsString;
use std::process::ExitCode;

const HELP: &str = "\
spillway: manage Spillway environments and projects

Usage: spillway <command>

Commands (implemented progressively, see specs/):
  env ...        the environments (ls, info, versions, add, rm, set-limit, set-roles)
  workspace ...  the workspaces of every environment (ls, up, down)
  project ...    put a repository on an environment (create, deploy, key, ls)
  github ...     the link to GitHub (link, status, unlink, repos)
  orchestrator   give a project to an orchestrator (assign, status)
  task ...       the tasks (link, publish, review, sync, done, move)
  routing ...    the model matrix (show, check, review, proposals, schedule)

Options:
  -h, --help     print this help
  -V, --version  print the version (shared by all Spillway binaries)
";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let first = args
        .next()
        .map(|a: OsString| a.to_string_lossy().into_owned());
    match first.as_deref() {
        None | Some("-h") | Some("--help") => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some("-V") | Some("--version") => {
            println!("{} {}", env!("CARGO_PKG_NAME"), spillway_common::version());
            ExitCode::SUCCESS
        }
        Some("env") => env::env(args),
        Some("workspace") => env::workspace(args),
        Some("github") => project::github(args),
        Some("project") => project::project(args),
        Some("routing") => routing::run(args),
        Some("orchestrator") => orchestrator::orchestrator(args),
        Some("task") => task::task(args),
        Some(cmd) => {
            eprintln!("spillway: '{cmd}' is not implemented yet (see specs/)");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_the_shared_workspace_version() {
        assert_eq!(spillway_common::version(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn help_names_the_binary() {
        assert!(HELP.contains("spillway"));
    }
}
