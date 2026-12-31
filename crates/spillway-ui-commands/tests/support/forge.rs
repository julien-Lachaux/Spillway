//! An environment with one branch, and the forge `ssh` leads to: real Git between temporary
//! repositories; GitHub, the keychain and the environment are fakes.

use std::process::Command;

use serde_json::{json, Value};

use crate::home::Home;

const PROGRAM: &str = "case \"$1\" in version)\n\
     printf '{\"name\":\"%s\",\"version\":\"1.0.0\",\"contract_min\":1,\"contract_max\":1}\\n' \"${0##*/}\"; exit ;; esac\n\
     request=$(cat)\n\
     printf '%s\\n' \"$request\" >> \"$HOME/requests\"\n\
     command=$(printf '%s' \"$request\" | sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
     cat \"$HOME/answers/$command\" || exit 255";

pub fn git(home: &Home, folder: &str, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(home.path(folder))
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

pub fn answer(home: &Home, command: &str, data: Value) {
    let line = json!({"ok": true, "contract": 1, "data": data});
    home.write(&format!("answers/{command}"), &format!("{line}\n"));
}

pub fn github(home: &Home, status: u16, body: Value) {
    home.write("github", &format!("{body}\n{status}"));
}

/// The environment's repository with a reviewed branch, and the forge `ssh` leads to. The commit.
pub fn world(home: &Home, branch: &str) -> String {
    home.program("spillway-env", PROGRAM);
    home.program("spillway-orchestrator", PROGRAM);
    home.program("secret-tool", "cat \"$HOME/keychain\" 2>/dev/null");
    home.program(
        "curl",
        "cat > /dev/null; echo >> \"$HOME/asked\"; printf '%s' \"$(cat \"$HOME/github\")\"",
    );
    home.write("keychain", "app1:Iv1.abc:9999999999:ghu_SECRET:ghr_SECRET");
    home.program("ssh", "sleep 0.3; exec git-receive-pack \"$HOME/forge\"");
    home.write("forge/.keep", "");
    git(home, "forge", &["init", "--quiet", "--bare"]);
    home.write("environment/.spillway/lock.toml", "");
    git(home, "environment", &["init", "--quiet", "-b", branch]);
    git(home, "environment", &["add", "--all"]);
    git(home, "environment", &["commit", "--quiet", "-m", "a"]);
    answer(
        home,
        "repo.list",
        json!({"repositories": [{"project": "demo", "forge": "github.com",
            "dir": home.path("environment"), "remote": "github/acme/demo",
            "default_branch": "main", "key": {"fingerprint": "SHA256:x"},
            "has_up_command": false, "min_version": null, "last_fetch": null}]}),
    );
    for command in ["task.publication", "task.pull-request", "task.review"] {
        answer(home, command, json!({}));
    }
    git(home, "environment", &["rev-parse", "HEAD"])
}

pub fn checker(home: &Home, answer: &str) {
    let version = env!("CARGO_PKG_VERSION");
    home.program(
        "spillway-project",
        &format!(
            "[ \"$1\" != --version ] || {{ echo 'spillway-project {version}'; exit; }}\n{answer}"
        ),
    );
}
