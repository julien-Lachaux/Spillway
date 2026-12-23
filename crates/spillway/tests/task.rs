//! `spillway task publish` and `sync` end to end: real Git between temporary repositories, a fake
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
