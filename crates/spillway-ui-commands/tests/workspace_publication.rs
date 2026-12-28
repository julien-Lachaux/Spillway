//! The pull request of a workspace filled by hand, through the commands of the interface.
#![cfg(target_os = "linux")]

#[path = "support/forge.rs"]
mod forge;
#[path = "support/home.rs"]
mod home;

use forge::{answer, checker, git, github, world};
use home::{refused, Home};
use serde_json::{json, Value};

const FAKE: &str = include_str!("../../spillway/ui/src/data/fake.json");
const BRANCH: &str = "fix/login";

fn workspace(home: &Home, branch: &str) {
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let mut workspace = fake["environments"][0]["workspaces"][0].clone();
    workspace["slug"] = json!("demo-fix-login");
    workspace["project"] = json!("demo");
    workspace["branch"] = json!(branch);
    answer(home, "workspace.list", json!({ "workspaces": [workspace] }));
}

fn changes(home: &Home, commit: &str, more: Value) {
    let mut found = json!({"slug": "demo-fix-login", "commit": commit, "clean": false, "commits": 1,
        "files": [{"path": "a", "added": 4, "removed": 1}]});
    let more = more.as_object().unwrap().clone();
    found.as_object_mut().unwrap().extend(more);
    answer(home, "workspace.changes", found);
}

#[test]
fn the_branch_of_a_workspace_is_sent_and_its_pull_request_opened() {
    let home = Home::new();
    // The configuration of the machine may send GitHub's addresses elsewhere.
    std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    std::env::remove_var("GIT_CONFIG_GLOBAL");
    std::env::remove_var("GIT_CONFIG_COUNT");
    let commit = world(&home, BRANCH);
    let app = home.app();
    workspace(&home, BRANCH);
    let of = json!({"environment": "local", "slug": "demo-fix-login"});
    let publish = |commit: &str| {
        json!({"environment": "local", "slug": "demo-fix-login", "title": "Fix the login",
            "commit": commit})
    };
    let progress = || app.dispatch("workspace_publication", of.clone()).unwrap();
    let on_forge = || git(&home, "forge", &["branch", "--list"]);

    // What is about to be sent, and what is not.
    changes(
        &home,
        &commit,
        json!({"dirty_files": 2, "subject": "A\u{1b}[2J"}),
    );
    let sha = json!({"private": true, "object": {"sha": commit}});
    github(&home, 200, sha);
    let shown = app.dispatch("workspace_branch", of.clone()).unwrap();
    assert_eq!(shown["repository"], "acme/demo");
    assert_eq!(
        (&shown["base"], &shown["branch"]),
        (&json!("main"), &json!(BRANCH))
    );
    assert_eq!((&shown["commits"], &shown["added"]), (&json!(1), &json!(4)));
    assert_eq!(
        (&shown["uncommitted"], &shown["pushed"]),
        (&json!(2), &json!(true))
    );
    assert_eq!(shown["public"], false);
    assert_eq!(shown["workflows"], false);
    assert!(!shown["subject"].as_str().unwrap().contains('\u{1b}'));
    // A workflow runs as soon as the branch is sent; without the files, nobody can tell.
    let file = json!({"path": ".github/workflows/ci.yml", "added": 1, "removed": 0});
    for (files, expected) in [(json!([file]), json!(true)), (Value::Null, Value::Null)] {
        changes(&home, &commit, json!({ "files": files }));
        let shown = app.dispatch("workspace_branch", of.clone()).unwrap();
        assert_eq!(shown["workflows"], expected);
    }
    // An older `spillway-env`, and a GitHub without the branch.
    changes(&home, &commit, json!({}));
    github(&home, 404, json!({"message": "Not Found"}));
    let shown = app.dispatch("workspace_branch", of.clone()).unwrap();
    assert_eq!(
        (&shown["uncommitted"], &shown["subject"]),
        (&Value::Null, &json!(""))
    );
    assert_eq!(shown["pushed"], false);

    // Not what was shown any more.
    checker(&home, "exit 0");
    let (code, _) = refused(&app, "workspace_publish", publish(&"0".repeat(40)));
    assert_eq!(code, "publication_moved");
    assert_eq!(progress()["step"], "verify");

    // Neither a main branch, nor the work of a task, nor what is no branch.
    for (branch, expected) in [
        ("main", "invalid_state"),
        ("master", "invalid_state"),
        ("task/20261223-abc", "invalid_state"),
        ("a:refs/heads/main", "failed"),
    ] {
        workspace(&home, branch);
        let (code, _) = refused(&app, "workspace_publish", publish(&commit));
        assert_eq!(code, expected, "{branch}");
    }
    assert_eq!(on_forge(), "");
    workspace(&home, BRANCH);

    // The branch leaves, but the app may not open pull requests.
    github(&home, 403, json!({"message": "Resource not accessible"}));
    let (code, _) = refused(&app, "workspace_publish", publish(&commit));
    assert_eq!(code, "github_forbidden");
    assert_eq!(progress()["step"], "pull_request");
    assert_eq!(git(&home, "forge", &["rev-parse", BRANCH]), commit);

    // Again, once it may.
    github(&home, 201, json!({"number": 7, "title": "Fix the login"}));
    let number = app.dispatch("workspace_publish", publish(&commit)).unwrap();
    assert_eq!(number, json!(7));
    assert_eq!(progress(), Value::Null);
    assert_eq!(on_forge(), BRANCH);
    // The token stays on the workstation, and the code does not.
    assert!(!home.read("requests").contains("SECRET"));
    let left = std::fs::read_dir(home.path("state/spillway/client/publish")).unwrap();
    assert_eq!(left.count(), 0);
}
