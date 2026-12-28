//! `rpc` and `serve`, run as built binaries with a throwaway home holding a matrix.
#![cfg(unix)]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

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
        let list = matrix.join("environments.toml");
        let known = "environments = [{ name = \"vps-a\", address = \"agent@vps-a\", \
                     fingerprint = \"SHA256:x\" }]\n";
        fs::write(&list, known).unwrap();
        fs::set_permissions(&list, fs::Permissions::from_mode(0o600)).unwrap();
        home
    }

    fn state(&self) -> PathBuf {
        self.0.path().join(".local/state/spillway/orchestrator")
    }

    fn command(&self, arg: &str) -> Command {
        let mut c = Command::new(BIN);
        c.arg(arg)
            .env_clear()
            .env("HOME", self.0.path())
            // An installed `spillway-env` must never be reached.
            .env("PATH", self.0.path().join("bin"))
            .env("SPILLWAY_TEST_ROOT", self.0.path().join("root"))
            .env("SPILLWAY_TEST_TICK_MS", "50");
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
    // The service may have looked at it meanwhile: what a look changes is not compared.
    let lasting = |mut task: Value| {
        for key in ["waiting_reason", "not_before", "revision"] {
            task.as_object_mut().unwrap().remove(key);
        }
        task
    };
    let shown = home.ok("task.show", json!({"task": id}))["task"].clone();
    assert_eq!(lasting(shown), lasting(created.clone()));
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
    // Whole tasks in one call.
    let whole = home.ok("task.list", json!({"full": true}))["tasks"][0].clone();
    assert!(whole["instructions"].is_string(), "{whole}");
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
fn attached_it_ends_when_its_input_closes_and_says_that_it_is_stopped() {
    let home = Home::new();
    let mut child = home
        .command("serve")
        .arg("--attached")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = String::new();
    BufReader::new(child.stderr.take().unwrap())
        .read_line(&mut first)
        .unwrap();
    assert!(first.starts_with("serving "), "{first}");
    assert_eq!(home.ok("status", json!({}))["state"], "running");
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
    assert_eq!(home.ok("status", json!({}))["state"], "stopped");
    for args in [&["--other"][..], &["--attached", "more"]] {
        let o = home.command("serve").args(args).output().unwrap();
        assert_eq!(o.status.code(), Some(2), "{args:?}");
    }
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
    home.fails("task.nope", json!({}), "unknown_command");
    home.fails("task.stop", json!({}), "invalid_request");
    home.fails("task.retry", json!({"task": "nope"}), "unknown_task");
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

/// A fake `spillway-env` for the local environment: one place, one session that ends when
/// `ended` appears in the home folder.
fn fake_env(home: &Path) {
    let bin = home.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let info = json!({
        "name": "local", "kind": "local", "roles": ["dev"], "runner": null, "os": null,
        "engine": "podman", "version": "0.1.0", "domain": "localhost", "url_scheme": "http",
        "limits": {"max_workspaces": 2, "ceiling": null, "max_runs": null,
                   "runs_ceiling": null, "editable": true},
        "usage": {"workspaces": 0}, "auto_update": "off", "update": null,
        "operator_set": true, "warnings": []
    });
    let repos = json!({"repositories": [{
        "project": "demo", "forge": "github.com", "dir": "/r", "remote": "github/acme/demo",
        "default_branch": "main", "key": {"fingerprint": "SHA256:x"}, "has_up_command": false,
        "min_version": null, "last_fetch": null, "isolation_required": "never"}]});
    let providers = json!({"providers": [{"provider": "acme", "configured": true}]});
    let changes = json!({"files": [{"path": "README", "added": 1, "removed": 0}]});
    let data = |value: &Value| {
        format!(
            "printf '%s\\n' '{}'",
            json!({"ok": true, "contract": 1, "data": value})
        )
    };
    let session = |state: &str, outcome: Value| {
        data(
            &json!({"state": state, "attempt": 1, "outcome": outcome, "exit_code": 0,
                     "tokens_in": 5, "tokens_out": 6}),
        )
    };
    let script = format!(
        "#!/bin/sh\nPATH=/usr/bin:/bin\nread -r request || :\n\
         printf '%s\\n' \"$request\" >> \"$HOME/calls\"\n\
         case $request in\n\
         *'\"environment.info\"'*) {info} ;;\n\
         *'\"repo.list\"'*) {repos} ;;\n\
         *'\"provider.check\"'*) {providers} ;;\n\
         *'\"workspace.up\"'*) if [ -e \"$HOME/up\" ]; then cat \"$HOME/up\"; else {up}; fi ;;\n\
         *'\"agent.start\"'*|*'\"agent.stop\"'*) {running} ;;\n\
         *'\"agent.show\"'*) if [ -e \"$HOME/ended\" ]; then {done}; else {running}; fi ;;\n\
         *'\"workspace.changes\"'*) {changes} ;;\n\
         *'\"project.definition\"'*) if [ -e \"$HOME/definition\" ]; then cat \"$HOME/definition\"; \
         else {definition}; fi ;;\n\
         *'\"project.refs\"'*) cat \"$HOME/refs\" ;;\n\
         *'\"workspace.tests-'*) {tested} ;;\n\
         *) exit 1 ;;\nesac\n",
        info = data(&info),
        repos = data(&repos),
        providers = data(&providers),
        up = data(&json!({"slug": "demo-task"})),
        running = session("running", Value::Null),
        done = session("exited", json!("done")),
        changes = data(&changes),
        definition = data(&json!({"definition": null, "lock": null})),
        tested = data(&json!({"state": "exited", "outcome": "none", "lines": []})),
    );
    let path = bin.join("spillway-env");
    executable::write_executable(&path, &script);
}

impl Home {
    /// The task, once it is in `state`.
    fn reaches(&self, id: &str, state: &str) -> Value {
        for _ in 0..200 {
            let task = self.ok("task.show", json!({ "task": id }))["task"].clone();
            if task["state"] == state {
                return task;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!(
            "not {state}: {}",
            self.ok("task.show", json!({ "task": id }))
        );
    }

    /// The journal of the attempts, once it has `count` whole lines. The end of an attempt is
    /// written after the new state of its task: reading the task does not say that it is there.
    fn journal(&self, count: usize) -> String {
        let path = self.0.path().join(".local/state/spillway/attempts.jsonl");
        let mut lines = String::new();
        for _ in 0..200 {
            lines = fs::read_to_string(&path).unwrap();
            if lines.matches('\n').count() >= count {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(lines.matches('\n').count(), count, "{lines}");
        assert_eq!(mode(&path), 0o600);
        lines
    }
}

#[test]
fn a_task_is_run_to_review_through_the_local_environment() {
    let home = Home::new();
    fake_env(home.0.path());
    let _serve = home.serve();
    home.ok(
        "project.assign",
        json!({"project": "demo", "environments": ["local"], "session_timeout_seconds": 600}),
    );
    let instructions = "$(touch /tmp/x) \u{1b}[2J \"quoted\"\nsecond line";
    let task = with("instructions", json!(instructions));
    let mut task = task;
    task["level"] = json!(1);
    let id = home.ok("task.create", task)["task"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    home.reaches(&id, "running");
    fs::write(home.0.path().join("ended"), "").unwrap();
    let done = home.reaches(&id, "review");
    assert_eq!(done["waiting_reason"], "reviewer");
    assert_eq!(done["result"]["files"][0]["path"], "README");
    assert_eq!(done["attempts"][0]["outcome"], "done");

    let calls = fs::read_to_string(home.0.path().join("calls")).unwrap();
    let start = calls
        .lines()
        .find(|l| l.contains("\"agent.start\""))
        .unwrap();
    let start: Value = serde_json::from_str(start).unwrap();
    assert_eq!(start["actor"], "orchestrator");
    assert_eq!(start["args"]["timeout_seconds"], 600);
    assert!(start["args"]["brief"]
        .as_str()
        .unwrap()
        .contains(instructions));

    let lines = home.journal(2);
    assert!(!lines.contains("second line"));

    home.ok("task.stop", json!({ "task": id }));
    home.fails("task.stop", json!({ "task": id }), "invalid_state");
    let approve = json!({"task": id, "level": 2, "by": "Jane Doe"});
    home.fails("task.approve", approve.clone(), "invalid_state");
    let (reply, _) = home.call("task.approve", "acme/free@1", approve);
    assert_eq!(reply["error"]["code"], "not_permitted");
}

/// The reviewers are off: what is tried is the last step before publication.
#[test]
fn the_workspace_starts_again_on_the_finished_work_and_a_refusal_keeps_it() {
    for refusal in [None, Some("command_not_approved")] {
        let home = Home::new();
        fake_env(home.0.path());
        let off = "languages = []\n[agents]\nreview-code = { enabled = false }\n\
                   review-security = { enabled = false }\n";
        let definition = json!({"ok": true, "contract": 1,
                                "data": {"definition": off, "lock": null}});
        fs::write(home.0.path().join("definition"), format!("{definition}\n")).unwrap();
        let _serve = home.serve();
        home.ok(
            "project.assign",
            json!({"project": "demo", "environments": ["local"]}),
        );
        let created = home.ok("task.create", with("level", json!(1)));
        let id = created["task"]["id"].as_str().unwrap();
        home.reaches(id, "running");
        if let Some(code) = refusal {
            let answer = json!({"ok": false, "contract": 1,
                                "error": {"code": code, "message": "approve it first"}});
            fs::write(home.0.path().join("up"), format!("{answer}\n")).unwrap();
        }
        fs::write(home.0.path().join("ended"), "").unwrap();
        let mut task = Value::Null;
        for _ in 0..200 {
            task = home.ok("task.show", json!({ "task": id }))["task"].clone();
            if task["waiting_reason"] == "publication" {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(task["waiting_reason"], "publication", "{task}");
        let calls = fs::read_to_string(home.0.path().join("calls")).unwrap();
        let at = |command: &str| {
            let quoted = format!("\"{command}\"");
            calls
                .lines()
                .enumerate()
                .filter(|(_, l)| l.contains(&quoted))
                .map(|(n, _)| n)
                .collect::<Vec<_>>()
        };
        let ups = at("workspace.up");
        assert_eq!(ups.len(), 2, "{calls}");
        assert!(ups[1] > *at("workspace.tests-start").last().unwrap());
        let said = task["log"].as_array().unwrap().last().unwrap()["message"].to_string();
        match refusal {
            Some(code) => assert!(said.contains(code), "{said}"),
            None => assert!(said.contains("workspace.up ran again"), "{said}"),
        }
    }
}

#[test]
fn a_rule_is_read_enabled_by_the_operator_and_shown() {
    let home = Home::new();
    fake_env(home.0.path());
    let commit = "a".repeat(40);
    let rules = "schema_version = 1\n[rules.scan]\ntitle = \"Scan\"\non = \"push\"\n\
                 agent = \"review-security\"\nlevel = 1\ninstructions = \"Look.\"\n";
    for (name, data) in [
        (
            "refs",
            json!({"project": "demo", "branches": [{"name": "main", "commit": commit}],
                   "pull_requests": [], "truncated": false}),
        ),
        (
            "definition",
            json!({"definition": null, "lock": null, "commit": commit, "rules": rules,
                   "omitted": []}),
        ),
    ] {
        let answer = json!({"ok": true, "contract": 1, "data": data});
        fs::write(home.0.path().join(name), format!("{answer}\n")).unwrap();
    }
    let _serve = home.serve();
    home.fails(
        "rule.runs",
        json!({"project": "demo", "rule": "scan"}),
        "project_not_assigned",
    );
    home.ok(
        "project.assign",
        json!({"project": "demo", "environments": ["local"]}),
    );
    let rule =
        || home.ok("rule.list", json!({"project": "demo"}))["projects"][0]["rules"][0].clone();
    for _ in 0..200 {
        if rule().is_object() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let shown = rule();
    assert_eq!(shown["action"]["agent"], "review-security");
    assert_eq!(shown["environments"][0]["enabled"], false);

    let enable = |enabled: bool| json!({"project": "demo", "rule": "scan", "environment": "local", "enabled": enabled});
    for actor in ["orchestrator", "acme/free@1"] {
        let (reply, status) = home.call("rule.enable", actor, enable(true));
        assert_eq!(
            (&reply["error"]["code"], status),
            (&json!("not_permitted"), 1)
        );
    }
    home.fails("rule.enable", json!({"project": "demo"}), "invalid_request");
    home.ok("rule.enable", enable(true));
    assert_eq!(rule()["environments"][0]["enabled"], true);
    let runs = home.ok("rule.runs", json!({"project": "demo", "rule": "scan"}));
    assert_eq!(runs["runs"], json!([]));
    let state = home.state().join("rules/demo.json");
    assert_eq!(mode(&state), 0o600);
    home.ok("rule.enable", enable(false));
    assert_eq!(rule()["environments"][0]["enabled"], false);
}

const AGENT: u32 = 54321;
const OPERATOR: u32 = 54322;

/// A remote environment with the two real accounts. Root only, since it becomes each of them;
/// everything is in a temporary folder.
struct Accounts(TempDir);

impl Accounts {
    fn new() -> Self {
        let m = Self(tempfile::tempdir().unwrap());
        for (folder, owner, mode) in [
            ("", 0, 0o755),
            ("root", 0, 0o755),
            ("root/etc", 0, 0o755),
            ("root/etc/spillway", 0, 0o755),
            ("root/var", 0, 0o755),
            ("root/var/lib", 0, 0o755),
            ("root/var/lib/spillway", 0, 0o755),
            ("root/var/lib/spillway/operator", OPERATOR, 0o755),
            ("agent", AGENT, 0o700),
            ("agent/.config", AGENT, 0o700),
            ("agent/.config/spillway", AGENT, 0o700),
            ("operator", OPERATOR, 0o700),
        ] {
            fs::create_dir_all(m.path(folder)).unwrap();
            m.give(folder, owner, mode);
        }
        let accounts = format!(
            "agent:x:{AGENT}:{AGENT}::/a:/bin/sh\n\
             spillway-operator:x:{OPERATOR}:{OPERATOR}::/o:/bin/sh\n"
        );
        m.file("root/etc/passwd", 0, 0o644, &accounts);
        let settings = "SPILLWAY_ENV_NAME=e2e\n";
        m.file("root/etc/spillway/environment.conf", 0, 0o644, settings);
        m.file("agent/.config/spillway/routing.toml", AGENT, 0o644, MATRIX);
        // The program may be in a folder only root can enter.
        fs::copy(BIN, m.path("orchestrator")).unwrap();
        m
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.0.path().join(relative)
    }

    fn give(&self, relative: &str, owner: u32, mode: u32) {
        let path = self.path(relative);
        std::os::unix::fs::chown(&path, Some(owner), Some(owner)).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn file(&self, relative: &str, owner: u32, mode: u32, text: &str) {
        fs::write(self.path(relative), text).unwrap();
        self.give(relative, owner, mode);
    }

    fn command(&self, uid: u32, arg: &str) -> Command {
        use std::os::unix::process::CommandExt;
        let home = self.path(if uid == AGENT { "agent" } else { "operator" });
        let mut c = Command::new(self.path("orchestrator"));
        c.arg(arg)
            .uid(uid)
            .gid(uid)
            .current_dir(&home)
            .env_clear()
            .env("HOME", &home)
            .env("PATH", home.join("bin"))
            .env("SPILLWAY_TEST_ROOT", self.path("root"))
            .env("SPILLWAY_TEST_TICK_MS", "50");
        c
    }

    fn ask(&self, uid: u32, name: &str, args: Value) -> Value {
        let mut child = self
            .command(uid, "rpc")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let request = json!({"contract": 1, "command": name, "actor": "operator", "args": args});
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(request.to_string().as_bytes()).unwrap();
        drop(stdin);
        serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap()
    }

    fn serve(&self) -> Serve {
        let mut serve = self
            .command(AGENT, "serve")
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut first = String::new();
        BufReader::new(serve.stderr.take().unwrap())
            .read_line(&mut first)
            .unwrap();
        assert!(first.starts_with("serving "), "{first}");
        Serve(serve)
    }
}

#[test]
#[ignore = "needs root, to become each account"]
fn only_the_operator_account_enables_a_rule_on_a_remote_environment() {
    let m = Accounts::new();
    let ask = |uid: u32, name: &str, args: Value| m.ask(uid, name, args);

    // `serve` runs nothing under the account that decides.
    let refused = m.command(OPERATOR, "serve").output().unwrap();
    assert!(String::from_utf8_lossy(&refused.stderr).contains("operator account"));

    let _serve = m.serve();
    let assigned = ask(
        AGENT,
        "project.assign",
        json!({"project": "demo", "environments": ["local"]}),
    );
    assert_eq!(assigned["ok"], true, "{assigned}");
    let switch = |uid: u32, enabled: bool| {
        let args = json!({"project": "demo", "rule": "scan", "environment": "local",
                          "enabled": enabled});
        ask(uid, "rule.enable", args)
    };
    // What `serve` takes as enabled, which moving the project gives.
    let enabled = || {
        let project = json!({"project": "demo"});
        let exported = ask(AGENT, "project.export", project);
        let back = json!({"project": "demo", "environments": ["local"]});
        assert_eq!(ask(AGENT, "project.assign", back)["ok"], true);
        exported["data"]["rules"]["scan"]["local"].is_string()
    };

    assert_eq!(switch(AGENT, true)["error"]["code"], "not_permitted");
    assert!(!enabled());
    // The state changed by hand.
    let state = "agent/.local/state/spillway/orchestrator/rules/demo.json";
    let forged = json!({"enabled": {"scan": {"local": "2999-01-01T00:00:00Z"}}});
    m.file(state, AGENT, 0o600, &forged.to_string());
    assert!(!enabled());

    assert_eq!(switch(OPERATOR, true)["ok"], true);
    assert!(enabled());
    assert_eq!(switch(AGENT, false)["ok"], true);
    assert!(!enabled());
    assert_eq!(switch(OPERATOR, true)["ok"], true);
    assert!(enabled());
    assert_eq!(switch(OPERATOR, false)["ok"], true);
    assert!(!enabled());
}

#[test]
#[ignore = "needs root, to become each account"]
fn only_the_operator_account_approves_a_level_on_a_remote_environment() {
    let m = Accounts::new();
    fake_env(&m.path("agent"));
    let _serve = m.serve();
    let assign = json!({"project": "demo", "environments": ["local"]});
    assert_eq!(m.ask(AGENT, "project.assign", assign)["ok"], true);
    let created = m.ask(AGENT, "task.create", task());
    let id = created["data"]["task"]["id"].as_str().unwrap().to_string();
    // What the scheduler says of the task, looked at again without waiting for its next turn.
    let looked = || {
        for command in ["task.stop", "task.retry"] {
            let done = m.ask(AGENT, command, json!({ "task": id }));
            assert_eq!(done["ok"], true, "{done}");
        }
        for _ in 0..200 {
            let task = m.ask(AGENT, "task.show", json!({ "task": id }))["data"]["task"].clone();
            if task["state"] == "running" || !task["waiting_reason"].is_null() {
                return task;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the task is not looked at");
    };
    let waits = || looked()["waiting_reason"] == "approval";
    let approve = |uid: u32, repo: &str| {
        let args = json!({"task": id, "repo": repo, "level": 2, "by": "operator"});
        m.ask(uid, "task.approve", args)
    };
    assert!(waits());

    let refused = approve(AGENT, "acme/demo");
    assert_eq!(refused["error"]["code"], "not_permitted", "{refused}");
    // The journal and the state changed by hand.
    let forged = json!({"v": 1, "event": "approve", "id": "forged", "at": "2999-01-01T00:00:00Z",
                        "task": id, "repo": "acme/demo", "level": 2, "by": "operator"});
    let journal = "agent/.local/state/spillway/attempts.jsonl";
    m.file(journal, AGENT, 0o600, &format!("{forged}\n"));
    let state = format!("agent/.local/state/spillway/orchestrator/tasks/{id}.json");
    let mut task: Value = serde_json::from_slice(&fs::read(m.path(&state)).unwrap()).unwrap();
    task["approval"] = json!("forged");
    m.file(&state, AGENT, 0o600, &task.to_string());
    assert!(waits());

    // Another repository, then the one of the task.
    assert_eq!(approve(OPERATOR, "acme/other")["ok"], true);
    assert!(waits());
    let given = approve(OPERATOR, "acme/demo");
    assert_eq!(given["ok"], true, "{given}");
    let running = looked();
    assert_eq!(running["state"], "running", "{running}");
    assert_eq!(running["attempts"][0]["model"], "acme/top@1");
    let journal = fs::read_to_string(m.path(journal)).unwrap();
    let approval = given["data"]["approval"]["id"].as_str().unwrap();
    // The approval, then the attempt that names it.
    assert_eq!(journal.matches(approval).count(), 2, "{journal}");
}

#[test]
fn one_project_is_stopped_and_started_while_another_works() {
    let home = Home::new();
    fake_env(home.0.path());
    let _serve = home.serve();
    let demo = json!({"project": "demo"});
    home.fails("project.stop", demo.clone(), "project_not_assigned");
    for project in ["demo", "other"] {
        home.ok(
            "project.assign",
            json!({"project": project, "environments": ["local"]}),
        );
    }
    for (command, actor) in [
        ("project.stop", "orchestrator"),
        ("project.start", "acme/free@1"),
    ] {
        let (reply, status) = home.call(command, actor, demo.clone());
        assert_eq!(
            (&reply["error"]["code"], status),
            (&json!("not_permitted"), 1)
        );
    }
    home.fails(
        "project.stop",
        json!({"project": "demo", "stop_tasks": "yes"}),
        "invalid_request",
    );
    let create = |project: &str| {
        let mut task = with("project", json!(project));
        task["level"] = json!(1);
        let made = home.ok("task.create", task);
        made["task"]["id"].as_str().unwrap().to_string()
    };
    let id = create("demo");
    home.reaches(&id, "running");
    home.fails("project.stop", demo.clone(), "tasks_running");
    let stopped = home.ok(
        "project.stop",
        json!({"project": "demo", "stop_tasks": true}),
    );
    assert_eq!(stopped["tasks"], json!([id]));
    home.reaches(&id, "waiting");

    // Created while stopped: it waits, and the other project is still looked at.
    let (kept, other) = (create("demo"), create("other"));
    for _ in 0..200 {
        let task = home.ok("task.show", json!({ "task": other }));
        if task["task"]["waiting_reason"] == "no_environment" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let shown = |id: &str| home.ok("task.show", json!({ "task": id }))["task"].clone();
    assert_eq!(shown(&other)["waiting_reason"], "no_environment");
    assert_eq!(shown(&kept)["state"], "waiting");
    assert_eq!(shown(&kept)["waiting_reason"], Value::Null);
    let status = home.ok("status", json!({}));
    assert!(status["projects"][0]["stopped_at"].is_string(), "{status}");
    assert_eq!(status["projects"][1]["stopped_at"], Value::Null);

    home.ok("project.start", demo);
    for _ in 0..200 {
        if shown(&id)["attempts"][1].is_object() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("not started again: {}", shown(&id));
}

#[test]
fn only_the_operator_lowers_a_task_that_waits_for_the_top_level() {
    let home = Home::new();
    fake_env(home.0.path());
    let _serve = home.serve();
    home.ok(
        "project.assign",
        json!({"project": "demo", "environments": ["local"]}),
    );
    let id = home.ok("task.create", task())["task"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let show = || home.ok("task.show", json!({ "task": id }))["task"].clone();
    for _ in 0..200 {
        if show()["waiting_reason"] == "approval" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(show()["waiting_reason"], "approval", "{}", show());

    let lower = json!({"task": id, "level": 1});
    for actor in ["orchestrator", "acme/free@1"] {
        let (reply, status) = home.call("task.lower-level", actor, lower.clone());
        assert_eq!(
            (&reply["error"]["code"], status),
            (&json!("not_permitted"), 1)
        );
    }
    assert_eq!(show()["level"], 2);
    home.fails(
        "task.lower-level",
        json!({"task": id, "level": 2}),
        "invalid_request",
    );
    assert_eq!(
        home.ok("task.lower-level", lower.clone())["task"]["level"],
        1
    );
    // It no longer waits for the operator: a model of its new level takes it.
    let running = home.reaches(&id, "running");
    assert_eq!(running["attempts"][0]["model"], "acme/free@1");
    home.fails("task.lower-level", lower, "invalid_state");
}

/// The machine of a remote orchestrator, with nothing on it yet. Its `ssh` reaches `dev-1` as the
/// fake environment does, and refuses a call that does not present the dedicated key.
fn remote_orchestrator() -> Home {
    let home = Home(tempfile::tempdir().unwrap());
    fake_env(home.0.path());
    let bin = home.0.path().join("bin");
    executable::write_executable(
        &bin.join("ssh"),
        r#"#!/bin/sh
PATH=/usr/bin:/bin:$HOME/bin
echo "$*" >> "$HOME/ssh-calls"
key="IdentityFile=\"$HOME/.config/spillway/orchestrator_key\""
case "$*" in
*"$key"*IdentitiesOnly=yes*"agent@dev-1 spillway-env rpc") exec spillway-env rpc ;;
esac
exit 255
"#,
    );
    std::os::unix::fs::symlink("/usr/bin/ssh-keygen", bin.join("ssh-keygen")).unwrap();
    home
}

#[test]
fn a_project_moves_to_a_remote_orchestrator_once_it_is_configured() {
    let old = Home::new();
    let list = old.0.path().join(".config/spillway/environments.toml");
    let text = fs::read_to_string(&list).unwrap().replace("vps-a", "dev-1");
    fs::write(&list, text).unwrap();
    let new = remote_orchestrator();
    let (_old, _new) = (old.serve(), new.serve());
    old.ok(
        "project.assign",
        json!({"project": "demo", "environments": ["dev-1"]}),
    );
    // Its environment is unreachable from the old one: the task waits.
    let mut task = with("level", json!(1));
    task["title"] = json!("moved");
    let id = old.ok("task.create", task)["task"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let transfer = || {
        let call = |on: &str, command: &str, args: Value| {
            let home = if on == "old" { &old } else { &new };
            let (reply, _) = home.call(command, "operator", args);
            if reply["ok"] == true {
                Ok(reply["data"].clone())
            } else {
                Err(reply["error"]["code"].to_string())
            }
        };
        spillway::moving::project(call, "old", "new", "demo")
    };

    // Not configured: the project comes back where it was, its task too.
    match transfer() {
        Err(spillway::moving::Stopped::Undone { error, back: true }) => {
            assert_eq!(error, "\"not_configured\"")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        old.ok("status", json!({}))["projects"][0]["project"],
        "demo"
    );
    assert_eq!(new.ok("status", json!({}))["projects"], json!([]));
    assert_eq!(new.ok("task.list", json!({}))["tasks"], json!([]));
    old.ok("task.show", json!({ "task": id }));

    let answer = new.ok(
        "configuration.import",
        json!({"matrix": MATRIX, "environments": [{
            "name": "dev-1", "address": "agent@dev-1", "fingerprint": "SHA256:x",
            "host_key": "spillway-dev-1 ssh-ed25519 AAAA"}]}),
    );
    assert_eq!(answer["environments"], json!(["dev-1"]));
    let key = new.0.path().join(".config/spillway/orchestrator_key");
    assert_eq!(mode(&key), 0o600);

    assert_eq!(transfer().unwrap().tasks, 1);
    assert_eq!(old.ok("status", json!({}))["projects"], json!([]));
    // The new one works on it, through its own key.
    new.reaches(&id, "running");
    let calls = fs::read_to_string(new.0.path().join("ssh-calls")).unwrap();
    assert!(calls.contains("UserKnownHostsFile="), "{calls}");
    assert!(calls.contains("StrictHostKeyChecking=yes"), "{calls}");

    // The list of the workstation is its own.
    old.fails(
        "configuration.import",
        json!({ "matrix": MATRIX }),
        "invalid_state",
    );
}
