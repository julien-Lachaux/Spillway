//! Linking GitHub and creating a project through the commands of the interface, against a fake
//! GitHub: `curl`, the keychain, `git`, `spillway-project` and `spillway-env` are fakes.
#![cfg(target_os = "linux")]

#[path = "support/github.rs"]
mod github;
#[path = "support/home.rs"]
mod home;

use std::thread;
use std::time::Duration;

use github::api;
use home::{refused, Home};
use serde_json::{json, Value};

const TOKEN: &str = "ghu_SECRETSECRET123";
const REFRESH: &str = "ghr_SECRETREFRESH123";
const PROJECT: &str = concat!(
    "[ \"$1\" != --version ] || echo 'spillway-project ",
    env!("CARGO_PKG_VERSION"),
    "'"
);
const DEVICE: &str = "SECRETDEVICE123";

fn fakes(home: &Home) {
    github::fakes(home);
    home.program(
        "git",
        "case \"$*\" in\n\
         *\" clone \"*) for last; do :; done; mkdir -p \"$last\" ;;\n\
         *\" ls-remote \"*) cat \"$HOME/git.refused\" >&2 2>/dev/null && exit 128 ;;\n\
         esac; exit 0",
    );
    home.program("ssh", "exit 0");
    home.program("spillway-project", PROJECT);
    home.write(
        "release/checksums.txt",
        &format!("{}  another-program\n", "a".repeat(64)),
    );
    env(home, "workspace.list", json!({"workspaces": []}));
    env(
        home,
        "environment.info",
        json!({"name": "local", "kind": "local", "roles": ["dev"], "runner": null, "os": null,
               "engine": "podman", "version": "9.9.9", "domain": "localhost",
               "url_scheme": "http",
               "limits": {"max_workspaces": 4, "ceiling": null, "max_runs": 1,
                          "runs_ceiling": 4, "editable": true},
               "usage": {"workspaces": 0}, "auto_update": null, "update": null,
               "operator_set": true, "warnings": []}),
    );
    home.program(
        "spillway-env",
        "if [ \"$1\" = version ]; then\n\
         echo '{\"name\":\"spillway-env\",\"version\":\"1.0.0\",\"contract_min\":1,\"contract_max\":1}'\n\
         exit; fi\n\
         request=$(cat)\n\
         printf '%s\\n' \"$request\" >> \"$HOME/requests\"\n\
         command=$(printf '%s' \"$request\" | sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
         cat \"$HOME/env/$command\" || exit 255",
    );
}

fn env(home: &Home, command: &str, data: Value) {
    let line = json!({"ok": true, "contract": 1, "data": data});
    home.write(&format!("env/{command}"), &format!("{line}\n"));
}

fn key(read: bool) -> Value {
    json!({"project": "demo", "key_title": "spillway local\u{1b}[2J",
        "public_key": "ssh-ed25519 AAAA", "fingerprint": "SHA256:deploy", "read": read})
}

