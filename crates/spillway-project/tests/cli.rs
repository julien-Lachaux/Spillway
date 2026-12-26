//! End-to-end tests of the `spillway-project` command line, run against the built binary:
//! help, version and the exit codes of every entry point.

use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_spillway-project");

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
            format!("spillway-project {}\n", env!("CARGO_PKG_VERSION"))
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
        assert!(out.starts_with("spillway-project: "), "{out}");
        assert!(out.contains("Usage: spillway-project <command>"));
        assert!(o.stderr.is_empty());
    }
}

#[test]
fn help_lists_every_command() {
    let out = stdout(&run(&["--help"]));
    for cmd in ["init", "sync", "check", "upgrade", "prune", "version"] {
        assert!(
            out.contains(&format!("\n  {cmd}")),
            "{cmd} missing from help"
        );
    }
}

#[test]
fn a_missing_version_option_is_a_usage_error_with_an_example() {
    for (cmd, option) in [("init", "--version"), ("upgrade", "--to")] {
        let o = run(&[cmd]);
        assert_eq!(o.status.code(), Some(2), "{cmd}");
        assert!(o.stdout.is_empty(), "{cmd}: nothing on stdout");
        let text = stderr(&o);
        assert!(text.contains(&format!("{option} latest")), "{text}");
    }
}

#[test]
fn unknown_command_exits_2_on_stderr() {
    let o = run(&["no-such-command"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    assert_eq!(
        stderr(&o),
        "error: invalid_usage: Unknown command 'no-such-command'. See 'spillway-project --help'.\n"
    );
}

#[test]
fn version_command_is_one_frozen_line_of_json_without_a_project() {
    let o = Command::new(BIN)
        .arg("version")
        .current_dir(std::env::temp_dir())
        .env_clear()
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(
        stdout(&o),
        format!(
            "{{\"name\":\"spillway-project\",\"version\":\"{}\",\"lock_format_max\":1,\"contract\":1}}\n",
            env!("CARGO_PKG_VERSION")
        )
    );
}

#[test]
fn an_option_without_a_command_is_a_usage_error() {
    let o = run(&["--json"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stdout(&o).contains("invalid_usage"));
}
