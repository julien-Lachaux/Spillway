//! `spillway-orchestrator routing pick`, run against the built binary with a throwaway home
//! holding a matrix and a journal.

use std::fs;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_spillway-orchestrator");

const MATRIX: &str = r#"
format = 1
[[levels]]
number = 1
meaning = "low"
[[levels]]
number = 2
meaning = "high"
[[models]]
id = "acme/free@1"
provider = "acme"
access = "free"
level = 1
[[models]]
id = "acme/paid@1"
provider = "acme"
access = "subscription"
level = 1
private_code = true
[[models]]
id = "acme/top@1"
provider = "acme"
access = "subscription"
level = 2
validation = true
private_code = true
[projects.open]
private = false
[projects.own]
default_level_5 = true
"#;

const APPROVAL: &str = r#"{"v":1,"event":"approve","id":"apr-1","at":"2026-12-22T10:00:00Z","task":"T1","repo":"acme/demo","level":2,"by":"operator"}
{"v":1,"event":"approve","id":"apr-old","at":"2026-12-22T10:00:00Z","task":"T1","level":2,"by":"operator"}
"#;

struct Home(TempDir);

impl Home {
    fn new() -> Self {
        let home = Home(tempfile::tempdir().unwrap());
        home.write(".config/spillway/routing.toml", MATRIX);
        home.write(".local/state/spillway/attempts.jsonl", APPROVAL);
        home
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn run(&self, args: &str) -> Output {
        Command::new(BIN)
            .args(["routing", "pick"])
            .args(args.split_whitespace())
            .env_clear()
            .env("HOME", self.0.path())
            .env("APPDATA", self.0.path().join(".config"))
            .output()
            .expect("the binary runs")
    }

    #[track_caller]
    fn picks(&self, args: &str, model: &str) -> String {
        let o = self.run(args);
        let reason = String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(o.status.code(), Some(0), "{args}: {reason}");
        assert_eq!(String::from_utf8_lossy(&o.stdout), format!("{model}\n"));
        reason
    }

    #[track_caller]
    fn exits(&self, args: &str, code: i32) -> String {
        let o = self.run(args);
        let message = String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(o.status.code(), Some(code), "{args}: {message}");
        assert!(o.stdout.is_empty(), "{args}");
        message
    }
}

#[test]
fn prints_the_model_on_stdout_and_the_reason_on_stderr() {
    let home = Home::new();
    let reason = home.picks("--level 1 --lane agent --project open", "acme/free@1");
    assert!(reason.contains("free access"), "{reason}");
    let reason = home.picks("--level 1 --lane agent --project secret", "acme/paid@1");
    assert!(reason.contains("private project"), "{reason}");
    home.picks(
        "--level 1 --lane agent --project open --exclude acme/free@1",
        "acme/paid@1",
    );
}

#[test]
fn exit_4_when_nothing_is_left_and_5_when_an_approval_is_missing() {
    let home = Home::new();
    home.exits(
        "--level 1 --lane agent --project open --exclude acme/free@1,acme/paid@1",
        4,
    );
    home.exits("--level 1 --lane single --project open", 4);
    home.exits("--level 2 --lane agent --project open", 5);
    home.exits("--level 1 --lane agent --project open --failures 2", 5);
}

#[test]
fn the_top_level_with_an_approval_of_the_task_or_by_default() {
    let home = Home::new();
    let reason = home.picks(
        "--level 2 --lane agent --project open --task T1 --repo acme/demo --approval apr-1",
        "acme/top@1",
    );
    assert!(reason.contains("approved (apr-1)"), "{reason}");
    home.picks("--level 1 --lane agent --project own", "acme/top@1");
    home.picks(
        "--level 1 --lane agent --project open --agent project-lead",
        "acme/top@1",
    );
    // Another task, or an id the journal does not hold.
    for args in [
        "--level 2 --lane agent --project open --task T2 --repo acme/demo --approval apr-1",
        "--level 2 --lane agent --project open --task T1 --repo acme/demo --approval apr-2",
    ] {
        home.exits(args, 2);
    }
}

#[test]
fn failures_at_the_top_level_stay_there() {
    let home = Home::new();
    let reason = home.picks(
        "--level 1 --lane agent --project own --failures 2",
        "acme/top@1",
    );
    assert!(reason.contains("above the highest level"), "{reason}");
    let message = home.exits(
        "--level 1 --lane agent --project own --failures 4 --exclude acme/top@1",
        4,
    );
    assert!(
        message.contains("no model available from level 2"),
        "{message}"
    );
}

#[test]
fn json_output_and_failures() {
    let home = Home::new();
    let o = home.run("--level 1 --lane agent --project open --json");
    let value: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(value["contract"], 1);
    assert_eq!(value["model"], "acme/free@1");
    assert_eq!(value["picked_by"], "matrix");
    let o = home.run("--level 2 --lane agent --project open --json");
    assert_eq!(o.status.code(), Some(5));
    let value: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["code"], 5);
}

#[test]
fn invalid_input_exits_2_without_repeating_values() {
    let home = Home::new();
    for args in [
        "",
        "--level 1 --lane agent",
        "--level 3 --lane agent --project open",
        "--level 0 --lane agent --project open",
        "--level 1 --lane both --project open",
        "--level 1 --lane agent --project a/b",
        "--level 1 --lane agent --project open --agent hunter2",
        "--level 1 --lane agent --project open --approval apr-1",
        "--level 1 --lane agent --project open --hunter2",
        "--level 1 --level 1 --lane agent --project open",
    ] {
        let message = home.exits(args, 2);
        assert!(!message.contains("hunter2"), "{message}");
    }
    home.write(".config/spillway/routing.toml", "format = 9");
    home.exits("--level 1 --lane agent --project open", 2);
    fs::remove_file(home.0.path().join(".config/spillway/routing.toml")).unwrap();
    home.exits("--level 1 --lane agent --project open", 2);
}

#[test]
fn an_approval_serves_one_repository_only() {
    let home = Home::new();
    let pick = "--level 2 --lane agent --project open --task T1";
    home.exits(&format!("{pick} --repo acme/other --approval apr-1"), 2);
    home.exits(&format!("{pick} --approval apr-1"), 2);
    home.exits(&format!("{pick} --repo demo --approval apr-1"), 2);
    // Recorded before approvals named a repository.
    let message = home.exits(&format!("{pick} --repo acme/demo --approval apr-old"), 2);
    assert!(message.contains("names no repository"), "{message}");
    assert!(message.contains("spillway-log approve"), "{message}");
}
