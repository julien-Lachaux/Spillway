//! Migrations of the definition from one schema version to the next.
//!
//! Rules (see "Migration rules" in the spec):
//! - each step `N -> N+1` is a pure function on the JSON tree, frozen once released, with a
//!   fixture pair in `tests/fixtures/definition/migrations/`;
//! - a step never invents a fact: a new mandatory field that cannot be derived is written
//!   `"to-be-decided"`, with an entry in `open_questions`;
//! - a step never loses a value: it renames it, or moves it to an `open_questions` entry.
//!
//! A step sees untrusted input: it must leave alone what does not have the expected type.

use serde_json::{json, Value};

use super::{validate_tree, Context, Level, Problem, Report};

/// The one schema version this release reads and writes.
pub const CURRENT_SCHEMA_VERSION: i64 = 1;

/// One step: takes a tree of version `from`, returns a tree of version `from + 1`. The framework
/// writes `schema_version` itself.
pub(super) struct Migration {
    pub(super) from: i64,
    pub(super) apply: fn(Value) -> Value,
}

/// Every released step, oldest first. Version 1 is the first one, so there is none yet.
const MIGRATIONS: &[Migration] = &[];

/// Result of [`upgrade_tree`].
#[derive(Debug, Clone, PartialEq)]
pub struct Upgraded {
    /// The definition at the current version.
    pub tree: Value,
    /// `false` when it already was at the current version: leave the file untouched.
    pub changed: bool,
    /// Problems of the result at the draft level.
    pub problems: Vec<Problem>,
}

/// Bring a definition to the current schema version, then validate it as a draft.
///
/// Fails when there is no path from its version: missing or invalid version, version newer than
/// this release, or older than the oldest known step.
pub fn upgrade_tree(file_label: &str, tree: Value) -> Result<Upgraded, Vec<Problem>> {
    let (tree, changed) = migrate(file_label, tree, MIGRATIONS, CURRENT_SCHEMA_VERSION)?;
    let problems = validate_tree(file_label, &tree, Level::Draft, &Context::default());
    Ok(Upgraded {
        tree,
        changed,
        problems,
    })
}

pub(super) fn migrate(
    file_label: &str,
    mut tree: Value,
    steps: &[Migration],
    target: i64,
) -> Result<(Value, bool), Vec<Problem>> {
    let fail = |code: &str, message: String, hint: &str| {
        let mut report = Report::new(file_label, None);
        let path = match code {
            "schema_version_missing" => vec![],
            _ => vec!["schema_version".to_string()],
        };
        report.error(&path, code, &message, hint);
        Err(report.problems)
    };
    let mut version = match tree.get("schema_version") {
        None => {
            return fail(
                "schema_version_missing",
                "missing required field \"schema_version\"".into(),
                "add the schema version the definition was written for",
            )
        }
        Some(value) => match value.as_i64() {
            Some(version) if version >= 0 => version,
            _ => {
                return fail(
                    "schema_violation",
                    "must be a schema version number".into(),
                    "write the schema version the definition was written for",
                )
            }
        },
    };
    if version > target {
        return fail(
            "definition_too_new",
            format!("the definition follows schema version {version}, this version of Spillway writes version {target}"),
            "update `spillway-project`",
        );
    }
    let changed = version < target;
    while version < target {
        let Some(step) = steps.iter().find(|step| step.from == version) else {
            return fail(
                "definition_outdated",
                format!("no migration from schema version {version}"),
                "write the definition again for the current schema",
            );
        };
        tree = (step.apply)(tree);
        version += 1;
        if let Some(map) = tree.as_object_mut() {
            map.insert("schema_version".into(), version.into());
        }
    }
    Ok((tree, changed))
}

/// For migration steps: leave a question for the human, on the field it blocks if there is one.
///
/// Nothing is shortened: if the result breaks a limit, validating it says so.
pub fn add_open_question(tree: &mut Value, field: Option<&str>, question: &str) {
    let Some(map) = tree.as_object_mut() else {
        return;
    };
    let entry = match field {
        Some(field) => json!({ "field": field, "question": question }),
        None => json!({ "question": question }),
    };
    let questions = map.entry("open_questions").or_insert_with(|| json!([]));
    if let Some(questions) = questions.as_array_mut() {
        questions.push(entry);
    }
}
