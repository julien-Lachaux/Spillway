//! What `check` says about `.spillway/rules.toml`, on the working tree and on a commit.

mod common;

use common::{json, stderr, stdout, Project, DEFINITION_TEXT};

const RULES: &str = ".spillway/rules.toml";
const RULE: &str = r#"schema_version = 1

[rules.security-on-push]
title = "Security analysis"
on = "push"
agent = "review-security"
level = 2
instructions = "Look for secrets."
"#;

/// The codes `check --json` gives, errors then warnings, and its exit status.
fn check(p: &Project, args: &[&str]) -> (Vec<String>, Option<i32>) {
    let o = p.run(&[&["check", "--json"], args].concat());
    let v = json(&o);
    let codes = [&v["error"]["details"]["problems"], &v["data"]["warnings"]]
        .into_iter()
        .filter_map(|list| list.as_array())
        .flatten()
        .map(|p| p["code"].as_str().unwrap().to_string())
        .collect();
    (codes, o.status.code())
}

fn rules(text: &str) -> Project {
    let p = Project::new();
    p.write(RULES, text);
    p.commit("rules");
    p
}

#[test]
fn valid_rules_pass_on_both_trees() {
    let p = rules(RULE);
    for args in [&[][..], &["--rev", "HEAD"]] {
        assert_eq!(check(&p, args), (vec![], Some(0)));
    }
}

#[test]
fn a_rule_for_an_inactive_agent_warns_and_passes() {
    let p = rules(RULE);
    let off = "\n[agents]\nreview-security = { enabled = false }\n";
    p.write(".spillway/project.toml", &format!("{DEFINITION_TEXT}{off}"));
    assert_eq!(
        check(&p, &[]),
        (vec!["rule_agent_inactive".to_string()], Some(0))
    );
    let text = stderr(&p.run(&["check"]));
    assert!(
        text.contains("warning: .spillway/rules.toml:6:/rules/security-on-push/agent: "),
        "{text}"
    );
}

#[test]
fn a_wrong_rule_fails_with_its_place() {
    for (from, to, code, status) in [
        ("review-security", "nobody", "unknown_agent", 1),
        ("review-security", "dev-back", "rule_agent_writes", 1),
        (
            "agent = ",
            "enabled = true\nagent = ",
            "schema_violation",
            1,
        ),
        ("[rules", "[[rules", "rules_parse_error", 1),
        (
            "schema_version = 1",
            "schema_version = 9",
            "rules_too_new",
            3,
        ),
    ] {
        let p = rules(&RULE.replace(from, to));
        for args in [&[][..], &["--rev", "HEAD"]] {
            let (codes, exit) = check(&p, args);
            assert_eq!((codes, exit), (vec![code.to_string()], Some(status)));
        }
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_not_followed() {
    let p = Project::new();
    p.write("elsewhere.toml", RULE);
    std::os::unix::fs::symlink("../elsewhere.toml", p.root().join(RULES)).unwrap();
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(1), "{}", stdout(&o));
    assert!(stderr(&o).contains("rules_invalid"));
}
