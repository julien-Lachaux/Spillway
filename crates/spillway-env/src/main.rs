//! `spillway-env`: the CLI of one environment, installed on every environment
//! (workstation or remote server). `spillway` drives it over SSH. It owns the
//! workspaces of the projects hosted on its machine (one branch = one workspace:
//! worktree + running app + URL) and reports its role and limits.
//!
//! This Rust binary replaces the Bash `spillway-env` (scripts/vps-dev-setup/) under
//! the same name.

use std::process::ExitCode;

const HELP: &str = "\
spillway-env: CLI of one Spillway environment

Usage: spillway-env <command>

Commands (implemented progressively, see specs/):
  name           name of this environment
  info           role, limits and projects of this environment
  setup          prepare this environment
  workspace ...   manage the workspaces of the projects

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
            eprintln!("spillway-env: '{cmd}' is not implemented yet (see specs/)");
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

    #[test]
    fn slug_of_a_branch_is_a_dns_label() {
        // The env CLI derives the workspace slug from the branch (contract).
        let slug = spillway_common::contract::slugify("feature/Dark_Mode");
        assert!(spillway_common::contract::is_dns_label(&slug));
        assert_eq!(slug, "feature-dark-mode");
    }
}
