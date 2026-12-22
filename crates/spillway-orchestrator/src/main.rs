//! `spillway-orchestrator`: the orchestrator, launched on the operator's workstation
//! or as a service on a remote environment (orchestrator role). It distributes the
//! work between the agents of the projects, choosing the model of each task from the
//! level matrix.

mod routing;

use std::process::ExitCode;

const HELP: &str = "\
spillway-orchestrator: distribute the work between the agents of the projects

Usage: spillway-orchestrator <command>

Commands (implemented progressively, see specs/):
  routing pick   choose the model of a task from the matrix
  run            run an orchestration session
  serve          run as a service on an environment

Options:
  -h, --help     print this help
  -V, --version  print the version (shared by all Spillway binaries)
";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let first = args.next().map(|a| a.to_string_lossy().into_owned());
    match first.as_deref() {
        None | Some("-h") | Some("--help") => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some("-V") | Some("--version") => {
            println!("{} {}", env!("CARGO_PKG_NAME"), spillway_common::version());
            ExitCode::SUCCESS
        }
        Some("routing") => routing::run(args.collect()),
        Some(cmd) => {
            eprintln!("spillway-orchestrator: '{cmd}' is not implemented yet (see specs/)");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_the_shared_workspace_version() {
        assert_eq!(spillway_common::version(), env!("CARGO_PKG_VERSION"));
    }
}
