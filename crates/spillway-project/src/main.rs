//! `spillway-project`: the base layer installed in every project. It installs and
//! checks the files managed by Spillway in the project (`init`, `sync`, `check`,
//! `upgrade`), with the version pinned in a lock file separate from the project
//! definition. No GUI: it also runs in CI and on headless environments.

use std::process::ExitCode;

const HELP: &str = "\
spillway-project: the base layer inside every Spillway project

Usage: spillway-project <command>

Commands (implemented progressively, see specs/):
  init       install the Spillway-managed files in this project
  sync       re-apply them after a Spillway update
  check      verify they are intact
  upgrade    update them to a newer pinned Spillway version (explicit gesture)

Options:
  -h, --help     print this help
  -V, --version  print the version (shared by all Spillway binaries)
";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        None | Some("-h") | Some("--help") => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some("-V") | Some("--version") => {
            println!("{} {}", env!("CARGO_PKG_NAME"), spillway_common::version());
            ExitCode::SUCCESS
        }
        Some(cmd) => {
            eprintln!("spillway-project: '{cmd}' is not implemented yet (see specs/)");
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
    fn help_lists_the_four_commands() {
        for cmd in ["init", "sync", "check", "upgrade"] {
            assert!(HELP.contains(cmd), "help misses {cmd}");
        }
    }
}
