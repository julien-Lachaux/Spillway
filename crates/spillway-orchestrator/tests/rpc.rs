//! `rpc` and `serve`, run as built binaries with a throwaway home holding a matrix.
#![cfg(unix)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{json, Value};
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
private_code = true
[[models]]
id = "acme/top@1"
provider = "acme"
access = "subscription"
level = 2
validation = true
private_code = true
"#;

struct Home(TempDir);

struct Serve(Child);

impl Drop for Serve {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Home {
    fn new() -> Self {
        let home = Home(tempfile::tempdir().unwrap());
        let matrix = home.0.path().join(".config/spillway");
        fs::create_dir_all(&matrix).unwrap();
        fs::write(matrix.join("routing.toml"), MATRIX).unwrap();
        home
    }

    fn state(&self) -> PathBuf {
        self.0.path().join(".local/state/spillway/orchestrator")
    }

    fn command(&self, arg: &str) -> Command {
        let mut c = Command::new(BIN);
        c.arg(arg).env_clear().env("HOME", self.0.path());
        c
    }

    fn serve(&self) -> Serve {
        let mut child = self
            .command("serve")
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut first = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut first)
            .unwrap();
        assert!(first.starts_with("serving "), "{first}");
        Serve(child)
    }

    fn send(&self, input: &[u8]) -> (Value, i32) {
        let mut child = self
            .command("rpc")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let o = child.wait_with_output().unwrap();
        let out = String::from_utf8(o.stdout).unwrap();
        assert_eq!(out.lines().count(), 1, "one line: {out}");
        (
            serde_json::from_str(&out).unwrap(),
            o.status.code().unwrap(),
        )
    }

    fn call(&self, command: &str, actor: &str, args: Value) -> (Value, i32) {
        let request = json!({"contract": 1, "command": command, "actor": actor, "args": args});
        self.send(request.to_string().as_bytes())
    }

    fn ok(&self, command: &str, args: Value) -> Value {
        let (reply, status) = self.call(command, "operator", args);
        assert_eq!((status, &reply["ok"]), (0, &json!(true)), "{reply}");
        reply["data"].clone()
    }

    fn fails(&self, command: &str, args: Value, code: &str) {
        let (reply, status) = self.call(command, "operator", args);
        assert_eq!(reply["error"]["code"], code, "{command}: {reply}");
        let expected = match code {
            "invalid_request" | "unknown_command" => 2,
            _ => 1,
        };
        assert_eq!(status, expected, "{code}");
    }

    fn assign(&self) {
        self.ok(
            "project.assign",
            json!({"project": "demo", "environments": ["vps-a", "local"]}),
        );
    }
}

fn task() -> Value {
    json!({"project": "demo", "title": "Fix the login", "type": "code",
           "instructions": "Do it.\nThen test.", "level": 2, "agent": "dev-back"})
}

