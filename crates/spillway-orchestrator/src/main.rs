//! `spillway-orchestrator`: the orchestrator, launched on the operator's workstation
//! or as a service on a remote environment (orchestrator role). It distributes the
//! work between the agents of the projects, choosing the model of each task from the
//! level matrix.

mod process;
mod routing;
#[cfg(unix)]
mod service;

use std::process::ExitCode;

const HELP: &str = "\
spillway-orchestrator: distribute the work between the agents of the projects

Usage: spillway-orchestrator <command>

Commands (implemented progressively, see specs/):
  routing pick   choose the model of a task from the matrix
  rpc            one JSON request on stdin, one JSON result line
  serve          keep the state of the tasks; the only one that writes it
                 (--attached: end when the standard input closes)
  service        install, remove or show 'serve' as a systemd user service
  version        name, version and contracts, as one line of JSON
  run            run an orchestration session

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
        #[cfg(unix)]
        Some("service") => service::run(args),
        Some("serve") => match (args.next(), args.next()) {
            (None, _) => process::serve(false),
            (Some(option), None) if option == "--attached" => process::serve(true),
            _ => {
                eprintln!("spillway-orchestrator: 'serve' only takes --attached");
                ExitCode::from(2)
            }
        },
        Some(cmd @ ("rpc" | "version")) => {
            if args.next().is_some() {
                eprintln!("spillway-orchestrator: '{cmd}' takes no argument");
                return ExitCode::from(2);
            }
            match cmd {
                "rpc" => process::rpc(),
                _ => process::version(),
            }
        }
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
