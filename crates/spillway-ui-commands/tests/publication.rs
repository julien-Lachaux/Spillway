//! Publishing a reviewed task through the commands of the interface: real Git between temporary
//! repositories; GitHub, the keychain, the environment and the orchestrator are fakes.
#![cfg(target_os = "linux")]

#[path = "support/home.rs"]
mod home;

use std::process::Command;
use std::thread;
use std::time::Duration;

use home::{refused, Home};
use serde_json::{json, Value};

const FAKE: &str = include_str!("../../spillway/ui/src/data/fake.json");
const BRANCH: &str = "task/20261223-abc";
/// The public key of the documentation of minisign.
const KEY: &str = "untrusted comment: minisign public key\n\
     RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3\n";
const PROGRAM: &str = "case \"$1\" in version)\n\
     printf '{\"name\":\"%s\",\"version\":\"1.0.0\",\"contract_min\":1,\"contract_max\":1}\\n' \"${0##*/}\"; exit ;; esac\n\
     request=$(cat)\n\
     printf '%s\\n' \"$request\" >> \"$HOME/requests\"\n\
     command=$(printf '%s' \"$request\" | sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
     cat \"$HOME/answers/$command\" || exit 255";

fn git(home: &Home, folder: &str, args: &[&str]) -> String {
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

fn answer(home: &Home, command: &str, data: Value) {
    let line = json!({"ok": true, "contract": 1, "data": data});
    home.write(&format!("answers/{command}"), &format!("{line}\n"));
}

fn github(home: &Home, status: u16, body: Value) {
    home.write("github", &format!("{body}\n{status}"));
}

fn task(home: &Home, accepted: &str, pull_request: Value) {
    let task = json!({"state": "review", "waiting_reason": "publication", "environment": "local",
        "project": "demo", "title": "A search field", "branch": BRANCH, "workspace": "demo-abc",
        "accepted": accepted, "pull_request": pull_request});
    answer(home, "task.show", json!({ "task": task }));
}

/// The environment's repository with a reviewed branch, and the forge `ssh` leads to. The commit.
fn world(home: &Home) -> String {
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
    git(home, "environment", &["init", "--quiet", "-b", BRANCH]);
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

fn checker(home: &Home, answer: &str) {
    let version = env!("CARGO_PKG_VERSION");
    home.program(
        "spillway-project",
        &format!(
            "[ \"$1\" != --version ] || {{ echo 'spillway-project {version}'; exit; }}\n{answer}"
        ),
    );
}

#[test]
fn a_task_is_published_step_by_step_and_its_pull_request_followed() {
    let home = Home::new();
    // The configuration of the machine may send GitHub's addresses elsewhere.
    std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    std::env::remove_var("GIT_CONFIG_GLOBAL");
    std::env::remove_var("GIT_CONFIG_COUNT");
    let commit = world(&home);
    let app = home.app();
    let of = json!({"orchestrator": "local", "task": "t-1"});
    let publish = json!({"orchestrator": "local", "task": "t-1", "title": "Search, by name",
        "commit": commit});
    let progress = || app.dispatch("task_publication", of.clone()).unwrap();
    assert_eq!(progress(), Value::Null);

    // The summary says that no signature can be checked here, until the operator has the key.
    task(&home, &commit, Value::Null);
    let trusted =
        || app.dispatch("task_publication_recap", of.clone()).unwrap()["release_key"].clone();
    if !std::path::Path::new("/etc/spillway/release.pub").exists() {
        assert_eq!(trusted(), json!(false));
    }
    home.write("config/spillway/release.pub", KEY);
    assert_eq!(trusted(), json!(true));

    // Another commit was reviewed since the summary was shown.
    let other = "0".repeat(40);
    task(&home, &other, Value::Null);
    checker(&home, "exit 0");
    let (code, _) = refused(&app, "task_publish", publish.clone());
    assert_eq!(code, "publication_outdated");

    // The branch is not what was reviewed any more.
    let mut shown = publish.clone();
    shown["commit"] = json!(other);
    let (code, _) = refused(&app, "task_publish", shown);
    assert_eq!(code, "publication_moved");
    assert_eq!(progress()["step"], "verify");

    // The version the project pins cannot be installed: this workstation is at fault, not the work.
    task(&home, &commit, Value::Null);
    checker(
        &home,
        "[ \"$1\" = check ] || { echo 'cannot download' >&2; exit 4; }",
    );
    let (code, _) = refused(&app, "task_publish", publish.clone());
    assert_eq!(code, "publication_check_unavailable");
    assert_eq!(progress()["failure"]["output"], json!(["cannot download"]));

    // The check before sending refuses it: its words are kept, one line each.
    task(&home, &commit, Value::Null);
    checker(
        &home,
        "[ \"$1\" = check ] || exit 0; printf 'error: a\\033[2J\\nerror: b\\n' >&2; exit 1",
    );
    let (code, _) = refused(&app, "task_publish", publish.clone());
    assert_eq!(code, "publication_check_failed");
    let stopped = progress();
    assert_eq!(stopped["step"], "push");
    let output = stopped["failure"]["output"].as_array().unwrap();
    assert_eq!((output.len(), &output[1]), (2, &json!("error: b")));
    assert!(!output[0].as_str().unwrap().contains('\u{1b}'));
    assert_eq!(git(&home, "forge", &["branch", "--list"]), "");

    // Reviewed again: what stopped it is over.
    app.dispatch("task_review", of.clone()).unwrap();
    assert_eq!(progress(), Value::Null);

    // The branch leaves, but the app may not open pull requests.
    checker(&home, "exit 0");
    github(&home, 403, json!({"message": "Resource not accessible"}));
    let (code, _) = refused(&app, "task_publish", publish.clone());
    assert_eq!(code, "github_forbidden");
    assert_eq!(progress()["step"], "pull_request");
    let pushed = git(&home, "forge", &["rev-parse", BRANCH]);
    assert_eq!(pushed, commit);

    // Again: seen from another screen while it runs, and not started twice.
    github(&home, 201, json!({"number": 7, "title": "Search, by name"}));
    thread::scope(|scope| {
        let run = scope.spawn(|| app.dispatch("task_publish", publish.clone()));
        while progress()["step"] != "push" {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(progress()["failure"], Value::Null);
        let (code, _) = refused(&app, "task_publish", publish.clone());
        assert_eq!(code, "already_running");
        assert_eq!(run.join().unwrap().unwrap(), json!(7));
    });
    assert_eq!(progress(), Value::Null);
    assert!(home.read("requests").contains("Search, by name"));

    let open = json!({"number": 7, "title": "t", "state": "open"});
    task(&home, &commit, open);
    github(&home, 200, json!({"state": "closed", "merged": false}));
    let asked = app.dispatch("task_sync", of.clone()).unwrap();
    assert_eq!(asked, json!({"number": 7, "state": "closed"}));
    assert!(home.read("requests").contains("\"state\":\"closed\""));
    app.dispatch("task_done", of.clone()).unwrap();
    assert!(home.read("requests").contains("\"done\":true"));
    github(&home, 200, json!({"state": "open", "merged": false}));
    let (code, _) = refused(&app, "task_done", of);
    assert_eq!(code, "pull_request_open");

    // While nobody looks: an open pull request is asked about, and what became of it is reported.
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let mut info = fake["environments"][0]["info"].clone();
    info["roles"] = json!(["dev", "orchestrator"]);
    answer(&home, "environment.info", info);
    let stats = fake["environments"][0]["stats"].clone();
    for (command, data) in [
        ("workspace.list", json!({"workspaces": []})),
        ("environment.stats", stats),
        ("environment.check", json!({"checks": []})),
        ("group.list", json!({"groups": []})),
        ("project.review", json!({"commands": [], "skipped": []})),
    ] {
        answer(&home, command, data);
    }
    let mut listed = fake["tasks"][0]["task"].clone();
    listed["id"] = json!("t-1");
    listed["state"] = json!("review");
    listed["pull_request"] = json!({"number": 7, "title": "t", "state": "open"});
    answer(&home, "task.list", json!({ "tasks": [&listed] }));
    let reports = || home.read("requests").matches("task.pull-request").count();
    let before = reports();
    // GitHub does not say: nothing is reported.
    github(&home, 500, json!({"message": "boom"}));
    home.app().follow_pull_requests().unwrap();
    assert_eq!(reports(), before);
    github(&home, 200, json!({"state": "closed", "merged": true}));
    let app = home.app();
    app.follow_pull_requests().unwrap();
    assert_eq!(reports(), before + 1);
    assert!(home.read("requests").contains("\"state\":\"merged\""));
    // Called at each round of the watcher, it asks again much later only.
    app.follow_pull_requests().unwrap();
    assert_eq!(reports(), before + 1);

    // A repository GitHub refuses says nothing of the next one; its rate limit does.
    answer(&home, "task.list", json!({ "tasks": [&listed, &listed] }));
    let asked = || home.read("asked").lines().count();
    for (message, requests) in [
        ("Resource not accessible by integration", 2),
        ("API rate limit exceeded for user ID 1.", 1),
    ] {
        github(&home, 403, json!({ "message": message }));
        let before = asked();
        home.app().follow_pull_requests().unwrap();
        assert_eq!(asked() - before, requests, "{message}");
    }
}
