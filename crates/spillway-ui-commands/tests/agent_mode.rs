//! The mode of the agents, read and changed through the commands of the interface, against a fake
//! GitHub and a fake `git`: the change is pushed on a branch of its own and opens a pull request.
#![cfg(target_os = "linux")]

#[path = "support/github.rs"]
mod github;
#[path = "support/home.rs"]
mod home;

use github::api;
use home::{refused, Home};
use serde_json::{json, Value};

const DEFINITION: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n\
    [workspace]\nup = [\"true\"]\n";
const REPOSITORY: &str = "GET api.github.com/repos/octo/demo";
const FILE: &str = "GET api.github.com/repos/octo/demo/contents/.spillway/project.toml";
const PULLS: &str = "GET api.github.com/repos/octo/demo/pulls";
const OPENED: &str = "POST api.github.com/repos/octo/demo/pulls";

/// A file as GitHub gives it: base64.
fn file(text: &str) -> Value {
    const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut coded = String::new();
    for chunk in text.as_bytes().chunks(3) {
        let mut held = [0; 4];
        held[1..1 + chunk.len()].copy_from_slice(chunk);
        let held = u32::from_be_bytes(held);
        for at in 0..4 {
            coded.push(match at <= chunk.len() {
                true => DIGITS[(held >> (18 - 6 * at) & 63) as usize] as char,
                false => '=',
            });
        }
    }
    json!({"type": "file", "encoding": "base64", "content": coded})
}

/// The clone holds the definition of `$HOME/definition`; what is pushed goes to `$HOME/pushed`.
fn fakes(home: &Home) {
    github::fakes(home);
    home.program(
        "git",
        "printf '%s\\n' \"$*\" >> \"$HOME/git.log\"\n\
         case \"$*\" in\n\
         *\" clone \"*) for last; do :; done\n\
         mkdir -p \"$last/.spillway\" && cp \"$HOME/definition\" \"$last/.spillway/project.toml\" ;;\n\
         *\" commit \"*) [ ! -e \"$HOME/no.identity\" ] || { echo 'empty ident name' >&2; exit 128; } ;;\n\
         *\" push \"*) cp .spillway/project.toml \"$HOME/pushed\" ;;\n\
         esac",
    );
    home.write("definition", DEFINITION);
    home.write(
        "keychain",
        "app1:Iv1.abc:99999999999:ghu_SECRETSECRET123:ghr_SECRETREFRESH123",
    );
    api(home, REPOSITORY, 200, json!({"default_branch": "main"}));
    api(home, FILE, 200, file(DEFINITION));
    api(home, PULLS, 200, json!([]));
}

#[test]
fn the_mode_is_read_and_changed_by_a_pull_request() {
    let home = Home::new();
    fakes(&home);
    let app = home.app();
    let of = json!({"repository": "octo/demo"});
    let to = |isolation: &str, image: Option<&str>| json!({"repository": "octo/demo", "isolation": isolation, "image": image});

    assert_eq!(
        app.dispatch("agent_mode", of.clone()).unwrap(),
        json!({"repository": "octo/demo", "isolation": "standard", "image": null,
               "needs_image": true, "has_up_command": true, "pending": null,
               "modes": ["standard", "sandbox", "container"]})
    );

    // Refused before anything is cloned.
    for (bad, code) in [
        (to("vm", None), "invalid_request"),
        (to("container", None), "definition_refused"),
        (to("container", Some("node:22")), "definition_refused"),
    ] {
        assert_eq!(refused(&app, "agent_mode_change", bad).0, code);
    }
    assert_eq!(home.read("git.log"), "");
    // Already the mode: nothing is opened.
    assert_eq!(
        app.dispatch("agent_mode_change", to("standard", None))
            .unwrap(),
        json!({"pull_request": null})
    );

    // Pushed, but GitHub does not open the pull request.
    api(&home, OPENED, 500, json!({"message": "boom"}));
    assert_eq!(
        refused(&app, "agent_mode_change", to("sandbox", None)).0,
        "pull_request_failed"
    );
    std::fs::remove_file(home.path("pushed")).unwrap();

    // No identity for Git on this workstation: said apart, and nothing is pushed.
    home.write("no.identity", "");
    assert_eq!(
        refused(&app, "agent_mode_change", to("sandbox", None)).0,
        "git_commit_failed"
    );
    assert_eq!(home.read("pushed"), "");
    std::fs::remove_file(home.path("no.identity")).unwrap();

    api(
        &home,
        OPENED,
        201,
        json!({"number": 7, "title": "chore: run the agents in containers\u{1b}[2J",
               "html_url": "https://example.com/elsewhere"}),
    );
    let image = format!("docker.io/library/node:22@sha256:{}", "ab".repeat(32));
    let opened = app
        .dispatch("agent_mode_change", to("container", Some(&image)))
        .unwrap();
    let request = &opened["pull_request"];
    assert_eq!(request["number"], 7);
    assert_eq!(request["url"], "https://github.com/octo/demo/pull/7");
    assert!(!request["title"].as_str().unwrap().contains('\u{1b}'));
    assert!(home.read("pushed").contains("isolation = \"container\""));
    // A branch of its own, never the default one.
    let log = home.read("git.log");
    assert!(
        log.contains("switch --quiet --create spillway/agents-container-"),
        "{log}"
    );
    assert!(log.contains("push --quiet origin HEAD"), "{log}");
    assert!(!log.contains("SECRET"), "{log}");

    // While it waits for a review, no other choice.
    api(
        &home,
        PULLS,
        200,
        json!([{"number": 7, "title": "chore: run the agents in containers",
                "head": {"ref": "spillway/agents-container-1",
                         "repo": {"full_name": "octo/demo"}}}]),
    );
    let pending = app.dispatch("agent_mode", of.clone()).unwrap();
    assert_eq!(pending["pending"]["number"], 7);
    assert_eq!(
        refused(&app, "agent_mode_change", to("sandbox", None)).0,
        "change_pending"
    );

    api(&home, FILE, 404, json!({"message": "Not Found"}));
    assert_eq!(
        refused(&app, "agent_mode", of.clone()).0,
        "definition_missing"
    );
    std::fs::remove_file(home.path("keychain")).unwrap();
    assert_eq!(refused(&app, "agent_mode", of).0, "github_not_linked");
}
