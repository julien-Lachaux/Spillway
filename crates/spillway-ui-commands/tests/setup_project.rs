//! Linking GitHub and creating a project through the commands of the interface, against a fake
//! GitHub: `curl`, the keychain, `git`, `spillway-project` and `spillway-env` are fakes.
#![cfg(target_os = "linux")]

#[path = "support/home.rs"]
mod home;

use std::thread;
use std::time::Duration;

use home::{refused, Home};
use serde_json::{json, Value};

const TOKEN: &str = "ghu_SECRETSECRET123";
const REFRESH: &str = "ghr_SECRETREFRESH123";
const DEVICE: &str = "SECRETDEVICE123";

fn fakes(home: &Home) {
    home.program(
        "curl",
        "config=$(cat)\n\
         url=$(printf '%s\\n' \"$config\" | sed -n 's/^url = \"https:\\/\\/\\(.*\\)\"$/\\1/p')\n\
         method=GET\n\
         case \"$config\" in *data-binary*) method=POST ;; esac\n\
         name=$(printf '%s %s' \"$method\" \"${url%%\\?*}\" | tr ' /' '__')\n\
         printf '%s\\n' \"$name\" >> \"$HOME/calls\"\n\
         printf '%s\\n' \"$config\" >> \"$HOME/asked\"\n\
         if [ -f \"$HOME/github/$name\" ]; then\n\
         cat \"$HOME/github/$name\"; printf '\\n'\n\
         cat \"$HOME/github/$name.status\" 2>/dev/null || printf 200\n\
         else printf '{\"message\":\"Not Found\"}\\n404'; fi",
    );
    home.program(
        "secret-tool",
        "case \"$1\" in\n\
         store) cat > \"$HOME/keychain\" ;;\n\
         lookup) cat \"$HOME/keychain\" 2>/dev/null ;;\n\
         clear) rm -f \"$HOME/keychain\" ;;\n\
         esac",
    );
    home.program(
        "git",
        "case \"$*\" in *\" clone \"*) for last; do :; done; mkdir -p \"$last\" ;; esac",
    );
    home.program("spillway-project", "true");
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

fn api(home: &Home, call: &str, status: u16, body: Value) {
    let name = call.replace([' ', '/'], "_");
    home.write(&format!("github/{name}"), &body.to_string());
    home.write(&format!("github/{name}.status"), &status.to_string());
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
    assert_eq!(
        refused(&app, "github_app_save", json!({"client_id": "a b"})).0,
        "invalid_request"
    );
    let saved = json!({"client_id": "Iv1.abc", "from_variable": false});
    assert_eq!(
        run("github_app_save", json!({"client_id": "Iv1.abc"})).unwrap(),
        saved
    );
    assert_eq!(run("github_app", json!({})).unwrap(), saved);

    api(
        &home,
        "POST github.com/login/device/code",
        200,
        json!({"device_code": DEVICE, "user_code": "ABCD-1234", "interval": 1,
               "verification_uri": "https://github.com/login/device", "expires_in": 900}),
    );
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

    api(
        &home,
        "POST api.github.com/user/repos",
        422,
        json!({"message": "name exists"}),
    );
    let new = json!({"environment": "local", "name": "demo", "public": false});
    let error = run("project_create", new.clone()).unwrap_err();
    assert_eq!(error.code, "failed");
    assert!(
        error.message.contains("already be taken"),
        "{}",
        error.message
    );

    api(&home, "POST api.github.com/user/repos", 201, json!({}));
    api(
        &home,
        "GET api.github.com/repos/octo/demo",
        200,
        json!({"permissions": {"admin": true}}),
    );
    env(&home, "repo.prepare", key(false));
    env(&home, "workspace.list", json!({"workspaces": []}));
    let repository = json!({"full_name": "octo/demo", "private": true,
        "pushed_at": "2026-12-22T10:00:00Z"});
    let other = json!({"full_name": "octo/adopted", "private": false,
        "pushed_at": "2026-12-23T10:00:00Z"});
    let of = json!({"environment": "local", "repository": "octo/demo"});

    // The creation records a deployment and runs none of its steps.
    let ready = run("project_create", new).unwrap();
    assert_eq!(ready["repository"], "octo/demo");
    assert_eq!(ready["next"], "adopt");
    assert_eq!(home.read("requests"), "");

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

    // Retried alone: nothing of the earlier steps is run again.
    env(
        &home,
        "repo.clone",
        json!({"project": "demo", "forge": "github.com", "dir": "/d",
               "remote": "github/octo/demo", "default_branch": "main",
               "key": {"fingerprint": "SHA256:deploy", "read": true, "write": true},
               "has_up_command": true, "min_version": null, "last_fetch": null}),
    );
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
    assert_eq!(run("deployments", json!({})).unwrap()[0]["next"], "done");
    assert_eq!(
        refused(&app, "project_step", of.clone()).0,
        "invalid_request",
        "a finished deployment has no step left"
    );
    // The repository was asked for once after the refusal.
    let creations = home
        .read("calls")
        .matches("POST_api.github.com_user_repos")
        .count();
    assert_eq!(creations, 2);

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

    let shown =
        seen + &home.read("requests") + &home.read("state/spillway/client/deployments.json");
    for secret in [TOKEN, REFRESH, DEVICE] {
        assert!(!shown.contains(secret), "{secret}");
    }
}
