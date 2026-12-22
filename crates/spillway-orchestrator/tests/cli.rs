//! End-to-end tests of the `spillway-orchestrator` command line, run against the built binary:
//! help, version and the exit codes of every entry point.

use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_spillway-orchestrator");

fn run(args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .env_clear()
        .output()
        .expect("the binary runs")
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).expect("stdout is UTF-8")
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).expect("stderr is UTF-8")
}

#[test]
fn version_prints_the_shared_workspace_version() {
    // Every binary inherits the workspace version: same output shape everywhere,
    // so the five binaries print the same version.
    for flag in ["--version", "-V"] {
        let o = run(&[flag]);
        assert!(o.status.success(), "{flag}");
        assert_eq!(
            stdout(&o),
            format!("spillway-orchestrator {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert!(o.stderr.is_empty());
    }
}

#[test]
fn help_goes_to_stdout_with_exit_0() {
    for args in [&["--help"][..], &["-h"][..], &[][..]] {
        let o = run(args);
        assert_eq!(o.status.code(), Some(0), "{args:?}");
        let out = stdout(&o);
        assert!(out.starts_with("spillway-orchestrator: "), "{out}");
        assert!(out.contains("Usage: spillway-orchestrator <command>"));
        assert!(o.stderr.is_empty());
    }
}

#[test]
fn help_lists_every_command() {
    let out = stdout(&run(&["--help"]));
    for cmd in ["routing pick", "run", "serve"] {
        assert!(
            out.contains(&format!("\n  {cmd}")),
            "{cmd} missing from help"
        );
    }
}

#[test]
fn not_implemented_commands_exit_2_on_stderr() {
    for cmd in ["run", "serve"] {
        let o = run(&[cmd]);
        assert_eq!(o.status.code(), Some(2), "{cmd}");
        assert!(o.stdout.is_empty(), "{cmd}: nothing on stdout");
        assert_eq!(
            stderr(&o),
            format!("spillway-orchestrator: '{cmd}' is not implemented yet (see specs/)\n")
        );
    }
}

#[test]
fn unknown_command_exits_2_on_stderr() {
    let o = run(&["no-such-command"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    assert!(stderr(&o).starts_with("spillway-orchestrator: 'no-such-command'"));
}
