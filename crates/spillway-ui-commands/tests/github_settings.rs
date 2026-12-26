//! The settings of a repository on GitHub against what its project expects, over a fake GitHub:
//! read, kept, turned into what needs attention, and never written.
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

const DEFINITION: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n\
    [github]\ndefault_branch = \"develop\"\n[github.reviews]\ncode = \"AI review\"\n\
    [[github.rules]]\nname = \"Review\"\nbranches = [\"main\"]\nreviews = true\n\
    [[github.rules]]\nname = \"Tags\"\ntags = [\"v*\"]\nblock_deletion = true\n";
const FILE: &str = "GET api.github.com/repos/octo/demo/contents/.spillway/project.toml";
const RULESETS: &str = "GET api.github.com/repos/octo/demo/rulesets";

/// The file as GitHub gives it: raw text, not JSON.
fn definition(home: &Home, text: &str) {
    api(home, FILE, 200, json!(null));
    home.write(&format!("github/{}", FILE.replace([' ', '/'], "_")), text);
}

fn states(settings: &Value) -> Vec<(&str, &str)> {
    let rules = settings["rules"].as_array().unwrap();
    let text = |rule: &'_ Value, key: &str| -> &'static str {
        Box::leak(rule[key].as_str().unwrap().to_string().into_boxed_str())
    };
    rules
        .iter()
        .map(|rule| (text(rule, "name"), text(rule, "state")))
        .collect()
}

