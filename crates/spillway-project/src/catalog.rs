//! The agent catalogue and its activation rules (`specs/spec-agent-catalogue.md`).
//!
//! The deduction is a pure function of the definition: no file, environment, model or clock.
//! Every caller (`spillway-project`, the orchestrator) must use this one. The rules are versioned
//! with Spillway: a project gets new ones only by `upgrade`.

use serde::Serialize;
use serde_json::Value;

use crate::definition::{Catalog, TO_BE_DECIDED};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Agent,
    Convention,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Convention => "convention",
        }
    }

    /// The table of the definition that overrides this kind.
    fn table(self) -> &'static str {
        match self {
            Self::Agent => "agents",
            Self::Convention => "conventions",
        }
    }
}

/// One agent or convention of a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    pub key: &'static str,
    pub kind: Kind,
    pub active: bool,
    /// One stable sentence.
    pub reason: &'static str,
    /// The overlay the definition declares. A file at the default place is found by the caller.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlay: Option<String>,
}

/// The activation rule of an agent, without override.
#[derive(Debug, Clone, Copy)]
enum Rule {
    Always,
    Front,
    Back,
    FrontTests,
    BackTests,
    Remote,
}

const AGENTS: [(&str, Rule); 12] = [
    ("dev-back", Rule::Back),
    ("dev-front", Rule::Front),
    ("fixer", Rule::Always),
    ("lead-architect", Rule::Always),
    ("project-lead", Rule::Always),
    ("qa-back", Rule::BackTests),
    ("qa-front", Rule::FrontTests),
    ("review-accessibility", Rule::Front),
    ("review-code", Rule::Always),
    ("review-pr", Rule::Remote),
    ("review-release", Rule::Remote),
    ("review-security", Rule::Always),
];

const CONVENTIONS: [&str; 2] = ["e2e-tests", "unit-tests"];

/// Whether the agent changes no file: its definition gives it no tool to edit.
pub fn reports_only(key: &str) -> bool {
    key == "project-lead" || key.starts_with("review-")
}

/// Where the definition Spillway provides for the agent `key` is, in a project.
pub fn definition_path(key: &str) -> String {
    format!(".spillway/agents/{key}.md")
}

/// Where it was before: a project keeps it there until its next `upgrade`.
pub fn former_definition_path(key: &str) -> String {
    format!(".claude/agents/spillway-{key}.md")
}

/// Where the overlay of `key` is when the definition does not say.
pub fn default_overlay(key: &str) -> String {
    format!(".spillway/overlays/{key}.md")
}

/// The keys a definition may override.
pub fn keys() -> Catalog {
    Catalog {
        agents: AGENTS.iter().map(|(key, _)| key.to_string()).collect(),
        conventions: CONVENTIONS.iter().map(|key| key.to_string()).collect(),
    }
}

/// The two sides of a project. Unknown surfaces enable both.
struct Sides {
    unknown: bool,
    front: bool,
    back: bool,
}

fn sides(definition: &Value) -> Sides {
    match definition["project"]["surfaces"].as_array() {
        None => Sides {
            unknown: true,
            front: true,
            back: true,
        },
        Some(surfaces) => Sides {
            unknown: false,
            front: surfaces.iter().any(|s| s == "ui"),
            back: surfaces
                .iter()
                .any(|s| s == "service" || s == "library" || s == "cli"),
        },
    }
}

fn declared(value: &Value) -> bool {
    !value.is_null()
}

/// What the definition says of `key`, if it says anything.
fn item(definition: &Value, kind: Kind, key: &'static str, rule: (bool, &'static str)) -> Item {
    let entry = &definition[kind.table()][key];
    let (active, reason) = match entry["enabled"].as_bool() {
        Some(true) => (true, "override: enabled"),
        Some(false) => (false, "override: disabled"),
        None => rule,
    };
    let overlay = entry["overlay"]
        .as_str()
        .filter(|path| *path != TO_BE_DECIDED)
        .map(str::to_string);
    Item {
        key,
        kind,
        active,
        reason,
        overlay,
    }
}

