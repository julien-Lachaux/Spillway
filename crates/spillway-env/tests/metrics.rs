//! End-to-end tests of the CPU and memory history, against the built binary on a throwaway
//! `/proc`, home folder and `systemctl`. No real service is touched.
#![cfg(all(unix, debug_assertions))]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_spillway-env");
const METRICS: &str = "home/.local/state/spillway/metrics";
const EVER: [&str; 4] = [
    "--from",
    "2000-01-01T00:00:00Z",
    "--to",
    "2200-01-01T00:00:00Z",
];

struct Machine {
    dir: TempDir,
}

impl Machine {
    fn new() -> Self {
        let m = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        m.write("root/proc/stat", "cpu  10 0 10 80 0 0 0 0\ncpu0 0\n");
        m.write(
            "root/proc/meminfo",
            "MemTotal: 4000 kB\nMemAvailable: 3000 kB\n",
        );
        fs::create_dir_all(m.path("home")).unwrap();
        m.systemctl("exit 0");
        m
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn systemctl(&self, body: &str) {
        let file = self.path("programs/systemctl");
        write_executable(&file, &format!("#!/bin/sh\n{body}\n"));
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .env_clear()
            .env("HOME", self.path("home"))
            .env("SPILLWAY_TEST_ROOT", self.path("root"))
            .env("SPILLWAY_TEST_PROGRAMS", self.path("programs"))
            .env("SPILLWAY_TEST_UID", "1000")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("the binary runs")
    }

    fn history(&self, more: &[&str]) -> Value {
        let args = [&["environment", "history", "--json"], more].concat();
        json(&self.run(&args))
    }

    fn rpc(&self, request: &str) -> Value {
        let mut child = self
            .command(&["rpc"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(request.as_bytes()).unwrap();
        drop(stdin);
        json(&child.wait_with_output().unwrap())
    }
}

fn json(o: &Output) -> Value {
    let text = String::from_utf8_lossy(&o.stdout);
    serde_json::from_str(text.lines().last().expect("a result")).expect("JSON")
}

#[test]
fn what_the_collector_writes_is_read_back_as_history() {
    let m = Machine::new();
    let o = m
        .command(&["metrics", "collect"])
        .env("SPILLWAY_TEST_SAMPLES", "3")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{o:?}");

    let files: Vec<_> = fs::read_dir(m.path(METRICS))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert!(!files.is_empty());
    for file in &files {
        let mode = fs::metadata(file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let answer = m.history(&EVER);
    assert_eq!(answer["ok"], true, "{answer}");
    let data = &answer["data"];
    // 200 years in 2000 points at most.
    assert!(data["step"].as_u64().unwrap() > 60);
    let points = data["points"].as_array().unwrap();
    assert_eq!(points.len(), 1, "{data}");
    assert_eq!(points[0]["mem_used_bytes_mean"], 1000 * 1024);
    assert_eq!(points[0]["cpu_percent_max"], 0.0);

    let request = r#"{"contract":1,"command":"environment.history",
        "args":{"from":"2000-01-01T00:00:00Z","to":"2200-01-01T00:00:00Z"}}"#;
    assert_eq!(m.rpc(request), answer);
    let text = m.run(&[&["environment", "history"][..], &EVER].concat());
    assert!(String::from_utf8_lossy(&text.stdout).contains("memory"));
}

#[test]
fn history_without_data_is_empty_and_wrong_requests_are_refused() {
    let m = Machine::new();
    assert_eq!(m.history(&EVER)["data"]["points"], Value::Array(Vec::new()));
    for bad in [
        &[][..],
        &["--from", "now", "--to", "2200-01-01T00:00:00Z"],
        &["--from", "2000-01-01T00:00:00Z"],
        &["--since", "1h"],
    ] {
        assert_eq!(
            m.history(bad)["error"]["code"],
            "invalid_request",
            "{bad:?}"
        );
    }
    // The collector is not a command of the contract.
    let answer = m.rpc(r#"{"contract":1,"command":"metrics.collect"}"#);
    assert_eq!(answer["error"]["code"], "unknown_command");
}

#[test]
fn install_writes_the_user_unit_and_starts_it() {
    let m = Machine::new();
    let calls = m.path("calls");
    m.systemctl(&format!("echo \"$*\" >> '{}'", calls.display()));
    let o = m.run(&["metrics", "install"]);
    assert_eq!(o.status.code(), Some(0), "{o:?}");
    let unit = m.path("home/.config/systemd/user/spillway-env-metrics.service");
    let unit = fs::read_to_string(unit).unwrap();
    assert!(unit.contains(&format!("ExecStart=\"{BIN}\" metrics collect\n")));
    assert_eq!(
        fs::read_to_string(calls).unwrap(),
        "--user daemon-reload\n\
         --user enable spillway-env-metrics.service\n\
         --user restart spillway-env-metrics.service\n"
    );

    m.systemctl("exit 1");
    let o = m.run(&["metrics", "install"]);
    assert_eq!(o.status.code(), Some(1));

    // A unit made by someone else is left as it is.
    let file = "home/.config/systemd/user/spillway-env-metrics.service";
    m.write(file, "[Service]\n");
    m.systemctl("exit 0");
    let o = m.run(&["metrics", "install"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(fs::read_to_string(m.path(file)).unwrap(), "[Service]\n");
}

#[test]
fn the_check_reports_a_stopped_collector() {
    let m = Machine::new();
    let ok = |m: &Machine| {
        let answer = json(&m.run(&["environment", "check", "--json"]));
        let checks = answer["data"]["checks"].as_array().unwrap().clone();
        checks.iter().find(|c| c["id"] == "metrics").unwrap()["ok"].clone()
    };
    assert_eq!(ok(&m), true);
    m.systemctl("exit 3");
    assert_eq!(ok(&m), false);
}
