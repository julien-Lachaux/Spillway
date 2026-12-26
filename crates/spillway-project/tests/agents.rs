//! The command `agents`, and what `check` says about agents and overlays, on the built binary.

mod common;

use common::{json, stderr, stdout, Project, DEFINITION_TEXT};

const DEFINITION: &str = ".spillway/project.toml";
const OVERLAY: &str = ".spillway/overlays/fixer.md";

fn project(extra: &str) -> Project {
    let p = Project::new();
    if !extra.is_empty() {
        p.write(DEFINITION, &format!("{DEFINITION_TEXT}{extra}"));
        p.commit("definition");
    }
    p
}

/// The keys that `agents --json` reports active.
fn active(p: &Project, args: &[&str]) -> Vec<String> {
    let o = p.run(&[&["agents", "--json"], args].concat());
    assert_eq!(o.status.code(), Some(0), "{}", stdout(&o));
    json(&o)["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["active"] == true)
        .map(|item| item["key"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn agents_prints_every_item_with_its_reason_and_writes_nothing() {
    let p = project("");
    let o = p.run(&["agents"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let text = stdout(&o);
    assert_eq!(text.lines().count(), 14, "{text}");
    let line = |key: &str| {
        let found = text
            .lines()
            .find(|l| l.split_whitespace().nth(1) == Some(key));
        found
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(line("dev-front"), "agent dev-front active surfaces unknown");
    assert_eq!(
        line("unit-tests"),
        "convention unit-tests inactive tests.unit is not declared"
    );
    assert_eq!(
        active(&p, &[]),
        [
            "dev-back",
            "dev-front",
            "fixer",
            "lead-architect",
            "project-lead",
            "review-accessibility",
            "review-code",
            "review-security"
        ]
    );
    assert_eq!(p.git(&["status", "--porcelain"]), "");
}

#[test]
fn the_surfaces_and_tests_of_the_project_pick_the_agents() {
    let p = project(
        "surfaces = [\"ui\"]\n\n[workspace]\nup = [\"up\"]\n\n[tests]\n\
         unit = { tool = \"t\", command = [\"t\"] }\ne2e = { tool = \"t\", command = [\"t\"] }\n",
    );
    assert_eq!(
        active(&p, &[]),
        [
            "dev-front",
            "e2e-tests",
            "fixer",
            "lead-architect",
            "project-lead",
            "qa-front",
            "review-accessibility",
            "review-code",
            "review-security",
            "unit-tests"
        ]
    );
}

#[test]
fn an_unknown_key_fails_both_commands() {
    let p = project("\n[agents]\nunknown-one = { enabled = true }\n");
    for args in [&["agents"][..], &["agents", "--json"], &["check"]] {
        let o = p.run(args);
        assert_eq!(o.status.code(), Some(1), "{args:?}");
        let said = stdout(&o) + &stderr(&o);
        assert!(said.contains("unknown_agent"), "{args:?}: {said}");
    }
    assert!(!stdout(&p.run(&["agents"])).contains("dev-back"));
}

#[test]
fn check_warns_and_passes_when_what_others_need_is_disabled() {
    let p = project("\n[agents]\nreview-code = { enabled = false }\n");
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(stderr(&o).contains("agent_dependency"), "{}", stderr(&o));
    let o = p.run(&["agents", "--json"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(json(&o)["data"]["warnings"][0]["code"], "agent_dependency");
}

#[test]
fn an_overlay_is_reported_checked_and_never_touched_by_sync() {
    let p = project("");
    p.write(OVERLAY, "Project rule.\n");
    let o = p.run(&["agents"]);
    assert!(stdout(&o).contains(&format!("(overlay: {OVERLAY})")));
    assert_eq!(p.run(&["sync"]).status.code(), Some(0));
    assert_eq!(
        std::fs::read_to_string(p.root().join(OVERLAY)).unwrap(),
        "Project rule.\n"
    );

    p.write(OVERLAY, &"a".repeat(32 * 1024 + 1));
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("overlay_too_large"), "{}", stderr(&o));
    assert_eq!(p.run(&["agents"]).status.code(), Some(1));

    std::fs::remove_file(p.root().join(OVERLAY)).unwrap();
    std::os::unix::fs::symlink("/etc/hostname", p.root().join(OVERLAY)).unwrap();
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("overlay_invalid"), "{}", stderr(&o));

    std::fs::remove_file(p.root().join(OVERLAY)).unwrap();
    p.write(".spillway/overlays/qa-back.md", "Unused.\n");
    let o = p.run(&["check"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    assert!(stderr(&o).contains("overlay_unused"), "{}", stderr(&o));
}

#[test]
fn a_value_still_to_be_decided_does_not_stop_the_deduction() {
    let p = project("surfaces = \"to-be-decided\"\n");
    assert!(active(&p, &[]).contains(&"dev-front".to_string()));
    assert_eq!(p.run(&["check"]).status.code(), Some(1));
}

#[test]
fn rev_reads_the_commit_and_not_the_working_tree() {
    let p = project("surfaces = [\"library\"]\n");
    p.write(
        DEFINITION,
        &format!("{DEFINITION_TEXT}surfaces = [\"ui\"]\n"),
    );
    assert!(active(&p, &[]).contains(&"dev-front".to_string()));
    let committed = active(&p, &["--rev", "HEAD"]);
    assert!(committed.contains(&"dev-back".to_string()), "{committed:?}");
    assert!(
        !committed.contains(&"dev-front".to_string()),
        "{committed:?}"
    );
}