#[test]
fn the_settings_of_a_repository_are_compared_and_never_changed() {
    let home = Home::new();
    github::fakes(&home);
    home.program("xdg-open", "printf '%s\\n' \"$1\" >> \"$HOME/opened\"");
    // The local environment has one clone of the repository, and refuses the rest.
    home.program(
        "spillway-env",
        "if [ \"$1\" = version ]; then\n\
         echo '{\"name\":\"spillway-env\",\"version\":\"1.0.0\",\"contract_min\":1,\"contract_max\":1}'\n\
         exit; fi\n\
         command=$(sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
         cat \"$HOME/env/$command\" 2>/dev/null && exit\n\
         echo '{\"ok\":false,\"contract\":1,\"error\":{\"code\":\"internal\",\"message\":\"none\"}}'\n\
         exit 1",
    );
    let clone = json!({"project": "shop/demo", "forge": "github.com", "dir": "/d",
        "remote": "github/octo/demo", "default_branch": "main",
        "key": {"fingerprint": "SHA256:x"}, "has_up_command": true, "min_version": null,
        "last_fetch": null});
    let line = json!({"ok": true, "contract": 1, "data": {"repositories": [clone]}});
    home.write("env/repo.list", &format!("{line}\n"));
    let app = home.app();
    let run = |command: &str, args: Value| app.dispatch(command, args).unwrap();
    let of = json!({"repository": "octo/demo"});

    let unlinked = refused(&app, "github_settings", of.clone());
    assert_eq!(unlinked.0, "github_not_linked");
    home.write("keychain", "app1:Iv1.abc:99999999999:ghu_a:ghr_b");
    // Neither public nor open to the app.
    api(
        &home,
        "GET api.github.com/user/installations",
        200,
        json!({"installations": [{"id": 7, "account": {"login": "octo"},
            "html_url": "https://github.com/settings/installations/7"}]}),
    );
    let seen = "GET api.github.com/user/installations/7/repositories";
    api(&home, seen, 200, json!({"repositories": []}));
    assert_eq!(refused(&app, "github_settings", of.clone()).0, "no_access");
    assert_eq!(run("github_known", json!({})), json!({}));

    // Public: it is read, and the missing access is said.
    api(
        &home,
        "GET api.github.com/repos/octo/demo",
        200,
        json!({"default_branch": "main", "private": false}),
    );
    api(&home, RULESETS, 200, json!([]));
    let bare = run("github_settings", of.clone());
    assert_eq!(bare["access"], false);
    assert_eq!(bare["definition"], "missing");
    assert_eq!(bare["declared"], false);

    api(
        &home,
        seen,
        200,
        json!({"repositories": [{"full_name": "Octo/Demo"}]}),
    );
    definition(&home, DEFINITION);
    api(&home, RULESETS, 200, json!([{"id": 1}, {"id": 2}]));
    let ruleset = |name: &str, enforcement: &str, checks: Value| {
        json!({"id": 1, "name": name, "target": "branch", "enforcement": enforcement,
            "source_type": "Repository",
            "conditions": {"ref_name": {"include": ["refs/heads/main"], "exclude": []}},
            "rules": [{"type": "required_status_checks", "parameters":
                {"strict_required_status_checks_policy": false,
                 "required_status_checks": checks}}]})
    };
    let one = json!([{"context": "AI review", "integration_id": 1}]);
    api(
        &home,
        &format!("{RULESETS}/1"),
        200,
        ruleset("Review", "active", one.clone()),
    );
    api(
        &home,
        &format!("{RULESETS}/2"),
        200,
        ruleset("old", "active", one.clone()),
    );
    let read = run("github_settings", of.clone());
    assert_eq!(read["access"], true);
    assert_eq!(
        read["default_branch"],
        json!({"expected": "develop", "actual": "main"})
    );
    assert_eq!(
        states(&read),
        [("Review", "gap"), ("Tags", "missing"), ("old", "extra")]
    );
    assert_eq!(run("github_known", json!({}))["octo/demo"], read);

    // What protects nothing is dangerous, and it is the same occurrence at the next reading.
    let issue = || {
        let all = run("attention", json!({}));
        let all = all.as_array().unwrap().clone();
        all.into_iter().find(|i| i["type"] == "github-rules")
    };
    let first = issue().unwrap();
    assert_eq!(first["severity"], "danger");
    assert_eq!(first["project"], "shop/demo");
    assert_eq!(
        first["rules"],
        json!([{"name": "Review", "state": "gap"}, {"name": "Tags", "state": "missing"}])
    );
    run("mark_read", json!({"ids": [first["id"]]}));
    let again = issue().unwrap();
    assert_eq!((&again["id"], &again["read"]), (&first["id"], &json!(true)));

    // The files to import, where the browser looks for them.
    let files = json!({"repository": "octo/demo", "rules": ["Tags"]});
    assert_eq!(
        run("github_rule_files", files.clone()),
        json!(["spillway-demo-tags.json"])
    );
    assert_eq!(
        run("github_rule_files", files),
        json!(["spillway-demo-tags-2.json"])
    );
    let file: Value =
        serde_json::from_str(&home.read("Downloads/spillway-demo-tags.json")).unwrap();
    assert_eq!(
        file["conditions"]["ref_name"]["include"],
        json!(["refs/tags/v*"])
    );
    for bad in [json!(["old"]), json!([])] {
        let args = json!({"repository": "octo/demo", "rules": bad});
        assert_eq!(
            refused(&app, "github_rule_files", args).0,
            "invalid_request"
        );
    }

    // GitHub fails: the last reading stays.
    api(
        &home,
        &format!("{RULESETS}/2"),
        500,
        json!({"message": "boom"}),
    );
    assert_eq!(refused(&app, "github_settings", of.clone()).0, "failed");
    assert_eq!(run("github_known", json!({}))["octo/demo"], read);

    // Rulesets that cannot be read prove nothing, and are said so.
    for (message, reading) in [
        (
            "Upgrade to GitHub Pro or make this repository public to enable this feature.",
            "not-in-plan",
        ),
        ("Resource not accessible by integration", "refused"),
    ] {
        api(&home, RULESETS, 403, json!({"message": message}));
        let unread = run("github_settings", of.clone());
        assert_eq!(unread["rulesets"], reading);
        assert_eq!(unread["rules"], json!([]));
        assert_eq!(unread["declared"], true);
    }
    assert_eq!(issue(), None);
    api(&home, RULESETS, 200, json!([]));
    definition(&home, "github = 3");
    assert_eq!(run("github_settings", of.clone())["definition"], "invalid");

    for (page, rule) in [
        ("settings", json!(null)),
        ("rules", json!(null)),
        ("rule", json!(12)),
        ("access", json!(null)),
    ] {
        let args = json!({"repository": "octo/demo", "page": page, "rule": rule});
        run("github_repository_open", args);
    }
    let pull = json!({"repository": "octo/demo", "page": "pull", "pull": 9});
    run("github_repository_open", pull);
    for bad in [
        json!({"repository": "octo/demo/../x", "page": "rules"}),
        json!({"repository": "octo/demo", "page": "rule"}),
        json!({"repository": "octo/demo", "page": "https://example.com"}),
        json!({"repository": "octo/demo", "page": "pull"}),
        json!({"repository": "octo/demo", "page": "pull", "pull": "9/../x"}),
        json!({"repository": "octo/demo", "page": "settings", "pull": 9}),
    ] {
        assert_eq!(
            refused(&app, "github_repository_open", bad).0,
            "invalid_request"
        );
    }
    for _ in 0..50 {
        if home.read("opened").lines().count() == 5 {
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
            "https://github.com/octo/demo/pull/9",
            "https://github.com/octo/demo/settings",
            "https://github.com/octo/demo/settings/rules",
            "https://github.com/octo/demo/settings/rules/12",
            "https://github.com/settings/installations/7",
        ]
    );

    // Everything asked of GitHub was a reading.
    let calls = home.read("calls");
    assert!(calls.lines().all(|c| c.starts_with("GET_")), "{calls}");
}
