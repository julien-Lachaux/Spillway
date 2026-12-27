//! `spillway task` and `spillway orchestrator` end to end: real Git between temporary repositories, a fake
//! GitHub (`curl`, `secret-tool`), a fake orchestrator and environment. No network.
#![cfg(target_os = "linux")]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_spillway");

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        home.program(
            "curl",
            "config=$(cat)\n\
             printf '%s\\n' \"$config\" >> \"$HOME/asked\"\n\
             case \"$config\" in\n\
             *data-binary*) printf '{\"number\":7,\"title\":\"A search field\"}\\n201' ;;\n\
             */pulls/7*) printf '{\"state\":\"closed\",\"merged\":true}\\n200' ;;\n\
             *) printf '{}\\n404' ;;\n\
             esac",
        );
        home.program("secret-tool", "cat \"$HOME/keychain\" 2>/dev/null");
        home.write("keychain", "app1:Iv1.abc:9999999999:ghu_SECRET:ghr_SECRET");
        for program in ["spillway-env", "spillway-orchestrator"] {
            home.program(
                program,
                "request=$(cat)\n\
                 printf '%s\\n' \"$request\" >> \"$HOME/requests\"\n\
                 command=$(printf '%s' \"$request\" | sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
                 cat \"$HOME/answers/$command\"",
            );
        }
        home
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.0.path().join(relative)
    }

    fn text(&self, relative: &str) -> String {
        self.path(relative).display().to_string()
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn program(&self, name: &str, body: &str) {
        let file = self.path(&format!("bin/{name}"));
        write_executable(&file, &format!("#!/bin/sh\n{body}\n"));
    }

    fn answer(&self, command: &str, data: Value) {
        let line = json!({"ok": true, "contract": 1, "data": data});
        self.write(&format!("answers/{command}"), &format!("{line}\n"));
    }

    fn git(&self, dir: &str, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(self.path(dir))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.0.path())
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    }

    /// The environment's repository with a task branch, a forge, and the operator's clone, whose
    /// GitHub address is rewritten to that forge. Returns the reviewed commit.
    fn repositories(&self) -> String {
        for folder in ["environment", "forge", "clone"] {
            fs::create_dir_all(self.path(folder)).unwrap();
        }
        self.git("forge", &["init", "--quiet", "--bare"]);
        self.git("environment", &["init", "--quiet", "--initial-branch=main"]);
        self.git(
            "environment",
            &["commit", "--quiet", "--allow-empty", "-m", "a"],
        );
        self.git(
            "environment",
            &["switch", "--quiet", "-c", "task/20261223-abc"],
        );
        self.git(
            "environment",
            &["commit", "--quiet", "--allow-empty", "-m", "b"],
        );
        self.git("clone", &["init", "--quiet", "--initial-branch=main"]);
        let remote = "git@github.com:acme/demo.git";
        self.git("clone", &["remote", "add", "origin", remote]);
        // The forge: what `ssh` would reach.
        self.program("ssh", "exec git-receive-pack \"$HOME/forge\"");
        let ssh = self.text("bin/ssh");
        self.write(
            ".gitconfig",
            &format!("[core]\n\tsshCommand = {ssh}\n[ssh]\n\tvariant = ssh\n"),
        );
        write_executable(
            &self.path("clone/.git/hooks/pre-push"),
            "#!/bin/sh\ncat > \"$HOME/hook\"\n",
        );
        self.git("environment", &["rev-parse", "HEAD"])
    }

    fn task(&self, accepted: &str, pull_request: Value) {
        self.answer(
            "task.show",
            json!({"task": {"state": "review", "waiting_reason": "publication",
                "environment": "local", "project": "demo", "title": "A search field",
                "branch": "task/20261223-abc", "accepted": accepted,
                "pull_request": pull_request}}),
        );
        self.answer(
            "repo.list",
            json!({"repositories": [{"project": "demo", "forge": "github.com",
                "dir": self.text("environment"), "remote": "github/acme/demo",
                "default_branch": "main", "key": {"fingerprint": "SHA256:x"},
                "has_up_command": false, "min_version": null, "last_fetch": null}]}),
        );
        self.answer("task.publication", json!({}));
        self.answer("task.pull-request", json!({}));
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(BIN)
            .args(args)
            .env_clear()
            .env("HOME", self.0.path())
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .stdin(Stdio::null())
            .output()
            .expect("the binary runs")
    }

    fn requests(&self) -> String {
        fs::read_to_string(self.path("requests")).unwrap_or_default()
    }
}