fn with(key: &str, value: Value) -> Value {
    let mut task = task();
    task[key] = value;
    task
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn version_is_one_frozen_line_on_both_ways_in() {
    let home = Home::new();
    let o = home.command("version").output().unwrap();
    let expected = format!(
        r#"{{"name":"spillway-orchestrator","version":"{}","contract_min":1,"contract_max":1}}"#,
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(String::from_utf8(o.stdout).unwrap(), expected + "\n");
    assert_eq!(home.ok("version", json!({}))["contract_max"], 1);
}

#[test]
fn reading_needs_no_service_and_creates_nothing() {
    let home = Home::new();
    let status = home.ok("status", json!({}));
    assert_eq!(status["state"], "stopped");
    assert_eq!(status["tasks"]["waiting"], 0);
    assert_eq!(home.ok("task.list", json!({})), json!({"tasks": []}));
    home.fails("task.show", json!({"task": "nope"}), "unknown_task");
    home.fails("task.create", task(), "runtime_error");
    assert!(!home.state().exists());
}

#[test]
fn a_created_task_is_kept_and_read_back() {
    let home = Home::new();
    let serve = home.serve();
    home.fails("task.create", task(), "project_not_assigned");
    home.assign();
    home.fails(
        "project.assign",
        json!({"project": "demo", "environments": ["vps-a"]}),
        "project_already_assigned",
    );
    let card = json!({"id": "c1", "title": "Login", "list": "Doing"});
    let (reply, status) = home.call("task.create", "acme/free@1", with("card", card.clone()));
    assert_eq!(status, 0, "{reply}");
    let created = reply["data"]["task"].clone();
    let id = created["id"].as_str().unwrap();
    assert_eq!(created["state"], "waiting");
    assert_eq!(created["environment"], "automatic");
    assert_eq!(created["lane"], "agent");
    assert_eq!(created["card"], card);
    assert_eq!(home.ok("task.show", json!({"task": id}))["task"], created);
    let log = home.ok("task.log", json!({"task": id}));
    assert_eq!(log["entries"][0]["message"], "created by acme/free@1");
    let list = |args: Value| {
        home.ok("task.list", args)["tasks"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(list(json!({"project": "demo", "state": "waiting"})), 1);
    assert_eq!(list(json!({"state": "done"})), 0);
    assert_eq!(list(json!({"project": "other"})), 0);

    let status = home.ok("status", json!({}));
    assert_eq!(status["state"], "running");
    assert!(status["since"].is_string());
    assert_eq!(status["tasks"]["waiting"], 1);
    assert_eq!(status["projects"][0]["project"], "demo");

    let state = home.state();
    assert_eq!(mode(&state), 0o700);
    assert_eq!(mode(&state.join("tasks")), 0o700);
    for file in ["projects.json", "serve.lock", "serve.sock"] {
        assert_eq!(mode(&state.join(file)), 0o600, "{file}");
    }
    assert_eq!(mode(&state.join(format!("tasks/{id}.json"))), 0o600);

    // A second service on the same state is refused.
    let o = home.command("serve").output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    // After a restart the tasks are there, and the old socket is replaced.
    drop(serve);
    assert_eq!(home.ok("status", json!({}))["state"], "stopped");
    let _serve = home.serve();
    assert_eq!(list(json!({})), 1);
    home.ok("task.create", task());
    assert_eq!(list(json!({})), 2);
}

#[test]
fn each_refusal_has_its_code_and_writes_nothing() {
    let home = Home::new();
    let _serve = home.serve();
    home.assign();
    for (key, value) in [
        ("title", json!("")),
        ("title", json!("two\nlines")),
        ("title", json!("a\u{202e}b")),
        ("title", json!("x".repeat(201))),
        ("type", json!("shell")),
        ("agent", json!("root")),
        ("instructions", json!("  ")),
        ("instructions", json!("x".repeat(48 * 1024 + 1))),
        ("instructions", json!(7)),
        ("level", json!("2")),
        ("language", json!("Rust; rm -rf /")),
        ("environment", json!("elsewhere")),
        ("card", json!({"id": "c"})),
        ("unexpected", json!(1)),
    ] {
        home.fails("task.create", with(key, value), "invalid_request");
    }
    for level in [0, 3, 4_294_967_297_u64] {
        home.fails("task.create", with("level", json!(level)), "unknown_level");
    }
    for environments in [json!([]), json!(["a", "a"]), json!(["$(id)"]), json!("a")] {
        home.fails(
            "project.assign",
            json!({"project": "other", "environments": environments}),
            "invalid_request",
        );
    }
    let (reply, status) = home.call(
        "project.assign",
        "acme/free@1",
        json!({"project": "other", "environments": ["local"]}),
    );
    assert_eq!(
        (status, &reply["error"]["code"]),
        (1, &json!("not_permitted"))
    );
    home.fails("task.stop", json!({}), "unknown_command");
    home.fails("task.show", json!({"task": "../projects"}), "unknown_task");
    home.fails("task.list", json!({"state": "lost"}), "invalid_request");
    let (reply, status) = home.send(br#"{"contract":2,"command":"status"}"#);
    assert_eq!(status, 3, "{reply}");
    let (_, status) = home.send(&vec![b' '; 70_000]);
    assert_eq!(status, 2);
    assert_eq!(home.ok("task.list", json!({})), json!({"tasks": []}));

    fs::remove_file(home.0.path().join(".config/spillway/routing.toml")).unwrap();
    home.fails("task.create", task(), "not_configured");
}
