//! The active agents and their instructions, read and changed through the commands of the interface,
//! against a fake GitHub and the real `git` on a bare repository of the test.
#![cfg(target_os = "linux")]

#[path = "support/github.rs"]
mod github;
#[path = "support/home.rs"]
mod home;

use std::process::Command;

use github::api;
use home::{refused, Home};
use serde_json::{json, Value};

const DEFINITION: &str =
    "schema_version = 1\nlanguages = [\"C\"] # kept\n[project]\nname = \"demo\"\n";
const PROVIDED: &str = "The text of Spillway.\n";
const OURS: &str = "- Our rule.\n";
const REPOSITORY: &str = "GET api.github.com/repos/octo/demo";
const PULLS: &str = "GET api.github.com/repos/octo/demo/pulls";
const OPENED: &str = "POST api.github.com/repos/octo/demo/pulls";

fn contents(path: &str) -> String {
    format!("GET api.github.com/repos/octo/demo/contents/{path}")
}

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

/// `git` with nothing of whoever runs the test.
fn git(home: &Home, folder: &str, args: &[&str]) -> String {
    let done = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(home.path(folder))
        .output()
        .unwrap();
    assert!(done.status.success(), "{args:?}: {done:?}");
    String::from_utf8(done.stdout).unwrap()
}

/// The repository, on GitHub and where the client clones it from.
fn project(home: &Home) {
    home.write("seed/.spillway/project.toml", DEFINITION);
    home.write("seed/.spillway/agents/fixer.md", PROVIDED);
    home.write("seed/.spillway/overlays/fixer.md", OURS);
    git(home, "seed", &["init", "--quiet", "-b", "main"]);
    git(home, "seed", &["add", "."]);
    git(home, "seed", &["commit", "--quiet", "-m", "first"]);
    git(
        home,
        ".",
        &["clone", "--quiet", "--bare", "seed", "remote.git"],
    );
    home.write(
        ".gitconfig",
        &format!(
            "[user]\nname = Me\nemail = me@example.com\n[url \"{}\"]\ninsteadOf = git@github.com:octo/demo.git\n",
            home.path("remote.git").display()
        ),
    );
    home.write(
        "keychain",
        "app1:Iv1.abc:99999999999:ghu_SECRETSECRET123:ghr_SECRETREFRESH123",
    );
    api(home, REPOSITORY, 200, json!({"default_branch": "main"}));
    api(
        home,
        &contents(".spillway/project.toml"),
        200,
        file(DEFINITION),
    );
    api(
        home,
        &contents(".spillway/agents/fixer.md"),
        200,
        file(PROVIDED),
    );
    api(
        home,
        &contents(".spillway/overlays/fixer.md"),
        200,
        file(OURS),
    );
    api(
        home,
        &contents(".spillway/overlays"),
        200,
        json!([{"name": "fixer.md", "type": "file"}, {"name": "dev-back.md", "type": "symlink"}]),
    );
    api(
        home,
        &contents(".spillway/agents"),
        200,
        json!([{"name": "fixer.md", "type": "file"}]),
    );
    api(home, PULLS, 200, json!([]));
    api(home, OPENED, 201, json!({"number": 7, "title": "chore: x"}));
}

/// The branch pushed whose name starts so, and what it changes from the default one.
fn pushed(home: &Home, start: &str) -> (String, String) {
    let list = git(home, "remote.git", &["branch", "--format=%(refname:short)"]);
    let branch = list
        .lines()
        .rfind(|b| b.starts_with(start))
        .unwrap()
        .to_string();
    let diff = git(
        home,
        "remote.git",
        &["diff", "--name-status", "main", &branch],
    );
    (branch, diff)
}

