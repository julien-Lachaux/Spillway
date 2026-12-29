//! What GitHub has of the branches of the workspaces, through the command of the interface. GitHub,
//! the keychain and the environment are fakes.
#![cfg(target_os = "linux")]

#[path = "support/github.rs"]
mod github;
#[path = "support/home.rs"]
mod home;

use github::{api, fakes};
use home::{refused, Home};
use serde_json::{json, Value};

const FAKE: &str = include_str!("../../spillway/ui/src/data/fake.json");

fn answer(home: &Home, command: &str, data: Value) {
    let line = json!({"ok": true, "contract": 1, "data": data});
    home.write(&format!("answers/{command}"), &format!("{line}\n"));
}

fn repository(project: &str, remote: &str) -> Value {
    json!({"project": project, "forge": "github.com", "dir": "/r", "remote": remote,
        "default_branch": "main", "key": {"fingerprint": "SHA256:x"}, "has_up_command": false,
        "min_version": null, "last_fetch": null})
}

/// An environment with a workspace in each project, by its branch.
fn world(home: &Home) {
    fakes(home);
    home.write("keychain", "app1:Iv1.abc:9999999999:ghu_SECRET:ghr_SECRET");
    home.program(
        "spillway-env",
        "case \"$1\" in version)\n\
         printf '{\"name\":\"spillway-env\",\"version\":\"1.0.0\",\"contract_min\":1,\"contract_max\":1}\\n'; exit ;; esac\n\
         command=$(sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
         cat \"$HOME/answers/$command\" || exit 255",
    );
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let local = &fake["environments"][0];
    let mut repositories = Vec::new();
    let mut workspaces = Vec::new();
    for (project, forge, branch) in [
        ("open", "github", "feat/a&b"),
        ("merged", "github", "fix"),
        ("new", "github", "fix"),
        ("refused", "github", "fix"),
        ("elsewhere", "gitlab", "fix"),
    ] {
        repositories.push(repository(project, &format!("{forge}/acme/{project}")));
        let mut workspace = local["workspaces"][0].clone();
        workspace["slug"] = json!(format!("{project}-1"));
        workspace["project"] = json!(project);
        workspace["branch"] = json!(branch);
        workspaces.push(workspace);
    }
    for (command, data) in [
        ("environment.info", local["info"].clone()),
        ("environment.stats", local["stats"].clone()),
        ("environment.check", json!({"checks": []})),
        ("group.list", json!({"groups": []})),
        ("project.review", json!({"commands": [], "skipped": []})),
        ("repo.list", json!({ "repositories": repositories })),
        ("workspace.list", json!({ "workspaces": workspaces })),
    ] {
        answer(home, command, data);
    }
}

fn pull(number: u64, state: &str, merged_at: Value) -> Value {
    json!({"number": number, "title": "A change", "state": state, "draft": false,
        "merged_at": merged_at, "head": {"sha": "abc"}})
}

#[test]
fn each_workspace_has_its_branch_and_its_pull_request() {
    let home = Home::new();
    world(&home);
    let at = json!("2026-01-01T00:00:00Z");
    let pulls = |project: &str| format!("GET api.github.com/repos/acme/{project}/pulls");
    let branch =
        |project: &str| format!("GET api.github.com/repos/acme/{project}/git/ref/heads/fix");
    // The open one, though another was closed since.
    let listed = json!([pull(3, "closed", Value::Null), pull(2, "open", Value::Null)]);
    api(&home, &pulls("open"), 200, listed);
    let listed = json!([
        pull(9, "closed", at.clone()),
        pull(8, "closed", Value::Null)
    ]);
    api(&home, &pulls("merged"), 200, listed);
    api(&home, &pulls("new"), 200, json!([]));
    api(
        &home,
        &branch("new"),
        200,
        json!({"object": {"sha": "abc"}}),
    );
    let no = json!({"message": "Resource not accessible by integration"});
    api(&home, &pulls("refused"), 403, no);

    let ask = || {
        home.app()
            .dispatch("workspaces_on_github", json!({}))
            .unwrap()
    };
    let request = |number: u64, state: &str| json!({"number": number, "title": "A change", "state": state, "commit": "abc"});
    assert_eq!(
        ask(),
        json!({
            "local/open-1": {"branch": true, "pull_request": request(2, "open")},
            // Erased from GitHub after the merge.
            "local/merged-1": {"branch": false, "pull_request": request(9, "merged")},
            "local/new-1": {"branch": true, "pull_request": null},
        })
    );
    // The name of a branch adds nothing to the question.
    let asked = home.read("asked");
    assert!(asked.contains("head=acme:feat/a%26b&per_page"), "{asked}");

    // Kept for a while, unless the operator asks or did something.
    let app = home.app();
    let calls = |args: Value| {
        let before = home.read("calls").lines().count();
        app.dispatch("workspaces_on_github", args).unwrap();
        home.read("calls").lines().count() - before
    };
    assert_ne!(calls(json!({})), 0);
    assert_eq!(calls(json!({"fresh": false})), 0);
    assert_ne!(calls(json!({"fresh": true})), 0);

    // Not known, which is no failure: the view asks at each of its readings.
    let limit = json!({"message": "API rate limit exceeded for user ID 1."});
    api(&home, &pulls("refused"), 403, limit);
    assert_eq!(ask(), Value::Null);
    home.write("keychain", "");
    let before = home.read("calls");
    assert_eq!(ask(), Value::Null);
    assert_eq!(home.read("calls"), before);
    assert_eq!(home.read("state/errors.log"), "");
    let (code, _) = refused(
        &home.app(),
        "workspaces_on_github",
        json!({"environment": "local"}),
    );
    assert_eq!(code, "invalid_request");
}
