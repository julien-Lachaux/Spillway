//! End-to-end tests of the `spillway` command line, run against the built binary:
//! help, version and the exit codes of every entry point.

use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_spillway");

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
            format!("spillway {}\n", env!("CARGO_PKG_VERSION"))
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
        assert!(out.starts_with("spillway: "), "{out}");
        assert!(out.contains("Usage: spillway <command>"));
        assert!(o.stderr.is_empty());
    }
}

#[test]
fn help_lists_every_command() {
    let out = stdout(&run(&["--help"]));
    for cmd in [
        "env",
        "workspace",
        "project",
        "github",
        "orchestrator",
        "routing",
    ] {
        assert!(
            out.contains(&format!("\n  {cmd}")),
            "{cmd} missing from help"
        );
    }
}

#[test]
fn a_command_group_alone_prints_its_help() {
    for group in ["orchestrator", "task"] {
        let o = run(&[group]);
        assert_eq!(o.status.code(), Some(0), "{group}");
        assert!(stdout(&o).starts_with(&format!("spillway {group}: ")));
    }
}

#[test]
fn a_malformed_orchestrator_or_task_line_exits_2() {
    for args in [
        &["orchestrator", "run"][..],
        &["orchestrator", "assign", "demo"],
        &["orchestrator", "assign", "demo", "local", "--max-attempts"],
        &["task", "done", "t-1", "--card", "c"],
        &["task", "link", "t-1", "--card", "c", "--card", "d"],
    ] {
        let o = run(args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", stderr(&o));
        assert!(o.stdout.is_empty());
    }
}

#[test]
fn unknown_command_exits_2_on_stderr() {
    let o = run(&["no-such-command"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    assert!(stderr(&o).starts_with("spillway: 'no-such-command'"));
}
