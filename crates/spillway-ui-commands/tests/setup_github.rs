//! The guided setup of the GitHub account, against a fake GitHub.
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

const DEVICE: &str = "POST github.com/login/device/code";
const TOKEN: &str = "POST github.com/login/oauth/access_token";
const INSTALLATIONS: &str = "GET api.github.com/user/installations";

/// An installation as GitHub describes it, `permissions` being what the app has there.
fn installation(permissions: Value) -> Value {
    json!({"installations": [{"id": 7, "app_slug": "spillway-octo", "suspended_at": null,
        "account": {"login": "octo", "type": "User"}, "repository_selection": "selected",
        "html_url": "https://github.com/settings/installations/7",
        "permissions": permissions}]})
}

#[test]
fn each_step_is_checked_and_a_refusal_says_which_one() {
    let home = Home::new();
    github::fakes(&home);
    home.program("xdg-open", "printf '%s\\n' \"$1\" >> \"$HOME/opened\"");
    let app = home.app();
    let run = |command: &str, args: Value| app.dispatch(command, args).unwrap();
    let check = json!({"client_id": "Iv1.abc"});

    // The client id is saved only once GitHub accepts to link through it.
    api(&home, DEVICE, 404, json!({"error": "Not Found"}));
    let unknown = refused(&app, "github_app_check", check.clone());
    assert_eq!(unknown.0, "unknown_client_id");
    api(&home, DEVICE, 400, json!({"error": "device_flow_disabled"}));
    let disabled = refused(&app, "github_app_check", check.clone());
    assert_eq!(disabled.0, "device_flow_disabled");
    let malformed = json!({"client_id": "a b"});
    assert_eq!(
        refused(&app, "github_app_check", malformed).0,
        "invalid_request"
    );
    assert_eq!(run("github_app", json!({}))["client_id"], json!(null));
    api(
        &home,
        DEVICE,
        200,
        json!({"device_code": "SECRETDEVICE", "user_code": "ABCD-1234", "interval": 1,
               "verification_uri": "https://github.com/login/device", "expires_in": 900}),
    );
    let saved = run("github_app_check", check);
    assert_eq!(
        saved,
        json!({"client_id": "Iv1.abc", "from_variable": false})
    );
    // The check leaves no link behind.
    let none = refused(&app, "github_link_poll", json!({}));
    assert_eq!(none.0, "no_link_pending");

    // No code is asked for when the keychain would not keep the token.
    std::fs::remove_file(home.path("asked")).unwrap();
    for (said, code) in [
        ("The name is not activatable", "keychain_missing"),
        ("a locked collection", "keychain_unavailable"),
    ] {
        home.program(
            "secret-tool",
            &format!("[ \"$1\" != store ] || echo 'secret-tool: {said}' >&2; exit 1"),
        );
        let (found, message) = refused(&app, "github_link_start", json!({}));
        assert_eq!(found, code, "{message}");
        assert!(message.contains(said), "{message}");
    }
    assert!(!home.path("asked").exists());
    github::fakes(&home);

    // Refused, then expired: each ends the link, with its own code.
    for (error, code) in [
        ("access_denied", "link_refused"),
        ("expired_token", "code_expired"),
    ] {
        api(&home, TOKEN, 200, json!({"error": error}));
        run("github_link_start", json!({}));
        thread::sleep(Duration::from_millis(1100));
        assert_eq!(refused(&app, "github_link_poll", json!({})).0, code);
    }
    assert_eq!(refused(&app, "github_access", json!({})).0, "failed");
    let linked = json!({"access_token": "ghu_a", "refresh_token": "ghr_b", "expires_in": 28800});
    api(
        &home,
        "GET api.github.com/user",
        200,
        json!({"login": "octo"}),
    );
    // GitHub in trouble, then out of reach: the code is still good, the link goes on.
    api(&home, TOKEN, 503, json!(null));
    run("github_link_start", json!({}));
    thread::sleep(Duration::from_millis(1100));
    assert_eq!(run("github_link_poll", json!({})), json!({"login": null}));
    api(&home, TOKEN, 200, linked);
    run("github_link_start", json!({}));
    home.program(
        "curl",
        "echo 'curl: (6) Could not resolve host' >&2; exit 6",
    );
    thread::sleep(Duration::from_millis(1100));
    assert_eq!(run("github_link_poll", json!({})), json!({"login": null}));
    github::fakes(&home);
    // Asked less often after a failure.
    thread::sleep(Duration::from_millis(2100));
    assert_eq!(run("github_link_poll", json!({})), json!({"login": "octo"}));

    // Not installed, then installed without a permission, then complete.
    api(&home, INSTALLATIONS, 200, json!({"installations": []}));
    assert_eq!(run("github_access", json!({})), json!([]));
    run("github_page", json!({"page": "permissions"}));
    api(
        &home,
        "GET api.github.com/user/installations/7/repositories",
        200,
        json!({"repositories": [{"full_name": "octo/demo"}, {"full_name": "octo/other"}]}),
    );
    let less = json!({"metadata": "read", "contents": "read"});
    api(&home, INSTALLATIONS, 200, installation(less));
    let access = run("github_access", json!({}));
    assert_eq!(access[0]["missing"], json!(["pull_requests"]));
    assert_eq!(access[0]["creates"], json!(null));
    assert_eq!(access[0]["repositories"], 2);
    run("github_page", json!({"page": "permissions"}));
    let full = json!({"metadata": "read", "contents": "read", "pull_requests": "write",
        "repository_creation": "write"});
    api(&home, INSTALLATIONS, 200, installation(full));
    assert_eq!(
        run("github_access", json!({})),
        json!([{"account": "octo", "repositories": 2, "all": false, "suspended": false,
                "missing": [], "creates": true}])
    );
    api(&home, INSTALLATIONS, 500, json!({"message": "boom"}));
    assert_eq!(refused(&app, "github_access", json!({})).0, "failed");

    // Without an installation the name of the app is unknown: the list of apps is opened.
    for _ in 0..50 {
        if home.read("opened").lines().count() == 2 {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let opened = home.read("opened");
    let mut opened: Vec<_> = opened.lines().collect();
    opened.sort_unstable();
    assert_eq!(
        opened,
        [
            "https://github.com/settings/apps",
            "https://github.com/settings/apps/spillway-octo/permissions"
        ]
    );
}
