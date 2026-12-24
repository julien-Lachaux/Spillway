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
    // No app to link through.
    assert_eq!(
        refused(&app, "github_link_start", json!({})).0,
        "invalid_request"
    );
    assert_eq!(
        refused(&app, "github_link_start", json!({"client_id": "a b"})).0,
        "invalid_request"
    );

    api(
        &home,
        "POST github.com/login/device/code",
        200,
        json!({"device_code": DEVICE, "user_code": "ABCD-1234", "interval": 1,
               "verification_uri": "https://github.com/login/device", "expires_in": 900}),
    );
    let started = run("github_link_start", json!({"client_id": "Iv1.abc"})).unwrap();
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
    env(
        &home,
        "repo.clone",
        json!({"project": "demo", "forge": "github.com", "dir": "/d",
               "remote": "github/octo/demo", "default_branch": "main",
               "key": {"fingerprint": "SHA256:deploy", "read": true, "write": true},
               "has_up_command": true, "min_version": null, "last_fetch": null}),
    );
    env(
        &home,
        "workspace.up",
        json!({"slug": "demo-first-workspace", "project": "demo", "branch": "first-workspace",
               "worktree": "/w", "url": "https://demo.localhost", "state": "running",
               "error": null, "containers": {"running": 1, "total": 1}, "warnings": [],
               "created_at": "2026-12-22T10:00:00Z", "created_by": "operator"}),
    );
    env(&home, "workspace.list", json!({"workspaces": []}));

    // Stops at the key to add by hand.
    let outcome = run("project_create", new).unwrap();
    assert_eq!(outcome["state"], "key");
    assert_eq!(outcome["repository"], "octo/demo");
    assert_eq!(outcome["key"]["public_key"], "ssh-ed25519 AAAA");
    assert!(!outcome["key"]["title"].as_str().unwrap().contains('\u{1b}'));
    assert_eq!(
        run("deployments", json!({})).unwrap(),
        json!([{"repository": "octo/demo", "environment": "local", "next": "key"}])
    );

    env(&home, "repo.prepare", key(true));
    let resume = json!({"environment": "local", "repository": "octo/demo"});
    let outcome = run("project_deploy", resume).unwrap();
    assert_eq!(outcome["state"], "done");
    assert_eq!(outcome["url"], "https://demo.localhost");
    assert_eq!(run("deployments", json!({})).unwrap()[0]["next"], "done");
    // The repository was asked for once after the refusal: resumption does not create it again.
    let creations = home
        .read("calls")
        .matches("POST_api.github.com_user_repos")
        .count();
    assert_eq!(creations, 2);

    let shown =
        seen + &home.read("requests") + &home.read("state/spillway/client/deployments.json");
    for secret in [TOKEN, REFRESH, DEVICE] {
        assert!(!shown.contains(secret), "{secret}");
    }
}