#[test]
fn agents_are_chosen_and_customised_by_pull_requests() {
    let home = Home::new();
    std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    std::env::remove_var("GIT_CONFIG_GLOBAL");
    github::fakes(&home);
    project(&home);
    let app = home.app();
    let of = json!({"repository": "octo/demo"});
    let choose = |active: Value| json!({"repository": "octo/demo", "active": active});
    let write = |agent: &str, content: Option<&str>| {
        let read = (agent == "fixer").then_some(OURS);
        json!({"repository": "octo/demo", "agent": agent, "read": read, "content": content})
    };

    let read = app.dispatch("agent_choices", of.clone()).unwrap();
    let agents = read["agents"].as_array().unwrap();
    let agent = |key: &str| agents.iter().find(|a| a["key"] == key).unwrap();
    assert_eq!(
        agent("fixer"),
        &json!({"key": "fixer", "active": true, "automatic": true, "why": "always", "customised": true})
    );
    // A link is not an overlay.
    assert_eq!(agent("dev-back")["customised"], false);
    assert_eq!(
        (&read["pending"], &read["pending_texts"]),
        (&Value::Null, &json!({}))
    );

    // Written from what is no longer there.
    for read in [Value::Null, json!("- Older.\n")] {
        let mut stale = write("fixer", Some("- Mine."));
        stale["read"] = read;
        assert_eq!(
            refused(&app, "agent_text_change", stale).0,
            "overlay_changed"
        );
    }

    // Refused, or nothing to do: nothing is pushed.
    for (command, args, code) in [
        (
            "agent_choices_change",
            choose(json!({"isolation": true})),
            "invalid_request",
        ),
        (
            "agent_text",
            json!({"repository": "octo/demo", "agent": "../x"}),
            "invalid_request",
        ),
        (
            "agent_text_change",
            write("nobody", Some("a")),
            "invalid_request",
        ),
        (
            "agent_text_change",
            write("fixer", Some("a\u{202e}b")),
            "overlay_hidden",
        ),
    ] {
        assert_eq!(refused(&app, command, args).0, code);
    }
    for (command, args) in [
        (
            "agent_choices_change",
            choose(json!({"fixer": true, "review-pr": false})),
        ),
        (
            "agent_text_change",
            write("fixer", Some("- Our rule.\r\n\r\n")),
        ),
        ("agent_text_change", write("dev-back", None)),
    ] {
        assert_eq!(
            app.dispatch(command, args).unwrap(),
            json!({"pull_request": null})
        );
    }
    assert_eq!(
        git(
            &home,
            "remote.git",
            &["branch", "--format=%(refname:short)"]
        ),
        "main\n"
    );

    // The choice.
    let asked = app
        .dispatch(
            "agent_choices_change",
            choose(json!({"review-security": false, "fixer": true})),
        )
        .unwrap();
    assert_eq!(
        asked["pull_request"]["url"],
        "https://github.com/octo/demo/pull/7"
    );
    let (branch, diff) = pushed(&home, "spillway/active-agents-");
    assert_eq!(diff, "M\t.spillway/project.toml\n");
    let text = git(
        &home,
        "remote.git",
        &["show", &format!("{branch}:.spillway/project.toml")],
    );
    assert_eq!(
        text,
        format!("{DEFINITION}\n[agents.review-security]\nenabled = false\n")
    );
    assert!(home.read("asked").contains("Turned off: `review-security`"));

    // The two texts of an agent, then instructions changed, added and removed.
    assert_eq!(
        app.dispatch(
            "agent_text",
            json!({"repository": "octo/demo", "agent": "fixer"})
        )
        .unwrap(),
        json!({"provided": PROVIDED, "provided_path": ".spillway/agents/fixer.md",
               "project": OURS, "project_path": ".spillway/overlays/fixer.md", "elsewhere": false})
    );
    for (agent, content, wanted) in [
        (
            "fixer",
            Some("- Another."),
            "M\t.spillway/overlays/fixer.md\n",
        ),
        (
            "dev-back",
            Some("- New."),
            "A\t.spillway/overlays/dev-back.md\n",
        ),
        (
            "lead-architect",
            Some("- New."),
            "A\t.spillway/overlays/lead-architect.md\n",
        ),
    ] {
        app.dispatch("agent_text_change", write(agent, content))
            .unwrap();
        assert_eq!(
            pushed(&home, &format!("spillway/agent-text-{agent}-")).1,
            wanted
        );
    }
    // One branch of `fixer` is enough to look at.
    let (branch, _) = pushed(&home, "spillway/agent-text-fixer-");
    git(&home, "remote.git", &["branch", "-D", &branch]);
    app.dispatch("agent_text_change", write("fixer", Some("  \n")))
        .unwrap();
    assert_eq!(
        pushed(&home, "spillway/agent-text-fixer-").1,
        "D\t.spillway/overlays/fixer.md\n"
    );

    // A project that has not moved its definitions yet: they are read where they are.
    let former = ".claude/agents/spillway-fixer.md";
    let listed =
        json!([{"name": "mine.md", "type": "file"}, {"name": "spillway-fixer.md", "type": "file"}]);
    assert_eq!(
        app.dispatch("agent_choices", of.clone()).unwrap()["former"],
        false
    );
    api(&home, &contents(".spillway/agents"), 404, json!({}));
    api(
        &home,
        &contents(".spillway/agents/fixer.md"),
        404,
        json!({}),
    );
    api(&home, &contents(".claude/agents"), 200, listed);
    api(&home, &contents(former), 200, file(PROVIDED));
    let read = app.dispatch("agent_choices", of.clone()).unwrap();
    assert_eq!(read["former"], true);
    let found = app
        .dispatch(
            "agent_text",
            json!({"repository": "octo/demo", "agent": "fixer"}),
        )
        .unwrap();
    assert_eq!(
        (&found["provided"], &found["provided_path"]),
        (&json!(PROVIDED), &json!(former))
    );

    // One change of each kind at a time; those of other agents go on.
    let pull = |number: u64, branch: &str| json!({"number": number, "title": "t", "head": {"ref": branch, "repo": {"full_name": "octo/demo"}}});
    let waiting = json!([
        pull(8, "spillway/active-agents-1"),
        pull(9, "spillway/agent-text-fixer-1"),
        pull(10, "spillway/agents-sandbox-1")
    ]);
    api(&home, PULLS, 200, waiting);
    let read = app.dispatch("agent_choices", of.clone()).unwrap();
    assert_eq!(read["pending"]["number"], 8);
    assert_eq!(read["pending_texts"]["fixer"]["number"], 9);
    assert_eq!(read["pending_texts"].as_object().unwrap().len(), 1);
    let again = choose(json!({"fixer": false}));
    assert_eq!(
        refused(&app, "agent_choices_change", again).0,
        "change_pending"
    );
    let again = write("fixer", Some("- More."));
    assert_eq!(
        refused(&app, "agent_text_change", again).0,
        "change_pending"
    );
    app.dispatch("agent_text_change", write("qa-back", Some("- New.")))
        .unwrap();
    api(&home, PULLS, 200, json!([]));

    // A folder that is a link leads elsewhere on this workstation: nothing is written there.
    home.write("outside/kept", "");
    std::fs::remove_dir_all(home.path("seed/.spillway/overlays")).unwrap();
    std::os::unix::fs::symlink(home.path("outside"), home.path("seed/.spillway/overlays")).unwrap();
    git(&home, "seed", &["add", "--all"]);
    git(&home, "seed", &["commit", "--quiet", "-m", "link"]);
    let remote = home.path("remote.git").display().to_string();
    git(&home, "seed", &["push", "--quiet", &remote, "main"]);
    assert_eq!(
        refused(&app, "agent_text_change", write("qa-front", Some("- New."))).0,
        "failed"
    );
    assert_eq!(std::fs::read_dir(home.path("outside")).unwrap().count(), 1);

    // An overlay the project keeps elsewhere is shown as such, never written.
    let elsewhere =
        format!("{DEFINITION}[agents.fixer]\nenabled = true\noverlay = \"docs/fixer.md\"\n");
    api(
        &home,
        &contents(".spillway/project.toml"),
        200,
        file(&elsewhere),
    );
    let found = app
        .dispatch(
            "agent_text",
            json!({"repository": "octo/demo", "agent": "fixer"}),
        )
        .unwrap();
    assert_eq!(
        (&found["elsewhere"], &found["project"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(
        refused(&app, "agent_text_change", write("fixer", None)).0,
        "overlay_elsewhere"
    );

    std::fs::remove_file(home.path("keychain")).unwrap();
    assert_eq!(refused(&app, "agent_choices", of).0, "github_not_linked");
}