#[test]
fn github_is_linked_and_a_project_created_without_the_token_leaving_the_keychain() {
    let home = Home::new();
    fakes(&home);
    let app = home.app();
    // Every answer the view gets, to look for secrets in at the end.
    let mut seen = String::new();
    let mut run = |command: &str, args: Value| {
        let done = app.dispatch(command, args);
        seen += &format!("{done:?}\n");
        done
    };

    assert_eq!(
        run("github_status", json!({})).unwrap(),
        json!({"login": null})
    );
    assert_eq!(
        refused(&app, "github_link_poll", json!({})).0,
        "no_link_pending"
    );
    // No app to link through, until the operator saves theirs.
    assert_eq!(
        run("github_app", json!({})).unwrap(),
        json!({"client_id": null, "from_variable": false})
    );
    assert_eq!(
        refused(&app, "github_link_start", json!({})).0,
        "no_github_app"
    );
    api(
        &home,
        "POST github.com/login/device/code",
        200,
        json!({"device_code": DEVICE, "user_code": "ABCD-1234", "interval": 1,
               "verification_uri": "https://github.com/login/device", "expires_in": 900}),
    );
    let saved = json!({"client_id": "Iv1.abc", "from_variable": false});
    assert_eq!(
        run("github_app_check", json!({"client_id": "Iv1.abc"})).unwrap(),
        saved
    );
    assert_eq!(run("github_app", json!({})).unwrap(), saved);
    let started = run("github_link_start", json!({})).unwrap();
    assert!(home.read("asked").contains("Iv1.abc"));
    assert_eq!(
        started,
        json!({"code": "ABCD-1234", "page": "https://github.com/login/device", "interval": 1})
    );
    // Asked too early: GitHub is not called.
    let token_call = "POST_github.com_login_oauth_access_token";
    assert_eq!(
        run("github_link_poll", json!({})).unwrap(),
        json!({"login": null})
    );
    assert!(!home.read("calls").contains(token_call));

    api(
        &home,
        "POST github.com/login/oauth/access_token",
        200,
        json!({"access_token": TOKEN, "refresh_token": REFRESH, "expires_in": 28800}),
    );
    api(
        &home,
        "GET api.github.com/user",
        200,
        json!({"login": "octo"}),
    );
    thread::sleep(Duration::from_millis(1100));
    assert_eq!(
        run("github_link_poll", json!({})).unwrap(),
        json!({"login": "octo"})
    );
    assert!(home.read("keychain").contains(TOKEN));
    assert_eq!(
        run("github_status", json!({})).unwrap(),
        json!({"login": "octo"})
    );

    for (command, args) in [
        (
            "project_create",
            json!({"environment": "local", "name": "a/b", "public": false}),
        ),
        (
            "project_create",
            json!({"environment": "local", "name": "a", "owner": "-x", "public": false}),
        ),
        (
            "project_create",
            json!({"environment": "gone", "name": "a", "public": false}),
        ),
        (
            "project_deploy",
            json!({"environment": "local", "repository": "demo"}),
        ),
    ] {
        assert_eq!(
            refused(&app, command, args).0,
            "invalid_request",
            "{command}"
        );
    }

    let new = json!({"environment": "local", "name": "demo", "public": false});
    let creation = "POST_api.github.com_user_repos";
    // The app is installed nowhere: found before anything is created.
    api(
        &home,
        "GET api.github.com/user/installations",
        200,
        json!({"installations": []}),
    );
    let error = run("project_create", new.clone()).unwrap_err();
    assert_eq!(error.code, "app_not_installed");
    assert_eq!(error.subject.as_deref(), Some("octo"));
    api(
        &home,
        "GET api.github.com/user/installations",
        200,
        json!({"installations": [
            {"id": 7, "account": {"login": "octo", "type": "User"}},
            {"id": 8, "account": {"login": "acme", "type": "Organization"}},
            {"id": 9, "account": {"login": "gone", "type": "Organization"},
             "suspended_at": "2026-12-22T10:00:00Z"},
        ]}),
    );
    assert_eq!(
        run("github_owners", json!({})).unwrap(),
        json!([{"account": "octo", "organization": false},
               {"account": "acme", "organization": true}])
    );

    // The same checks one by one, as the view shows them.
    let mut check = |name: &str| {
        run(
            "project_check",
            json!({"check": name, "environment": "local", "name": "demo", "owner": "octo"}),
        )
    };
    for (name, passed) in [
        ("tools", "good"),
        // No release key here to check a signature with.
        ("release", "unsure"),
        ("git", "good"),
        // GitHub does not say whether the app may create a repository.
        ("permission", "unsure"),
        ("environment", "good"),
    ] {
        assert_eq!(check(name).unwrap(), json!({"passed": passed}), "{name}");
    }
    home.write(
        "git.refused",
        "git@github.com: Permission denied (publickey).\n",
    );
    assert_eq!(check("git").unwrap_err().code, "git_key_missing");
    home.write(".ssh/id_ed25519", "private");
    let error = check("git").unwrap_err();
    assert_eq!(error.code, "git_key_no_public");
    assert!(error.subject.unwrap().ends_with("/.ssh/id_ed25519"));
    std::fs::remove_file(home.path(".ssh/id_ed25519")).unwrap();
    std::fs::remove_file(home.path("git.refused")).unwrap();
    assert_eq!(refused(&app, "github_trust", json!({})).0, "failed");
    api(
        &home,
        "GET api.github.com/meta",
        200,
        json!({"ssh_keys": ["ssh-ed25519 AAAAgithub"]}),
    );
    app.dispatch("github_trust", json!({})).unwrap();
    assert_eq!(
        home.read(".ssh/known_hosts"),
        "github.com ssh-ed25519 AAAAgithub\n"
    );
    home.program("spillway-project", "echo 'spillway-project 0.0.1'");
    let error = check("tools").unwrap_err();
    assert_eq!(error.code, "program_version");
    assert_eq!(error.subject.as_deref(), Some("spillway-project"));
    // The release holds nothing for this system.
    assert_eq!(
        refused(&app, "project_tool_install", json!({})).0,
        "release_no_program"
    );
    home.program("spillway-project", PROJECT);
    assert!(!home.read("calls").contains(creation));
    let both = json!({"check": "git", "environment": "local", "name": "a", "repository": "a/b"});
    assert_eq!(refused(&app, "project_check", both).0, "invalid_request");

    assert_eq!(
        run("workstation_key", json!({})).unwrap(),
        json!({"public_key": null})
    );
    home.write(".ssh/id_ed25519.pub", "ssh-ed25519 AAAA me\n");
    assert_eq!(
        run("workstation_key", json!({})).unwrap()["public_key"],
        "ssh-ed25519 AAAA me"
    );
    // The key itself is tried with the real OpenSSH, by the tests of the library.
    for (command, passphrase, code) in [
        ("workstation_key_create", json!(null), "key_exists"),
        (
            "workstation_key_create",
            json!("SECRETshort"),
            "invalid_request",
        ),
        ("workstation_key_create", json!(""), "invalid_request"),
        (
            "workstation_key_create",
            json!("SECRETlong\nSECRETlong"),
            "invalid_request",
        ),
        ("workstation_key_open", json!(null), "passphrase_required"),
        (
            "workstation_key_open",
            json!("SECRETlongenough"),
            "invalid_request",
        ),
        ("workstation_key_recover", json!(null), "invalid_request"),
    ] {
        let error = run(command, json!({"passphrase": passphrase})).unwrap_err();
        assert_eq!(error.code, code, "{command} {passphrase}");
        assert!(!format!("{error:?}").contains("SECRET"));
    }
    assert_eq!(home.read(".ssh/id_ed25519.pub"), "ssh-ed25519 AAAA me\n");

    api(
        &home,
        "POST api.github.com/user/repos",
        422,
        json!({"message": "name exists"}),
    );
    let error = run("project_create", new.clone()).unwrap_err();
    assert_eq!(error.code, "failed");
    assert!(
        error.message.contains("already be taken"),
        "{}",
        error.message
    );

    api(&home, "POST api.github.com/user/repos", 201, json!({}));
    home.write(
        "created/GET_api.github.com_repos_octo_demo",
        &json!({"permissions": {"admin": true}}).to_string(),
    );
    env(&home, "repo.prepare", key(false));
    let repository = json!({"full_name": "octo/demo", "private": true,
        "pushed_at": "2026-12-22T10:00:00Z"});
    let other = json!({"full_name": "octo/adopted", "private": false,
        "pushed_at": "2026-12-23T10:00:00Z"});
    let of = json!({"environment": "local", "repository": "octo/demo"});

    // The creation records a deployment and runs none of its steps.
    let ready = run("project_create", new).unwrap();
    assert_eq!(ready["repository"], "octo/demo");
    assert_eq!(ready["next"], "adopt");
    assert!(!home.read("requests").contains("repo."));

    // The adoption is refused: its code and its place reach the view.
    let path = "/cache/spillway-project";
    let mismatch = json!({"code": "binary_checksum_mismatch", "path": path, "message": "another."});
    home.write(
        "init",
        &json!({"ok": false, "error": {"code": "binary_checksum_mismatch",
                "message": "another.", "details": {"problems": [mismatch]}}})
        .to_string(),
    );
    home.program(
        "spillway-project",
        &format!("{PROJECT}\n[ \"$1\" = --version ] || {{ cat \"$HOME/init\"; exit 4; }}"),
    );
    let error = run("project_step", of.clone()).unwrap_err();
    assert_eq!(error.code, "binary_checksum_mismatch");
    assert_eq!(error.subject.as_deref(), Some(path));
    home.program("spillway-project", PROJECT);

    let stepped = run("project_step", of.clone()).unwrap();
    assert_eq!(stepped["next"], "key");
    // The key is to be added by hand: the same step stays the next one.
    let stepped = run("project_step", of.clone()).unwrap();
    assert_eq!(stepped["next"], "key");
    assert_eq!(stepped["key"]["public_key"], "ssh-ed25519 AAAA");
    assert!(!stepped["key"]["title"].as_str().unwrap().contains('\u{1b}'));
    assert_eq!(
        run("deployments", json!({})).unwrap(),
        json!([{"repository": "octo/demo", "environment": "local", "next": "key"}])
    );
    env(&home, "repo.prepare", key(true));
    assert_eq!(run("project_step", of.clone()).unwrap()["next"], "clone");

    // The clone fails: the deployment stays on it, and is found again.
    let failure = run("project_step", of.clone()).unwrap_err();
    assert_eq!(failure.code, "unreachable");
    assert_eq!(
        run("project_deploy", of.clone()).unwrap()["next"],
        "clone",
        "a deployment that stopped is resumed, not started over"
    );

    let clone = |write: bool| {
        env(
            &home,
            "repo.clone",
            json!({"project": "demo", "forge": "github.com", "dir": "/d",
                   "remote": "github/octo/demo", "default_branch": "main",
                   "key": {"fingerprint": "SHA256:deploy", "read": true, "write": write},
                   "has_up_command": true, "min_version": null, "last_fetch": null}),
        );
    };

    // A key added without write access is given again, and the step stays the next one.
    clone(false);
    let stepped = run("project_step", of.clone()).unwrap();
    assert_eq!(stepped["next"], "clone");
    assert_eq!(stepped["key"]["public_key"], "ssh-ed25519 AAAA");

    // Retried alone: nothing of the earlier steps is run again.
    clone(true);
    let (calls, sent) = (home.read("calls"), home.read("requests"));
    assert_eq!(
        run("project_step", of.clone()).unwrap()["next"],
        "workspace"
    );
    assert_eq!(home.read("calls"), calls, "GitHub is not asked");
    let since = home.read("requests")[sent.len()..].to_string();
    assert!(since.contains("repo.clone"), "{since}");
    assert!(!since.contains("repo.prepare"), "{since}");

    // The workspace step finds the clone on the environment.
    env(
        &home,
        "repo.list",
        json!({"repositories": [{"project": "demo", "forge": "github.com", "dir": "/d",
               "remote": "github/octo/demo", "default_branch": "main",
               "key": {"fingerprint": "SHA256:deploy"},
               "has_up_command": true, "min_version": null, "last_fetch": null}]}),
    );
    env(
        &home,
        "workspace.up",
        json!({"slug": "demo-first-workspace", "project": "demo", "branch": "first-workspace",
               "worktree": "/w", "url": "https://demo.localhost", "state": "running",
               "error": null, "containers": {"running": 1, "total": 1}, "warnings": [],
               "created_at": "2026-12-22T10:00:00Z", "created_by": "operator"}),
    );
    let stepped = run("project_step", of.clone()).unwrap();
    assert_eq!(stepped["next"], "done");
    assert_eq!(stepped["url"], "https://demo.localhost");
    assert_eq!(stepped["undecided"], json!([]));
    assert_eq!(run("deployments", json!({})).unwrap()[0]["next"], "done");
    assert_eq!(
        refused(&app, "project_step", of.clone()).0,
        "invalid_request",
        "a finished deployment has no step left"
    );
    // The repository was asked for once after the refusal.
    let creations = home.read("calls").matches(creation).count();
    assert_eq!(creations, 2);

    // The start command is to be decided: done all the same, and said.
    api(
        &home,
        "GET api.github.com/repos/octo/demo/contents/.spillway/project.toml",
        200,
        // `workspace.up = "to-be-decided"`, as GitHub gives a file.
        json!({"type": "file", "encoding": "base64", "content": "c2NoZW1hX3ZlcnNpb24gPSAxCmxhbmd1YWdlcyA9IFsiQyJdCltwcm9qZWN0XQpuYW1lID0gImRlbW8iClt3b3Jrc3BhY2VdCnVwID0gInRvLWJlLWRlY2lkZWQiCg=="}),
    );
    let started = home.read("requests").matches("workspace.up").count();
    run("project_deploy", of.clone()).unwrap();
    let mut last = json!(null);
    while last["next"] != "done" {
        last = run("project_step", of.clone()).unwrap();
    }
    assert_eq!(last["undecided"], json!(["workspace.up"]));
    assert_eq!(last["url"], json!(null));
    let requests = home.read("requests");
    assert_eq!(requests.matches("workspace.up").count(), started);

    // Deployed again from the start, then abandoned: only the list changes.
    assert_eq!(run("project_deploy", of.clone()).unwrap()["next"], "adopt");
    let (calls, sent) = (home.read("calls"), home.read("requests"));
    run("project_abandon", of.clone()).unwrap();
    assert_eq!(run("deployments", json!({})).unwrap(), json!([]));
    assert_eq!((home.read("calls"), home.read("requests")), (calls, sent));
    assert_eq!(
        refused(&app, "project_abandon", of.clone()).0,
        "invalid_request"
    );
    assert_eq!(refused(&app, "project_step", of).0, "invalid_request");

    // The repositories, and whether each has `.spillway/`: last pushed first.
    api(
        &home,
        "GET api.github.com/user/installations",
        200,
        json!({"installations": [{"id": 7, "account": {"login": "octo"}}]}),
    );
    api(
        &home,
        "GET api.github.com/user/installations/7/repositories",
        200,
        json!({"repositories": [repository, other]}),
    );
    api(
        &home,
        "GET api.github.com/repos/octo/adopted/contents/.spillway",
        200,
        json!([]),
    );
    assert_eq!(
        run("github_repositories", json!({"page": 1})).unwrap(),
        json!({"installed": true, "more": false, "repositories": [
            {"repository": "octo/adopted", "private": false, "spillway": true},
            {"repository": "octo/demo", "private": true, "spillway": false},
        ]})
    );
    assert_eq!(
        run("github_repositories", json!({"page": 2})).unwrap()["repositories"],
        json!([])
    );
    // GitHub does not say for one: it is unknown, not "no".
    api(
        &home,
        "GET api.github.com/repos/octo/demo/contents/.spillway",
        500,
        json!({"message": "boom"}),
    );
    let listed = run("github_repositories", json!({"page": 1})).unwrap();
    assert_eq!(listed["repositories"][1]["spillway"], json!(null));

    // A link GitHub no longer accepts is told apart from another failure.
    let user = "GET api.github.com/user";
    for (status, code) in [(401, "github_link_lost"), (500, "failed")] {
        api(&home, user, status, json!({"message": "no"}));
        assert_eq!(refused(&app, "github_status", json!({})).0, code);
    }

    // Unlinking erases the tokens; nothing stored is not an error.
    for _ in 0..2 {
        assert_eq!(run("github_unlink", json!({})).unwrap(), json!(null));
        assert_eq!(home.read("keychain"), "");
    }
    assert_eq!(
        run("github_status", json!({})).unwrap(),
        json!({"login": null})
    );
    assert_eq!(
        refused(&app, "github_repositories", json!({"page": 1})).0,
        "failed"
    );
    // A link waiting for its code is dropped with the unlink.
    run("github_link_start", json!({})).unwrap();
    run("github_unlink", json!({})).unwrap();
    assert_eq!(
        refused(&app, "github_link_poll", json!({})).0,
        "no_link_pending"
    );

    let shown = seen
        + &home.read("requests")
        + &home.read("state/errors.log")
        + &home.read("state/spillway/client/deployments.json");
    // What failed is kept, without its arguments.
    let log = home.read("state/errors.log");
    assert!(log.contains(" project_check git_key_missing: "), "{log}");
    assert!(!log.contains("\"environment\""), "{log}");
    for secret in [TOKEN, REFRESH, DEVICE] {
        assert!(!shown.contains(secret), "{secret}");
    }
}