fn said(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn the_reviewed_commit_is_pushed_through_the_hook_and_published() {
    let home = Home::new();
    let commit = home.repositories();
    home.task(&commit, Value::Null);
    let clone = home.text("clone");
    let o = home.run(&["task", "publish", "t-1", "--clone", &clone]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert_eq!(said(&o), "pull request 7 of acme/demo\n");
    let pushed = home.git("forge", &["rev-parse", "refs/heads/task/20261223-abc"]);
    assert_eq!(pushed, commit);
    // The hook of the operator's clone saw it, and nothing was checked out there.
    let hook = fs::read_to_string(home.path("hook")).unwrap();
    assert!(hook.contains(&commit), "{hook}");
    assert!(!home.path("clone/.git/index").exists());
    assert!(home.requests().contains("\"task.publication\""));
}

/// The reviewed commit gets a lock file: there is something to check before it is sent.
fn adopted(home: &Home) -> String {
    home.repositories();
    home.write("environment/.spillway/lock.toml", "");
    home.git("environment", &["add", "--all"]);
    home.git("environment", &["commit", "--quiet", "-m", "c"]);
    home.git("environment", &["rev-parse", "HEAD"])
}

fn checker(home: &Home, answer: &str) {
    let version = env!("CARGO_PKG_VERSION");
    home.program(
        "spillway-project",
        &format!(
            "[ \"$1\" != --version ] || {{ echo 'spillway-project {version}'; exit; }}\n\
             printf '%s\\n' \"$*\" >> \"$HOME/checked\"\n{answer}"
        ),
    );
}

const TEMPORARY: &str = ".local/state/spillway/client/publish/task--20261223-abc";

#[test]
fn without_a_clone_the_commit_is_checked_then_pushed_from_a_temporary_repository() {
    let home = Home::new();
    let commit = adopted(&home);
    checker(
        &home,
        "[ \"$1\" = check ] || echo 'the signature is not checked' >&2",
    );
    home.task(&commit, Value::Null);
    let o = home.run(&["task", "publish", "t-1", "--title", "Search, by name"]);
    // What the installation of the pinned version warns about does not stop the publication.
    assert!(String::from_utf8_lossy(&o.stderr).contains("the signature is not checked"));
    assert_eq!(o.stdout, b"pull request 7 of acme/demo\n");
    let pushed = home.git("forge", &["rev-parse", "refs/heads/task/20261223-abc"]);
    assert_eq!(pushed, commit);
    let checked = fs::read_to_string(home.path("checked")).unwrap();
    let steps: Vec<_> = checked.lines().collect();
    assert_eq!(steps.len(), 2, "{checked}");
    // The version the project pins first: the check never downloads it.
    assert!(steps[0].starts_with(&format!("fetch --rev {commit}")));
    assert!(steps[1].starts_with(&format!("check --rev {commit}")));
    assert!(fs::read_to_string(home.path("asked"))
        .unwrap()
        .contains("Search, by name"));
    // Private code does not stay behind.
    assert!(!home.path(TEMPORARY).exists());
}

#[test]
fn a_refused_check_or_a_moved_branch_sends_nothing() {
    let home = Home::new();
    let commit = adopted(&home);
    checker(&home, "echo 'error: managed file modified' >&2; exit 1");
    home.task(&commit, Value::Null);
    let o = home.run(&["task", "publish", "t-1"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(said(&o).contains("managed file modified"), "{}", said(&o));

    home.task(&"0".repeat(40), Value::Null);
    let o = home.run(&["task", "publish", "t-1"]);
    assert!(said(&o).contains("moved since"), "{}", said(&o));

    assert_eq!(home.git("forge", &["branch", "--list"]), "");
    assert!(!home.requests().contains("\"task.publication\""));
    assert!(!home.path(TEMPORARY).exists());
}

#[test]
fn a_publication_that_stopped_after_the_push_is_taken_up_again() {
    let home = Home::new();
    let commit = home.repositories();
    home.task(&commit, Value::Null);
    let curl = fs::read_to_string(home.path("bin/curl")).unwrap();
    home.program(
        "curl",
        "cat > /dev/null\nprintf '{\"message\":\"Resource not accessible\"}\\n403'",
    );
    let o = home.run(&["task", "publish", "t-1"]);
    assert!(said(&o).contains("Resource not accessible"), "{}", said(&o));
    write_executable(&home.path("bin/curl"), &curl);
    let o = home.run(&["task", "publish", "t-1"]);
    assert_eq!(said(&o), "pull request 7 of acme/demo\n");
}

#[test]
fn another_review_is_asked_of_the_orchestrator() {
    let home = Home::new();
    home.answer("task.review", json!({}));
    let o = home.run(&["task", "review", "t-1"]);
    assert_eq!(said(&o), "task t-1: tested and reviewed again\n");
    assert!(home.requests().contains("\"task.review\""));
}

#[test]
fn nothing_is_pushed_when_the_branch_moved_or_the_clone_is_another() {
    let home = Home::new();
    home.repositories();
    home.task(&"0".repeat(40), Value::Null);
    let clone = home.text("clone");
    let publish = ["task", "publish", "t-1", "--clone", &clone];
    let o = home.run(&publish);
    assert!(
        said(&o).contains("moved since it was reviewed"),
        "{}",
        said(&o)
    );
    home.git(
        "clone",
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/acme/other",
        ],
    );
    let o = home.run(&publish);
    assert!(
        said(&o).contains("is not github.com/acme/demo"),
        "{}",
        said(&o)
    );
    assert!(!home.path("hook").exists());
    assert!(!home.requests().contains("\"task.publication\""));
}

#[test]
fn a_merged_pull_request_is_reported() {
    let home = Home::new();
    let commit = home.repositories();
    home.task(&commit, json!({"number": 7, "title": "t", "state": "open"}));
    let o = home.run(&["task", "sync", "t-1"]);
    assert_eq!(said(&o), "pull request 7: merged\n");
    assert!(home.requests().contains("\"state\":\"merged\""));
}

#[test]
fn a_card_is_linked_to_a_task() {
    let home = Home::new();
    home.answer("task.link", json!({}));
    let o = home.run(&[
        "task",
        "link",
        "t-1",
        "--card",
        "c-9",
        "--title",
        "- A search field",
        "--list",
        "To do",
    ]);
    assert_eq!(said(&o), "task t-1: linked to the card\n");
    let asked = home.requests();
    let request: Value = serde_json::from_str(asked.trim()).unwrap();
    assert_eq!(request["command"], "task.link");
    assert_eq!(
        request["args"],
        json!({"task": "t-1",
               "card": {"id": "c-9", "title": "- A search field", "list": "To do"}})
    );

    let o = home.run(&["task", "link", "t-1", "--card", "c-9"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(said(&o).contains("link needs --title"), "{}", said(&o));
}

#[test]
fn a_task_is_closed_as_done_only_once_github_no_longer_has_it_open() {
    let home = Home::new();
    let commit = home.repositories();
    let open = json!({"number": 7, "title": "t", "state": "open"});
    let github =
        |answer: &str| home.program("curl", &format!("cat > /dev/null\nprintf '{answer}\\n200'"));
    home.task(&commit, open);
    github(r#"{"state":"open","merged":false}"#);
    let o = home.run(&["task", "done", "t-1"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(said(&o).contains("still open"), "{}", said(&o));
    assert!(!home.requests().contains("\"task.pull-request\""));

    github(r#"{"state":"closed","merged":false}"#);
    let o = home.run(&["task", "done", "t-1"]);
    assert_eq!(said(&o), "task t-1: done, pull request 7 closed\n");
    assert!(home.requests().contains("\"done\":true"));

    // Merged in the meantime: reported as it is.
    fs::remove_file(home.path("requests")).unwrap();
    github(r#"{"state":"closed","merged":true}"#);
    let o = home.run(&["task", "done", "t-1"]);
    assert_eq!(said(&o), "task t-1: done, pull request 7 merged\n");
    assert!(!home.requests().contains("\"done\""));
}

#[test]
fn a_task_without_a_pull_request_is_not_closed_as_done() {
    let home = Home::new();
    home.task(&"0".repeat(40), Value::Null);
    let o = home.run(&["task", "done", "t-1"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(said(&o).contains("with a pull request"), "{}", said(&o));
    assert!(!home.requests().contains("\"task.pull-request\""));
}

/// A named environment `box`, reached by a fake `ssh` whose answers are in `remote/`.
fn box_environment(home: &Home) {
    home.write(
        ".config/spillway/environments.toml",
        "environments = [ { name = \"box\", address = \"dev@box\", fingerprint = \"SHA256:x\" } ]\n",
    );
    let list = home.path(".config/spillway/environments.toml");
    fs::set_permissions(list, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    home.program(
        "ssh",
        "request=$(cat)\n\
         printf 'box %s\\n' \"$request\" >> \"$HOME/requests\"\n\
         command=$(printf '%s' \"$request\" | sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
         [ -f \"$HOME/remote/$command\" ] || exit 255\n\
         cat \"$HOME/remote/$command\"",
    );
}

#[test]
fn a_project_is_assigned_once_every_other_orchestrator_was_asked() {
    let home = Home::new();
    box_environment(&home);
    home.answer("status", json!({"projects": []}));
    home.answer("project.assign", json!({}));
    home.write(
        "remote/status",
        &format!(
            "{}\n",
            json!({"ok": true, "contract": 1, "data": {"projects": [{"project": "other"}]}})
        ),
    );
    let o = home.run(&[
        "orchestrator",
        "assign",
        "demo",
        "box",
        "local",
        "--max-attempts",
        "3",
        "--session-timeout",
        "600",
    ]);
    assert_eq!(
        said(&o),
        "demo: managed by the orchestrator of local, tasks on box, local\n"
    );
    let asked = home.requests();
    let assign = asked
        .lines()
        .find(|l| l.contains("project.assign"))
        .unwrap();
    let request: Value = serde_json::from_str(assign).unwrap();
    assert_eq!(
        request["args"],
        json!({"project": "demo", "environments": ["box", "local"],
               "max_attempts": 3, "session_timeout_seconds": 600})
    );
}

#[test]
fn a_project_is_not_assigned_when_another_has_it_or_cannot_be_asked() {
    let home = Home::new();
    box_environment(&home);
    home.answer("status", json!({"projects": []}));
    home.answer("project.assign", json!({}));
    let assign = ["orchestrator", "assign", "demo", "local"];

    // `box` answers nothing, and nothing says it is not an orchestrator.
    let o = home.run(&assign);
    assert_eq!(o.status.code(), Some(4), "{}", said(&o));
    assert!(said(&o).contains("cannot check that box"), "{}", said(&o));

    home.write(
        "remote/status",
        &format!(
            "{}\n",
            json!({"ok": true, "contract": 1, "data": {"projects": [{"project": "demo"}]}})
        ),
    );
    let o = home.run(&assign);
    assert_eq!(o.status.code(), Some(1));
    assert!(said(&o).contains("box already manages"), "{}", said(&o));
    assert!(!home.requests().contains("project.assign"));

    // A misspelt environment is refused before anything is asked.
    let o = home.run(&["orchestrator", "assign", "demo", "bxo"]);
    assert!(
        said(&o).contains("unknown environment 'bxo'"),
        "{}",
        said(&o)
    );
}

fn status_of(projects: Value) -> Value {
    json!({"state": "running", "since": "2026-12-24T08:00:00Z", "projects": projects,
           "tasks": {}, "warnings": []})
}

#[test]
fn status_lists_what_every_orchestrator_manages_and_changes_nothing() {
    let home = Home::new();
    box_environment(&home);
    home.answer("status", status_of(json!([])));
    home.write(
        "remote/status",
        &format!(
            "{}\n",
            json!({"ok": true, "contract": 1, "data": status_of(json!([{"project": "demo",
                "environments": ["box", "local"], "assigned_at": "2026-12-23T10:00:00Z"}]))})
        ),
    );
    let o = home.run(&["orchestrator", "status"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    let text = String::from_utf8_lossy(&o.stdout);
    let rows: Vec<Vec<&str>> = text
        .lines()
        .map(|l| l.split_whitespace().collect())
        .collect();
    assert_eq!(rows[1], ["local", "running", "-", "-", "-"], "{text}");
    assert_eq!(
        rows[2],
        [
            "box",
            "running",
            "demo",
            "box,local",
            "2026-12-23T10:00:00Z"
        ],
        "{text}"
    );

    let o = home.run(&["orchestrator", "status", "--orchestrator", "box", "--json"]);
    let out: Value = serde_json::from_slice(&o.stdout).unwrap();
    let asked = out["orchestrators"].as_array().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["projects"][0]["project"], "demo");
    for request in home.requests().lines() {
        assert!(request.contains("\"command\":\"status\""), "{request}");
    }
}

#[test]
fn status_says_which_orchestrator_cannot_be_read() {
    let home = Home::new();
    box_environment(&home);
    home.answer("status", status_of(json!([])));

    // `box` answers nothing, and nothing says it is not an orchestrator.
    let o = home.run(&["orchestrator", "status"]);
    assert_eq!(o.status.code(), Some(0), "{}", said(&o));
    assert!(
        said(&o).contains("spillway: box: unreachable"),
        "{}",
        said(&o)
    );

    let o = home.run(&["orchestrator", "status", "--orchestrator", "box"]);
    assert_eq!(o.status.code(), Some(4), "{}", said(&o));

    let o = home.run(&["orchestrator", "status", "--max-attempts", "2"]);
    assert_eq!(o.status.code(), Some(2), "{}", said(&o));
}

#[test]
fn a_project_is_stopped_and_started_alone() {
    let home = Home::new();
    home.answer("project.stop", json!({"project": "demo", "tasks": ["t1"]}));
    home.answer("project.start", json!({"project": "demo"}));
    let o = home.run(&["orchestrator", "stop", "demo", "--stop-tasks"]);
    assert_eq!(
        said(&o),
        "demo: stopped on local, 1 task(s) at work put back to waiting\n"
    );
    let o = home.run(&["orchestrator", "start", "demo"]);
    assert_eq!(said(&o), "demo: started on local\n");
    let asked = home.requests();
    let sent: Vec<Value> = asked
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(
        sent[0]["args"],
        json!({"project": "demo", "stop_tasks": true})
    );
    assert_eq!(sent[1]["args"], json!({"project": "demo"}));

    // Nothing is stopped in passing: the refusal says how to agree.
    home.write(
        "answers/project.stop",
        "{\"ok\":false,\"contract\":1,\"error\":{\"code\":\"tasks_running\",\"message\":\"1 at work\"}}\n",
    );
    let o = home.run(&["orchestrator", "stop", "demo"]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(
        said(&o).contains("(tasks_running); --stop-tasks"),
        "{}",
        said(&o)
    );

    let o = home.run(&["orchestrator", "start", "demo", "--stop-tasks"]);
    assert_eq!(o.status.code(), Some(2), "{}", said(&o));
}

#[test]
fn status_shows_a_project_stopped_alone() {
    let home = Home::new();
    let of = |name: &str, stopped: Value| {
        json!({"project": name, "environments": ["local"],
               "assigned_at": "2026-12-23T10:00:00Z", "stopped_at": stopped})
    };
    home.answer(
        "status",
        status_of(json!([
            of("demo", json!("2026-12-24T09:00:00Z")),
            of("other", Value::Null)
        ])),
    );
    let o = home.run(&["orchestrator", "status"]);
    let text = said(&o);
    let states: Vec<_> = text
        .lines()
        .skip(1)
        .map(|l| l.split_whitespace().nth(1).unwrap())
        .collect();
    assert_eq!(states, ["stopped", "running"], "{text}");
}

#[test]
fn a_refusal_of_the_orchestrator_is_shown_with_its_code() {
    let home = Home::new();
    home.answer("status", json!({"projects": []}));
    home.write(
        "answers/project.assign",
        "{\"ok\":false,\"contract\":1,\"error\":{\"code\":\"project_already_assigned\",\"message\":\"taken\"}}\n",
    );
    let o = home.run(&["orchestrator", "assign", "demo", "local"]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));
    assert!(
        said(&o).contains("taken (project_already_assigned)"),
        "{}",
        said(&o)
    );
}

#[test]
fn an_agent_may_not_assign_or_close() {
    let home = Home::new();
    for args in [
        &["orchestrator", "assign", "demo", "local"][..],
        &["task", "done", "t-1"],
    ] {
        let o = Command::new(BIN)
            .args(args)
            .env_clear()
            .env("HOME", home.0.path())
            .env("SPILLWAY_MODEL", "opus")
            .output()
            .unwrap();
        assert!(said(&o).contains("only the operator"), "{}", said(&o));
    }
    assert_eq!(home.requests(), "");
}

#[test]
fn a_project_moves_and_comes_back_when_the_new_orchestrator_refuses() {
    let home = Home::new();
    home.write(
        ".config/spillway/environments.toml",
        "environments = [ { name = \"box\", address = \"dev@box\", fingerprint = \"SHA256:x\" } ]\n",
    );
    let list = home.path(".config/spillway/environments.toml");
    fs::set_permissions(list, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    // The remote orchestrator: its answers are in `remote/`.
    home.program(
        "ssh",
        "request=$(cat)\n\
         printf 'box %s\\n' \"$request\" >> \"$HOME/requests\"\n\
         command=$(printf '%s' \"$request\" | sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
         cat \"$HOME/remote/$command\"\n\
         grep -q '\"ok\":true' \"$HOME/remote/$command\"",
    );
    let remote = |command: &str, data: Value| {
        let line = json!({"ok": true, "contract": 1, "data": data});
        home.write(&format!("remote/{command}"), &format!("{line}\n"));
    };
    home.answer("status", json!({"projects": [{"project": "demo"}]}));
    home.answer(
        "project.export",
        json!({"environments": ["box"], "max_attempts": null,
               "session_timeout_seconds": null, "tasks": [{"id": "t-1"}],
               "rules": {"scan": {"box": "2026-12-26T10:00:00Z"}}}),
    );
    home.answer("project.release", json!({}));
    home.answer("project.assign", json!({}));
    remote("status", json!({"projects": []}));
    remote("project.import", json!({}));
    remote("project.assign", json!({}));
    let run = || home.run(&["task", "move", "demo", "--from", "local", "--to", "box"]);
    let o = run();
    assert_eq!(
        said(&o),
        "demo: 1 tasks moved to box\n\
         Its rules are off there, enable them again: scan\n"
    );
    assert!(!fs::read_to_string(home.0.path().join("requests"))
        .unwrap()
        .contains("\"rules\""));
    let asked = home.requests();
    assert!(asked.contains("project.release"), "{asked}");

    fs::remove_file(home.path("requests")).unwrap();
    home.write(
        "remote/project.assign",
        "{\"ok\":false,\"contract\":1,\"error\":{\"code\":\"invalid_request\",\"message\":\"no\",\"details\":{}}}\n",
    );
    let o = run();
    assert!(said(&o).contains("stays where it was"), "{}", said(&o));
    let asked = home.requests();
    // The tasks it imported are removed from the new one only.
    let released: Vec<&str> = asked
        .lines()
        .filter(|l| l.contains("project.release"))
        .collect();
    assert_eq!(released.len(), 1, "{asked}");
    assert!(released[0].starts_with("box "), "{asked}");
    // Assigned to the old one again.
    assert!(asked
        .lines()
        .any(|l| !l.starts_with("box ") && l.contains("project.assign")));
}

#[test]
fn a_remote_orchestrator_gets_the_matrix_and_the_chosen_environments_only() {
    let home = Home::new();
    box_environment(&home);
    let matrix = include_str!("../../spillway-routing/examples/routing.toml");
    home.write(".config/spillway/routing.toml", matrix);
    let host_key = "spillway-box ssh-ed25519 AAAA\n";
    home.write(".config/spillway/known_hosts.d/box", host_key);
    let answer = |key: &str| {
        let data = json!({"environments": ["box"], "public_key": key});
        let line = json!({"ok": true, "contract": 1, "data": data});
        home.write("remote/configuration.import", &format!("{line}\n"));
    };
    answer("ssh-ed25519 AAAAkey");
    let manages = |projects: Value| {
        let line = json!({"ok": true, "contract": 1, "data": {"projects": projects}});
        home.write("remote/status", &format!("{line}\n"));
    };
    let managed = |name: &str| {
        json!([{"project": name, "environments": ["box"],
                "assigned_at": "2026-12-26T10:00:00Z"}])
    };
    manages(managed("demo"));
    let o = home.run(&[
        "orchestrator",
        "configure",
        "box",
        "box",
        "--projects",
        "example-public-project",
    ]);
    let text = said(&o);
    assert_eq!(o.status.code(), Some(0), "{text}");
    assert!(
        text.contains("/orchestrator-clients/box.pub, then run 'bootstrap.sh keys'")
            && text.ends_with("\n# projects: demo example-public-project\nssh-ed25519 AAAAkey\n"),
        "{text}"
    );
    let asked = home.requests();
    let sent = asked
        .lines()
        .find(|l| l.contains("configuration.import"))
        .and_then(|l| l.strip_prefix("box "))
        .unwrap();
    let request: Value = serde_json::from_str(sent).unwrap();
    assert_eq!(request["actor"], "operator");
    let sent = request["args"]["matrix"].as_str().unwrap();
    assert!(sent.contains("[projects.example-public-project]"), "{sent}");
    assert!(!sent.contains("example-project"), "{sent}");
    assert_eq!(
        request["args"],
        json!({"matrix": sent, "environments": [{"name": "box", "address": "dev@box",
               "fingerprint": "SHA256:x", "host_key": host_key}]})
    );
    // Nothing of the operator's GitHub access.
    assert!(!asked.contains("SECRET"), "{asked}");

    // What comes back is to be pasted as root.
    answer("ssh-ed25519 AAAA\nssh-ed25519 BBBB");
    let o = home.run(&["orchestrator", "configure", "box"]);
    assert_eq!(o.status.code(), Some(1), "{}", said(&o));

    // Nor may a project name add anything to that line.
    answer("ssh-ed25519 AAAAkey");
    for projects in [managed("a\" ssh-ed25519 BBBB"), json!([])] {
        manages(projects);
        let o = home.run(&["orchestrator", "configure", "box"]);
        assert_eq!(o.status.code(), Some(2), "{}", said(&o));
    }
    manages(managed("demo"));

    fs::remove_file(home.path("requests")).unwrap();
    for args in [&["local"][..], &["box", "local"], &["box", "bxo"]] {
        let o = home.run(&[&["orchestrator", "configure"], args].concat());
        assert!(!o.status.success(), "{args:?}");
    }
    home.write(".config/spillway/routing.toml", "format = 1");
    let o = home.run(&["orchestrator", "configure", "box"]);
    assert!(said(&o).contains("the matrix is refused"), "{}", said(&o));
    assert!(!home.path("requests").exists());
}

#[test]
fn a_project_working_on_local_does_not_move() {
    let home = Home::new();
    box_environment(&home);
    let projects = json!([{"project": "demo", "environments": ["box", "local"]}]);
    home.answer("status", json!({ "projects": projects }));
    let o = home.run(&["task", "move", "demo", "--from", "local", "--to", "box"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(said(&o).contains("nothing was moved"), "{}", said(&o));
    assert!(!home.requests().contains("project.export"));
}
