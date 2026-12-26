use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::*;
use crate::definition::{validate_toml, validate_toml_with, Context, Level};

const ALWAYS: [&str; 5] = [
    "fixer",
    "lead-architect",
    "project-lead",
    "review-code",
    "review-security",
];

fn minimal() -> Value {
    json!({"schema_version": 1, "languages": ["C"], "project": {"name": "demo"}})
}

/// `minimal` with the given values set, each at a `/`-separated path.
fn with(changes: &[(&str, Value)]) -> Value {
    let mut definition = minimal();
    for (path, value) in changes {
        let mut node = &mut definition;
        for part in path.split('/') {
            node = &mut node[part];
        }
        *node = value.clone();
    }
    definition
}

fn active(definition: &Value) -> BTreeSet<&'static str> {
    deduce(definition)
        .into_iter()
        .filter(|i| i.active)
        .map(|i| i.key)
        .collect()
}

fn always_and(more: &[&'static str]) -> BTreeSet<&'static str> {
    ALWAYS.iter().chain(more).copied().collect()
}

fn tool() -> Value {
    json!({"tool": "t", "command": ["t"]})
}

fn case_3() -> Vec<(&'static str, Value)> {
    vec![
        ("project/surfaces", json!(["library"])),
        ("tests/unit", tool()),
    ]
}

fn case_4() -> Vec<(&'static str, Value)> {
    vec![
        ("project/surfaces", json!(["ui"])),
        ("tests/unit", tool()),
        ("tests/e2e", tool()),
        ("workspace/up", json!(["up"])),
    ]
}

fn plus(
    mut case: Vec<(&'static str, Value)>,
    path: &'static str,
    value: Value,
) -> Vec<(&'static str, Value)> {
    case.push((path, value));
    case
}

/// The table of cases of the spec.
#[test]
fn the_cases_of_the_spec() {
    let both = ["dev-back", "dev-front", "review-accessibility"];
    let remote = ("project/remote", json!("github/acme/demo"));
    let case_5 = [
        ("project/surfaces", json!(["ui", "service"])),
        ("tests/unit", tool()),
    ];
    let case_5_active = [&both[..], &["qa-back", "qa-front", "unit-tests"]].concat();
    for (name, changes, expected) in [
        ("1", vec![], both.to_vec()),
        (
            "2",
            vec![remote],
            [&both[..], &["review-pr", "review-release"]].concat(),
        ),
        ("3", case_3(), vec!["dev-back", "qa-back", "unit-tests"]),
        (
            "4",
            case_4(),
            vec![
                "dev-front",
                "review-accessibility",
                "qa-front",
                "unit-tests",
                "e2e-tests",
            ],
        ),
        ("5", case_5.to_vec(), case_5_active.clone()),
        (
            "6",
            vec![
                ("project/surfaces", json!("to-be-decided")),
                ("tests/unit", tool()),
            ],
            case_5_active.clone(),
        ),
        ("7", vec![("tests/e2e", tool())], both.to_vec()),
        (
            "8",
            plus(
                case_3(),
                "conventions/unit-tests",
                json!({"enabled": false}),
            ),
            vec!["dev-back"],
        ),
        (
            "9",
            plus(case_4(), "agents/dev-front", json!({"enabled": false})),
            vec![
                "review-accessibility",
                "qa-front",
                "unit-tests",
                "e2e-tests",
            ],
        ),
        (
            "10",
            plus(case_3(), "agents/dev-front", json!({"enabled": true})),
            vec!["dev-back", "dev-front", "qa-back", "unit-tests"],
        ),
    ] {
        assert_eq!(
            active(&with(&changes)),
            always_and(&expected),
            "case {name}"
        );
    }
}

#[test]
fn every_item_is_listed_with_its_reason_sorted_by_key() {
    let items = deduce(&minimal());
    assert_eq!(items.len(), AGENTS.len() + CONVENTIONS.len());
    assert!(items.windows(2).all(|w| w[0].key < w[1].key));
    assert!(items.iter().all(|i| !i.reason.is_empty()));
    let reason = |definition: &Value, key: &str| {
        deduce(definition)
            .into_iter()
            .find(|i| i.key == key)
            .unwrap()
            .reason
    };
    assert_eq!(reason(&minimal(), "dev-front"), "surfaces unknown");
    assert_eq!(reason(&minimal(), "qa-front"), "no test convention active");
    assert_eq!(
        reason(&with(&case_4()), "dev-front"),
        "surfaces includes ui"
    );
}

#[test]
fn a_declared_overlay_is_reported() {
    let definition = with(&[(
        "agents/fixer",
        json!({"enabled": true, "overlay": "docs/fixer.md"}),
    )]);
    let fixer = deduce(&definition)
        .into_iter()
        .find(|i| i.key == "fixer")
        .unwrap();
    assert_eq!(fixer.overlay.as_deref(), Some("docs/fixer.md"));
    assert_eq!(fixer.reason, "override: enabled");
}

#[test]
fn neither_the_order_of_tables_nor_the_languages_change_the_result() {
    let a = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"d\"\n\
             surfaces = [\"cli\"]\n[tests]\nunit = { tool = \"t\", command = [\"t\"] }\n";
    let b = "schema_version = 1\nlanguages = [\"Zig\", \"C\"]\n[tests]\n\
             unit = { command = [\"t\"], tool = \"t\" }\n[project]\nsurfaces = [\"cli\"]\n\
             name = \"d\"\n";
    let bytes = |text: &str| {
        let tree: Value = toml::from_str(text).unwrap();
        serde_json::to_string(&deduce(&tree)).unwrap()
    };
    assert_eq!(bytes(a), bytes(b));
}

#[test]
fn an_unknown_key_is_refused_by_validation() {
    let text = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"d\"\n\
                [agents]\nunknown-one = { enabled = true }\n";
    let catalog = keys();
    let context = Context {
        files: None,
        catalog: Some(&catalog),
    };
    let problems = validate_toml_with("t", text, Level::Final, &context);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].code, "unknown_agent");
    // The shape of the file alone does not depend on the catalogue.
    assert_eq!(validate_toml("t", text, Level::Draft), []);
}

#[test]
fn disabling_what_others_need_warns() {
    let warned = |changes: &[(&str, Value)]| {
        dependencies(&deduce(&with(changes)))
            .into_iter()
            .map(|d| d.at.1)
            .collect::<Vec<_>>()
    };
    let off = json!({"enabled": false});
    assert_eq!(warned(&[]), [""; 0]);
    assert_eq!(warned(&case_4()), [""; 0]);
    assert_eq!(
        warned(&[("agents/review-code", off.clone())]),
        ["review-code"]
    );
    assert_eq!(
        warned(&[("agents/project-lead", off.clone())]),
        ["project-lead"]
    );
    assert_eq!(
        warned(&plus(case_4(), "agents/qa-front", off)),
        ["unit-tests", "e2e-tests"]
    );
}

#[test]
fn the_roles_of_the_model_matrix_are_the_agents_of_the_catalogue() {
    let catalogue: BTreeSet<_> = keys().agents.into_iter().collect();
    let roles: BTreeSet<_> = spillway_routing::AGENT_ROLES
        .iter()
        .map(|role| role.to_string())
        .collect();
    assert_eq!(catalogue, roles);
}

#[test]
fn declared_containers_are_a_workspace_to_test() {
    let mut case = case_4();
    case.pop();
    let active = |case: &[(&str, Value)]| {
        let items = deduce(&with(case));
        items.iter().any(|i| i.key == "e2e-tests" && i.active)
    };
    assert!(!active(&case));
    let image = format!("example.com/node@sha256:{}", "0a".repeat(32));
    let containers = json!({"app": {"image": image, "port": 80}});
    assert!(active(&plus(case, "workspace/containers", containers)));
}