fn convention_rule(definition: &Value, key: &str) -> (bool, &'static str) {
    let tests = &definition["tests"];
    match key {
        "unit-tests" if declared(&tests["unit"]) => (true, "tests.unit is declared"),
        "unit-tests" => (false, "tests.unit is not declared"),
        _ if declared(&tests["e2e"]) && declared(&definition["workspace"]["up"]) => {
            (true, "tests.e2e and workspace.up are declared")
        }
        _ if declared(&tests["e2e"]) && definition["workspace"]["containers"].is_object() => {
            (true, "tests.e2e and workspace.containers are declared")
        }
        _ => (false, "tests.e2e or workspace.up is not declared"),
    }
}

fn agent_rule(
    definition: &Value,
    sides: &Sides,
    testing: bool,
    rule: Rule,
) -> (bool, &'static str) {
    let front = match (sides.unknown, sides.front) {
        (true, _) => (true, "surfaces unknown"),
        (false, true) => (true, "surfaces includes ui"),
        (false, false) => (false, "surfaces has no ui"),
    };
    let back = match (sides.unknown, sides.back) {
        (true, _) => (true, "surfaces unknown"),
        (false, true) => (true, "surfaces includes service, library or cli"),
        (false, false) => (false, "surfaces has no service, library or cli"),
    };
    let tested = |side: (bool, &'static str)| match (side.0, testing) {
        (true, false) => (false, "no test convention active"),
        _ => side,
    };
    match rule {
        Rule::Always => (true, "always"),
        Rule::Front => front,
        Rule::Back => back,
        Rule::FrontTests => tested(front),
        Rule::BackTests => tested(back),
        Rule::Remote if declared(&definition["project"]["remote"]) => {
            (true, "project.remote is declared")
        }
        Rule::Remote => (false, "project.remote is not declared"),
    }
}

/// Every agent and convention of the catalogue for a definition, sorted by key. The definition is
/// the JSON tree of a valid one; keys the catalogue does not know are left to validation.
pub fn deduce(definition: &Value) -> Vec<Item> {
    let mut items: Vec<Item> = CONVENTIONS
        .iter()
        .map(|key| {
            let rule = convention_rule(definition, key);
            item(definition, Kind::Convention, key, rule)
        })
        .collect();
    let testing = items.iter().any(|i| i.active);
    let sides = sides(definition);
    items.extend(AGENTS.iter().map(|(key, rule)| {
        let rule = agent_rule(definition, &sides, testing, *rule);
        item(definition, Kind::Agent, key, rule)
    }));
    items.sort_by_key(|i| i.key);
    items
}

/// The same, as if the definition turned no agent on or off.
pub fn deduce_without_overrides(definition: &Value) -> Vec<Item> {
    let mut definition = definition.clone();
    for (key, _) in AGENTS {
        if let Some(entry) = definition
            .pointer_mut(&format!("/agents/{key}"))
            .and_then(Value::as_object_mut)
        {
            entry.remove("enabled");
        }
    }
    deduce(&definition)
}

/// Something allowed but probably not wanted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    /// The table and key concerned, e.g. `("agents", "review-code")`.
    pub at: (&'static str, &'static str),
    pub message: String,
    pub hint: &'static str,
}

/// The `agent_dependency` warnings of a deduction.
pub fn dependencies(items: &[Item]) -> Vec<Dependency> {
    let active = |key: &str| items.iter().any(|i| i.key == key && i.active);
    let mut found = Vec::new();
    for (convention, writers) in [
        ("unit-tests", &["qa-back", "qa-front"][..]),
        ("e2e-tests", &["qa-front"][..]),
    ] {
        if active(convention) && !writers.iter().any(|w| active(w)) {
            found.push(Dependency {
                at: ("conventions", convention),
                message: format!("{convention} is active, and no agent that writes its tests is"),
                hint: "enable a qa agent, or disable the convention",
            });
        }
    }
    let coding = ["dev-back", "dev-front", "fixer"];
    if !active("review-code") && coding.iter().any(|a| active(a)) {
        found.push(Dependency {
            at: ("agents", "review-code"),
            message: "agents write code, and review-code is disabled".into(),
            hint: "enable review-code",
        });
    }
    if !active("project-lead") {
        found.push(Dependency {
            at: ("agents", "project-lead"),
            message: "project-lead is disabled: nothing can split the work or write a brief".into(),
            hint: "enable project-lead",
        });
    }
    found
}

#[cfg(test)]
mod tests;
