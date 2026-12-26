//! The two required reviews, chosen among the jobs of the CI of a repository, over a fake GitHub
//! and a fake `git`: read, checked again, and asked for by a pull request.
#![cfg(target_os = "linux")]

#[path = "support/github.rs"]
mod github;
#[path = "support/home.rs"]
mod home;

use std::process::{Command, Stdio};

use github::api;
use home::{refused, Home};
use serde_json::{json, Value};

const DEFINITION: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n";
const REPOSITORY: &str = "GET api.github.com/repos/octo/demo";
const REVIEWS: &str = "on: pull_request\njobs:\n  code: {name: Code review}\n  \
    security: {name: Security review}\n  test: {strategy: {matrix: {v: [1, 2]}}}\n";

fn base64(text: &str) -> String {
    let mut encoder = Command::new("base64")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut encoder.stdin.take().unwrap(), text.as_bytes()).unwrap();
    String::from_utf8(encoder.wait_with_output().unwrap().stdout).unwrap()
}

fn definition(home: &Home, text: &str) {
    let file = json!({"type": "file", "encoding": "base64", "content": base64(text)});
    let path = format!("{REPOSITORY}/contents/.spillway/project.toml");
    api(home, &path, 200, file);
    home.write("definition", text);
}

/// The folder of the workflows, each file being given as raw text.
fn workflows(home: &Home, files: &[(&str, &str)], others: Value) {
    let folder = format!("{REPOSITORY}/contents/.github/workflows");
    let mut entries = others.as_array().unwrap().clone();
    for (name, text) in files {
        entries.push(json!({"name": name, "type": "file", "size": text.len()}));
        let call = format!("{folder}/{name}");
        api(home, &call, 200, json!(null));
        home.write(&format!("github/{}", call.replace([' ', '/'], "_")), text);
    }
    api(home, &folder, 200, json!(entries));
}

#[test]
fn the_two_reviews_are_chosen_among_the_jobs_and_asked_for_by_a_pull_request() {
    let home = Home::new();
    github::fakes(&home);
    home.program(
        "git",
        "printf '%s\\n' \"$*\" >> \"$HOME/git.args\"\n\
         case \"$*\" in\n\
         *\" clone \"*) for last; do :; done; mkdir -p \"$last/.spillway\"\n\
         cp \"$HOME/definition\" \"$last/.spillway/project.toml\" ;;\n\
         *\" commit \"*) cp .spillway/project.toml \"$HOME/committed\" ;;\n\
         esac",
    );
    let app = home.app();
    let of = json!({"repository": "octo/demo"});
    let choose = |code: &str, security: &str| json!({"repository": "octo/demo", "code": code, "security": security});
    assert_eq!(
        refused(&app, "github_reviews", of.clone()).0,
        "github_not_linked"
    );
    home.write("keychain", "app1:Iv1.abc:99999999999:ghu_a:ghr_b");
    api(&home, REPOSITORY, 200, json!({"default_branch": "trunk"}));
    api(&home, &format!("{REPOSITORY}/pulls"), 200, json!([]));
    definition(&home, DEFINITION);

    // No workflow at all.
    let read = app.dispatch("github_reviews", of.clone()).unwrap();
    let defaults = json!({"code": "spillway/review-code", "security": "spillway/review-security"});
    assert_eq!(
        read,
        json!({"current": defaults, "defaults": defaults, "jobs": [], "unread": [],
            "pending": null, "asked": null})
    );

    let others = json!([
        {"name": "README.md", "type": "file", "size": 1},
        {"name": "old.yml", "type": "dir", "size": 0},
        {"name": "big.yml", "type": "file", "size": 300_000},
        {"name": "a?b.yml", "type": "file", "size": 1},
        {"name": "link.yml", "type": "symlink", "size": 1},
    ]);
    workflows(&home, &[("ci.yml", REVIEWS), ("bad.yaml", "[")], others);
    let read = app.dispatch("github_reviews", of.clone()).unwrap();
    assert_eq!(
        read["jobs"],
        json!([
            {"name": "Code review", "files": ["ci.yml"], "reason": null},
            {"name": "Security review", "files": ["ci.yml"], "reason": null},
            {"name": "test", "files": ["ci.yml"], "reason": "variable"},
        ])
    );
    assert_eq!(
        read["unread"],
        json!(["big.yml", "a?b.yml", "link.yml", "bad.yaml"])
    );

    // What the CI does not report on every pull request is refused before any clone.
    for (code, security, why) in [
        ("Code review", "gone", "review_job_refused"),
        ("test", "Security review", "review_job_refused"),
        (
            "spillway/review-code",
            "spillway/review-security",
            "invalid_request",
        ),
    ] {
        let args = choose(code, security);
        assert_eq!(refused(&app, "github_reviews_change", args).0, why);
    }
    assert_eq!(home.read("git.args"), "");
    let same = choose("Code review", "Code review");
    assert_eq!(
        refused(&app, "github_reviews_change", same).0,
        "definition_refused"
    );

    api(
        &home,
        "POST api.github.com/repos/octo/demo/pulls",
        201,
        json!({"number": 43, "title": "chore: choose the two required reviews"}),
    );
    let both = choose("Code review", "Security review");
    let done = app.dispatch("github_reviews_change", both.clone()).unwrap();
    assert_eq!(done["url"], "https://github.com/octo/demo/pull/43");
    let committed = home.read("committed");
    let table = "\n[github.reviews]\ncode = \"Code review\"\nsecurity = \"Security review\"\n";
    assert_eq!(committed, format!("{DEFINITION}{table}"));
    let git = home.read("git.args");
    assert!(git.contains("switch --quiet --create spillway/reviews-jobs-"));
    assert!(git.contains("push --quiet origin HEAD") && !git.contains("force"));
    let asked = home.read("asked");
    assert!(asked.contains(r#"\"base\":\"trunk\""#), "{asked}");
    assert!(!asked.contains("Security review"), "{asked}");
    let clones = home.path("state/spillway/client/reviews");
    assert_eq!(std::fs::read_dir(clones).unwrap().count(), 0);

    // While it waits, it is shown, and another one is not opened.
    api(
        &home,
        &format!("{REPOSITORY}/pulls"),
        200,
        json!([{"number": 43, "title": "t", "head": {"ref": "spillway/reviews-jobs-1",
            "repo": {"full_name": "octo/demo"}}}]),
    );
    definition(&home, &committed);
    let read = app.dispatch("github_reviews", of.clone()).unwrap();
    assert_eq!(read["pending"]["number"], 43);
    assert_eq!(
        read["asked"],
        json!({"code": "Code review", "security": "Security review"})
    );
    let asked = home.read("asked");
    assert!(asked.contains("project.toml?ref=refs/pull/43/head"));
    definition(&home, DEFINITION);
    let error = app.dispatch("github_reviews_change", both).unwrap_err();
    assert_eq!(error.code, "change_pending");
    assert_eq!(error.subject.as_deref(), Some("#43"));

    // A file GitHub does not give makes the whole reading fail: a job would be missing unsaid.
    let file = format!("{REPOSITORY}/contents/.github/workflows/ci.yml");
    api(&home, &file, 500, json!({"message": "boom"}));
    assert_eq!(refused(&app, "github_reviews", of).0, "failed");
}
