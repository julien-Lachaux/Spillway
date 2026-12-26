//! The reaction rules of a project, `.spillway/rules.toml` (`specs/spec-rules.md`,
//! `specs/project-rules.schema.json`): on an event, start an agent or a run.
//!
//! The file only defines them. Whether a rule is enabled, and where, is the operator's choice,
//! kept by the orchestrator: this library refuses a file that tries to say it.

use std::sync::OnceLock;

use jsonschema::Validator;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::source::{self, Document, Lines};
use super::{
    schema, secrets, too_deep_message, Problem, Report, Severity, MAX_BYTES, TOO_DEEP_HINT,
};
use crate::catalog::{self, Item, Kind};

/// Path of the rules, relative to the project root.
pub const RULES_PATH: &str = ".spillway/rules.toml";
pub const RULES_SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = include_str!("../../../../specs/project-rules.schema.json");

pub(crate) fn rules_schema() -> &'static Value {
    static PARSED: OnceLock<Value> = OnceLock::new();
    PARSED.get_or_init(|| serde_json::from_str(SCHEMA).expect("the embedded schema is JSON"))
}

fn validator() -> &'static Validator {
    static COMPILED: OnceLock<Validator> = OnceLock::new();
    COMPILED.get_or_init(|| schema::compile(rules_schema()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub name: String,
    pub title: String,
    pub trigger: Trigger,
    pub action: Action,
}

/// The event that starts a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
pub enum Trigger {
    /// New commits on a branch; no pattern: the base branch of the project.
    Push { branches: Vec<String> },
    /// A pull request is opened.
    PullRequest,
    Schedule {
        /// `HH:MM`.
        at: String,
        /// Empty: every day.
        days: Vec<Day>,
        /// An IANA name.
        timezone: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Day {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

/// The one thing a rule starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Action {
    Agent {
        agent: String,
        level: u32,
        instructions: String,
    },
    Run {
        argv: Vec<String>,
    },
}

impl Rule {
    /// The agent the rule starts, if it is not a run.
    pub fn agent(&self) -> Option<&str> {
        match &self.action {
            Action::Agent { agent, .. } => Some(agent),
            Action::Run { .. } => None,
        }
    }
}

impl Trigger {
    /// Whether a push on `branch` starts the rule, `base` being the project's base branch.
    pub fn watches(&self, branch: &str, base: &str) -> bool {
        let Self::Push { branches } = self else {
            return false;
        };
        if branches.is_empty() {
            return branch == base;
        }
        branches
            .iter()
            .any(|pattern| match pattern.strip_suffix('*') {
                Some(start) => branch.starts_with(start),
                None => branch == pattern,
            })
    }
}

/// The file, once it is known to follow the schema.
#[derive(Deserialize)]
struct Written {
    title: String,
    on: String,
    #[serde(default)]
    branches: Vec<String>,
    at: Option<String>,
    #[serde(default)]
    days: Vec<Day>,
    timezone: Option<String>,
    agent: Option<String>,
    level: Option<u32>,
    instructions: Option<String>,
    run: Option<Vec<String>>,
}

/// The rules of a file, sorted by name, and its problems. No rule when there is an error: a file
/// that is half understood starts nothing.
///
/// `agents` is what [`catalog::deduce`] gives for the project, when its definition can be read: a
/// rule that names an inactive agent is then a warning.
pub fn read_rules(text: &str, agents: Option<&[Item]>) -> (Vec<Rule>, Vec<Problem>) {
    let mut problems = Vec::new();
    let mut rules = Vec::new();
    if text.len() > MAX_BYTES {
        problems.push(super::too_large(RULES_PATH));
    } else if let Some(offset) = source::too_deep_at(text) {
        let mut report = Report::new(RULES_PATH, None);
        report.at_line(
            Some(Lines::new(text).line(offset)),
            "definition_too_deep",
            &too_deep_message(),
            TOO_DEEP_HINT,
        );
        problems = report.finish();
    } else {
        match Document::parse(text) {
            Err(error) => {
                let mut report = Report::new(RULES_PATH, None);
                report.at_line(
                    error.line,
                    "definition_parse_error",
                    &format!("invalid TOML: {}", error.message),
                    "fix the TOML syntax at this line",
                );
                problems = report.finish();
            }
            Ok(document) => {
                let mut report = Report::new(RULES_PATH, Some(&document));
                if let Some(tree) = document.to_tree(&mut report) {
                    rules = check(&tree, agents, &mut report);
                }
                problems = report.finish();
            }
        }
    }
    // The reader is shared with the definition; the codes say which file is wrong.
    for problem in &mut problems {
        if let Some(rest) = problem.code.strip_prefix("definition_") {
            problem.code = format!("rules_{rest}");
        }
    }
    if problems.iter().any(|p| p.severity == Severity::Error) {
        rules.clear();
    }
    (rules, problems)
}

fn check(tree: &Value, agents: Option<&[Item]>, report: &mut Report<'_>) -> Vec<Rule> {
    if let Some(found) = tree["schema_version"].as_i64() {
        if found > RULES_SCHEMA_VERSION {
            // Another version means another schema: checking against this one would mislead.
            report.error(
                &["schema_version".to_string()],
                "rules_too_new",
                &format!(
                    "the rules follow schema version {found}, this version of Spillway reads \
                     version {RULES_SCHEMA_VERSION}"
                ),
                "update `spillway-project`",
            );
            return Vec::new();
        }
    } else if tree.get("schema_version").is_none() {
        report.error(
            &[],
            "schema_version_missing",
            "missing required field \"schema_version\"",
            &format!("add schema_version = {RULES_SCHEMA_VERSION}"),
        );
    }
    let errors = report.errors;
    schema::check_with(rules_schema(), validator(), tree, report);
    secrets::check_tree(tree, report);
    if report.errors > errors {
        return Vec::new();
    }
    let Some(entries) = tree["rules"].as_object() else {
        return Vec::new();
    };
    let mut rules: Vec<Rule> = entries
        .iter()
        .filter_map(|(name, entry)| {
            let written = Written::deserialize(entry).ok()?;
            rule(name, written, agents, report)
        })
        .collect();
    rules.sort_by(|a, b| a.name.cmp(&b.name));
    rules
}

/// What the schema cannot say in words that help: which fields go together.
fn rule(
    name: &str,
    written: Written,
    agents: Option<&[Item]>,
    report: &mut Report<'_>,
) -> Option<Rule> {
    let errors = report.errors;
    let at = |field: &str| {
        let mut path = vec!["rules".to_string(), name.to_string()];
        if !field.is_empty() {
            path.push(field.to_string());
        }
        path
    };
    let push = written.on == "push";
    let schedule = written.on == "schedule";
    let agent = written.agent.is_some();
    for (field, there, fits, only) in [
        (
            "branches",
            !written.branches.is_empty(),
            push,
            "on = \"push\"",
        ),
        ("at", written.at.is_some(), schedule, "on = \"schedule\""),
        (
            "days",
            !written.days.is_empty(),
            schedule,
            "on = \"schedule\"",
        ),
        (
            "timezone",
            written.timezone.is_some(),
            schedule,
            "on = \"schedule\"",
        ),
        ("level", written.level.is_some(), agent, "agent"),
        (
            "instructions",
            written.instructions.is_some(),
            agent,
            "agent",
        ),
    ] {
        if there && !fits {
            report.error(
                &at(field),
                "rule_field_unused",
                &format!("this field only goes with {only}"),
                "remove it",
            );
        }
    }
    let trigger = match written.on.as_str() {
        "push" => Trigger::Push {
            branches: written.branches,
        },
        "pull-request" => Trigger::PullRequest,
        _ => {
            if written.at.is_none() {
                report.error(
                    &at(""),
                    "rule_incomplete",
                    "a schedule needs its time",
                    "add at = \"03:00\"",
                );
            }
            Trigger::Schedule {
                at: written.at.unwrap_or_default(),
                days: written.days,
                timezone: written.timezone.unwrap_or_else(|| "UTC".into()),
            }
        }
    };
    let action = match (written.agent, written.run) {
        (Some(agent), None) => {
            check_agent(&agent, schedule, &at("agent"), agents, report);
            let (Some(level), Some(instructions)) = (written.level, written.instructions) else {
                report.error(
                    &at(""),
                    "rule_incomplete",
                    "a rule that starts an agent needs `level` and `instructions`",
                    "add the level of the task and what the agent is asked to do",
                );
                return None;
            };
            Action::Agent {
                agent,
                level,
                instructions,
            }
        }
        (None, Some(argv)) => Action::Run { argv },
        _ => {
            report.error(
                &at(""),
                "rule_action",
                "a rule starts exactly one thing",
                "write either `agent`, or `run`",
            );
            return None;
        }
    };
    (report.errors == errors).then(|| Rule {
        name: name.to_string(),
        title: written.title,
        trigger,
        action,
    })
}

fn check_agent(
    agent: &str,
    schedule: bool,
    at: &[String],
    agents: Option<&[Item]>,
    report: &mut Report<'_>,
) {
    let known = catalog::keys().agents;
    if !known.iter().any(|key| key == agent) {
        return report.error(
            at,
            "unknown_agent",
            "the catalogue has no such agent",
            &format!("the agents are {}", known.join(", ")),
        );
    }
    // Its own commits, once pushed, would start it again.
    if !schedule && !catalog::reports_only(agent) {
        report.error(
            at,
            "rule_agent_writes",
            "an agent that changes files cannot be started by a push or a pull request: its own \
             commits would start it again",
            "name an agent that only reports (review-*, project-lead), or use on = \"schedule\"",
        );
    }
    let inactive = agents.is_some_and(|items| {
        items
            .iter()
            .any(|i| i.kind == Kind::Agent && i.key == agent && !i.active)
    });
    if inactive {
        report.warning(
            at,
            "rule_agent_inactive",
            "this agent is not active in the project: the rule will not start",
            "enable the agent in .spillway/project.toml, or name another one",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = r#"
schema_version = 1

[rules.security-on-push]
title = "Security analysis on each push"
on = "push"
branches = ["main", "release/*"]
agent = "review-security"
level = 3
instructions = "Look for secrets."

[rules.nightly-deps]
title = "Dependencies"
on = "schedule"
at = "03:00"
days = ["mon"]
timezone = "Europe/Paris"
run = ["cargo", "audit"]

[rules.review-pr]
title = "Pull request review"
on = "pull-request"
agent = "review-pr"
level = 2
instructions = "Review it."
"#;

    fn codes(text: &str) -> Vec<String> {
        let (rules, problems) = read_rules(text, None);
        assert_eq!(rules, [], "an error leaves no rule: {text}");
        problems.into_iter().map(|p| p.code).collect()
    }

    /// A file of one rule, `body` being its fields besides the title.
    fn one(body: &str) -> String {
        format!("schema_version = 1\n[rules.a]\ntitle = \"A\"\n{body}\n")
    }

    #[test]
    fn the_schema_is_valid_and_so_are_its_examples() {
        jsonschema::draft202012::meta::validate(rules_schema()).unwrap();
        let fields = rules_schema()["$defs"]["rule"]["properties"].as_object();
        for (name, field) in fields.unwrap() {
            let validator = schema::compile(field);
            for example in field["examples"].as_array().unwrap() {
                assert!(validator.is_valid(example), "{name}: {example}");
            }
        }
    }

    #[test]
    fn a_full_file_gives_its_rules_sorted_by_name() {
        let (rules, problems) = read_rules(FULL, None);
        assert_eq!(problems, []);
        let names: Vec<_> = rules.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["nightly-deps", "review-pr", "security-on-push"]);
        assert_eq!(
            rules[0].trigger,
            Trigger::Schedule {
                at: "03:00".into(),
                days: vec![Day::Mon],
                timezone: "Europe/Paris".into()
            }
        );
        assert_eq!(rules[0].agent(), None);
        assert_eq!(rules[2].agent(), Some("review-security"));
        // What the orchestrator keeps and gives back is the same rule.
        let json = serde_json::to_value(&rules).unwrap();
        assert_eq!(json[1]["trigger"]["event"], "pull-request");
        assert_eq!(serde_json::from_value::<Vec<Rule>>(json).unwrap(), rules);
    }

    #[test]
    fn a_push_is_watched_by_name_or_by_start() {
        let push = |branches: &[&str]| Trigger::Push {
            branches: branches.iter().map(|b| b.to_string()).collect(),
        };
        for (branches, branch, watched) in [
            (&[][..], "main", true),
            (&[], "dev", false),
            (&["dev"], "main", false),
            (&["release/*"], "release/1", true),
            (&["release/*"], "releases", false),
            (&["*"], "any", true),
        ] {
            let trigger = push(branches);
            assert_eq!(trigger.watches(branch, "main"), watched, "{branches:?}");
        }
        assert!(!Trigger::PullRequest.watches("main", "main"));
    }

    #[test]
    fn what_does_not_hold_together_is_refused() {
        let agent = "agent = \"review-code\"\nlevel = 2\ninstructions = \"x\"";
        for (body, code) in [
            ("on = \"push\"".to_string(), "rule_action"),
            (
                format!("on = \"push\"\n{agent}\nrun = [\"x\"]"),
                "rule_action",
            ),
            (
                "on = \"push\"\nagent = \"review-code\"".into(),
                "rule_incomplete",
            ),
            ("on = \"schedule\"\nrun = [\"x\"]".into(), "rule_incomplete"),
            (
                "on = \"push\"\nat = \"03:00\"\nrun = [\"x\"]".into(),
                "rule_field_unused",
            ),
            (
                "on = \"push\"\nlevel = 2\nrun = [\"x\"]".into(),
                "rule_field_unused",
            ),
            (
                format!("on = \"pull-request\"\nbranches = [\"main\"]\n{agent}"),
                "rule_field_unused",
            ),
            (
                "on = \"push\"\nagent = \"nobody\"\nlevel = 1\ninstructions = \"x\"".into(),
                "unknown_agent",
            ),
            (
                "on = \"push\"\nagent = \"fixer\"\nlevel = 1\ninstructions = \"x\"".into(),
                "rule_agent_writes",
            ),
            (
                "on = \"schedule\"\nat = \"25:00\"\nrun = [\"x\"]".into(),
                "schema_violation",
            ),
            // The operator's choice, never the project's.
            (
                "on = \"push\"\nenabled = true\nrun = [\"x\"]".into(),
                "schema_violation",
            ),
        ] {
            assert_eq!(codes(&one(&body)), [code], "{body}");
        }
    }

    #[test]
    fn a_writing_agent_may_be_scheduled() {
        let body = "on = \"schedule\"\nat = \"03:00\"\nagent = \"fixer\"\nlevel = 1\n\
                    instructions = \"x\"";
        let (rules, problems) = read_rules(&one(body), None);
        assert_eq!((rules.len(), problems.len()), (1, 0));
    }

    #[test]
    fn an_inactive_agent_is_a_warning_and_the_rule_stays() {
        let items = catalog::deduce(&serde_json::json!({
            "project": {"name": "a"}, "agents": {"review-security": {"enabled": false}}
        }));
        let (rules, problems) = read_rules(FULL, Some(&items));
        assert_eq!(rules.len(), 3);
        // review-pr is inactive too: the project has no remote.
        let found: Vec<_> = problems
            .iter()
            .map(|p| (p.severity, p.code.as_str(), p.pointer.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                (
                    Severity::Warning,
                    "rule_agent_inactive",
                    "/rules/security-on-push/agent"
                ),
                (
                    Severity::Warning,
                    "rule_agent_inactive",
                    "/rules/review-pr/agent"
                ),
            ]
        );
    }

    #[test]
    fn broken_and_hostile_files_are_refused_by_their_own_codes() {
        for (text, code) in [
            ("not toml [".to_string(), "rules_parse_error"),
            ("x".repeat(MAX_BYTES + 1), "rules_too_large"),
            (format!("a = {}", "[".repeat(1000)), "rules_too_deep"),
            ("schema_version = 2\n[rules]".into(), "rules_too_new"),
            ("[rules]".into(), "schema_version_missing"),
            (
                "schema_version = 1\n[rules.\"A b\"]\ntitle = \"a\"\non = \"push\"\nrun = [\"x\"]"
                    .into(),
                "schema_violation",
            ),
        ] {
            assert_eq!(codes(&text), [code]);
        }
    }

    #[test]
    fn a_rejected_value_is_never_repeated() {
        let (_, problems) = read_rules(&one("on = \"hunter2-secret\"\nrun = [\"x\"]"), None);
        assert!(!format!("{problems:?}").contains("hunter2"));
        let token = "ghp_0123456789abcdefABCDEF0123456789abcd";
        let body = format!("on = \"push\"\nrun = [\"x\", \"{token}\"]");
        let (_, problems) = read_rules(&one(&body), None);
        assert_eq!(problems[0].code, "secret_suspected");
        assert!(!format!("{problems:?}").contains(token));
    }
}
