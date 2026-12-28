//! Removing a workspace whose work is merged, through the command of the interface: it goes only
//! when GitHub and the environment, asked at that moment, say that nothing would be lost. GitHub,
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
const PULLS: &str = "GET api.github.com/repos/acme/demo-site/pulls";

fn answer(home: &Home, command: &str, data: Value) {
    let line = json!({"ok": true, "contract": 1, "data": data});
    home.write(&format!("answers/{command}"), &format!("{line}\n"));
}

fn pull(state: &str, merged_at: Value) -> Value {
    json!([{"number": 9, "title": "A change", "state": state, "draft": false,
        "merged_at": merged_at, "head": {"sha": "abc"}}])
}

fn changes(home: &Home, commit: &str, clean: bool) {
    let data = json!({"slug": "a", "commit": commit, "clean": clean, "commits": 0, "files": []});
    answer(home, "workspace.changes", data);
}

fn repository(home: &Home, remote: &str) {
    let data = json!({"project": "demo-site", "forge": "github.com", "dir": "/r", "remote": remote,
        "default_branch": "develop", "key": {"fingerprint": "SHA256:x"}, "has_up_command": false,
        "min_version": null, "last_fetch": null});
    answer(home, "repo.list", json!({ "repositories": [data] }));
}

#[test]
fn only_what_is_wholly_merged_is_removed() {
    let home = Home::new();
    fakes(&home);
    home.write("keychain", "app1:Iv1.abc:9999999999:ghu_SECRET:ghr_SECRET");
    home.program(
        "spillway-env",
        "case \"$1\" in version)\n\
         printf '{\"name\":\"spillway-env\",\"version\":\"1.0.0\",\"contract_min\":1,\"contract_max\":1}\\n'; exit ;; esac\n\
         request=$(cat)\n\
         printf '%s\\n' \"$request\" >> \"$HOME/requests\"\n\
         command=$(printf '%s' \"$request\" | sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
         cat \"$HOME/answers/$command\" || exit 255",
    );
    let fake: Value = serde_json::from_str(FAKE).unwrap();
    let workspace = fake["environments"][0]["workspaces"][0].clone();
    assert_eq!(workspace["project"], "demo-site");
    answer(&home, "workspace.show", workspace);
    answer(&home, "workspace.down", json!({}));
    repository(&home, "github/acme/demo-site");
    changes(&home, "abc", true);
    let merged = || pull("closed", json!("2026-01-01T00:00:00Z"));
    api(&home, PULLS, 200, merged());

    let app = home.app();
    let args = json!({"environment": "local", "slug": "a"});
    let code = || refused(&app, "workspace_down_merged", args.clone()).0;

    changes(&home, "def", true);
    assert_eq!(code(), "not_all_merged");
    changes(&home, "abc", false);
    assert_eq!(code(), "worktree_dirty");
    changes(&home, "abc", true);

    for not_merged in [
        pull("open", Value::Null),
        pull("closed", Value::Null),
        json!([]),
    ] {
        api(&home, PULLS, 200, not_merged);
        assert_eq!(code(), "not_merged");
    }
    let limit = json!({"message": "API rate limit exceeded for user ID 1."});
    api(&home, PULLS, 403, limit);
    code();
    api(&home, PULLS, 200, merged());

    home.write("answers/workspace.changes", "");
    code();
    changes(&home, "abc", true);
    repository(&home, "gitlab/acme/demo-site");
    assert_eq!(code(), "not_on_github");
    answer(&home, "repo.list", json!({"repositories": []}));
    assert_eq!(code(), "unknown_repo");
    repository(&home, "github/acme/demo-site");
    std::fs::remove_file(home.path("keychain")).unwrap();
    assert_eq!(code(), "github_not_linked");
    home.write("keychain", "app1:Iv1.abc:9999999999:ghu_SECRET:ghr_SECRET");

    // The view cannot ask for more than this workspace.
    let forced = json!({"environment": "local", "slug": "a", "force": true});
    let (forced, _) = refused(&app, "workspace_down_merged", forced);
    assert_eq!(forced, "invalid_request");
    let requests = home.read("requests");
    assert!(!requests.contains("workspace.down"), "{requests}");

    app.dispatch("workspace_down_merged", args.clone()).unwrap();
    let requests = home.read("requests");
    let of = |command: &str| {
        let name = format!("\"{command}\"");
        let last = requests.lines().rfind(|l| l.contains(&name)).unwrap();
        serde_json::from_str::<Value>(last).unwrap()["args"].clone()
    };
    assert_eq!(of("workspace.down"), json!({"slug": "a"}));
    // What the forge has is compared with the repository's own branch.
    assert_eq!(
        of("workspace.changes"),
        json!({"slug": "a", "base": "develop"})
    );
}
