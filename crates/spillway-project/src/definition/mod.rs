//! Validation of the project definition, `.spillway/project.toml`
//! (`specs/spec-project-definition.md`, `specs/project-definition.schema.json`).
//!
//! The definition is untrusted input: it may come straight from a model. Validation is offline,
//! never executes anything, bounds the size and depth of what it reads, and never repeats a
//! rejected value in a message.

mod active;
mod agents;
mod containers;
mod env_file;
mod files;
mod github;
mod isolation;
mod migrate;
mod render;
mod rules;
pub(crate) mod schema;
mod secrets;
mod semantic;
mod source;
#[cfg(test)]
mod tests;

use std::io::Read;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;

pub use active::set_active_agents;
pub use agents::{agent_settings, AgentSettings, Isolation};
pub use containers::{workspace_containers, WorkspaceContainer, WorktreeAccess};
pub use env_file::{workspace_env_file, EnvFile};
pub use files::{DiskFiles, FileStatus, ProjectFiles};
pub use github::{
    github_settings, set_reviews, GithubRule, GithubSettings, PullRequestRule, ReviewChecks,
};
pub use isolation::{set_isolation, ISOLATIONS};
pub use migrate::{add_open_question, upgrade_tree, Upgraded, CURRENT_SCHEMA_VERSION};
pub use render::{render_for_model, render_human, render_json};
pub use rules::{read_rules, Action, Day, Rule, Trigger, RULES_PATH, RULES_SCHEMA_VERSION};
pub use secrets::suspicious_lines;

/// Path of the definition, relative to the project root.
pub const DEFINITION_PATH: &str = ".spillway/project.toml";
/// Path of the JSON form that is not accepted, relative to the project root.
pub const STRAY_JSON_PATH: &str = ".spillway/project.json";
/// Largest accepted definition file, in bytes.
pub const MAX_BYTES: usize = 64 * 1024;
/// Deepest accepted nesting; the root table counts as level 1.
pub const MAX_DEPTH: usize = 32;
/// Most errors, and most warnings, listed in one report. The last problem says how many were left
/// out, so nothing is hidden and hostile input cannot produce a huge report.
pub const MAX_LISTED: usize = 200;
/// Explicit marker of a fact that is not known yet.
pub const TO_BE_DECIDED: &str = "to-be-decided";

/// How strict the validation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Size limits, parsing and JSON Schema. Undecided facts are accepted.
    Draft,
    /// Draft, plus nothing left undecided, plus the semantic checks.
    Final,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// One problem. Serialises to the `--json` shape of the spec, which has no `file` key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub severity: Severity,
    /// Stable identifier of the kind of problem.
    pub code: String,
    #[serde(skip)]
    pub file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// JSON pointer; empty for the whole document. Key names over 100 characters are shortened.
    pub pointer: String,
    pub message: String,
    pub hint: String,
}

/// Agent and convention keys known to the installed catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    pub agents: Vec<String>,
    pub conventions: Vec<String>,
}

/// The keys of `tree` that the installed catalogue does not have, whatever the level.
pub fn unknown_keys(file_label: &str, tree: &Value) -> Vec<Problem> {
    let mut report = Report::new(file_label, None);
    if !deeper_than(tree, MAX_DEPTH) {
        semantic::catalogue_keys(tree, &crate::catalog::keys(), &mut report);
    }
    report.finish()
}

/// What the semantic checks may look at besides the definition itself.
#[derive(Clone, Copy, Default)]
pub struct Context<'a> {
    /// The project's files: working tree, or tree of a commit. Without them, a program given by
    /// path is reported as `command_unverified`; overlays and templates are not checked.
    pub files: Option<&'a dyn ProjectFiles>,
    /// Without a catalog, agent and convention keys are not checked.
    pub catalog: Option<&'a Catalog>,
}

/// Validate the definition found in `project_root/.spillway/`. Never executes anything.
///
/// A file that exists but cannot be read gives the code `io_error`.
pub fn validate_project(project_root: &Path, level: Level) -> Vec<Problem> {
    let stray = project_root
        .join(STRAY_JSON_PATH)
        .symlink_metadata()
        .is_ok();
    let text = match read_definition(&project_root.join(DEFINITION_PATH)) {
        Ok(text) => text,
        Err(ReadError::Missing) => {
            let hint = if stray {
                "only TOML is accepted: convert .spillway/project.json to .spillway/project.toml, then delete the JSON file"
            } else {
                "create it by hand or with the guided project creation (brief)"
            };
            return vec![file_problem(
                DEFINITION_PATH,
                "definition_missing",
                "the project definition does not exist",
                hint,
            )];
        }
        Err(ReadError::Io(message)) => {
            return vec![file_problem(
                DEFINITION_PATH,
                "io_error",
                &message,
                "make it a regular file readable by the current user",
            )]
        }
        Err(ReadError::TooLarge) => return with_stray(stray, vec![too_large(DEFINITION_PATH)]),
        Err(ReadError::NotUtf8) => {
            return with_stray(
                stray,
                vec![file_problem(
                    DEFINITION_PATH,
                    "definition_parse_error",
                    "the file is not valid UTF-8",
                    "save it as UTF-8 text",
                )],
            )
        }
    };
    let files = DiskFiles::new(project_root);
    let catalog = crate::catalog::keys();
    let context = Context {
        files: Some(&files),
        catalog: Some(&catalog),
    };
    with_stray(
        stray,
        validate_toml_with(DEFINITION_PATH, &text, level, &context),
    )
}

/// Validate a definition held in memory, without access to the project's files.
///
/// Use [`validate_toml_with`] to also check the files the definition refers to.
pub fn validate_toml(file_label: &str, text: &str, level: Level) -> Vec<Problem> {
    validate_toml_with(file_label, text, level, &Context::default())
}

/// [`validate_toml`], with the project's files and the agent catalog when they are known.
pub fn validate_toml_with(
    file_label: &str,
    text: &str,
    level: Level,
    context: &Context<'_>,
) -> Vec<Problem> {
    if text.len() > MAX_BYTES {
        return vec![too_large(file_label)];
    }
    if let Some(offset) = source::too_deep_at(text) {
        let mut report = Report::new(file_label, None);
        report.at_line(
            Some(source::Lines::new(text).line(offset)),
            "definition_too_deep",
            &too_deep_message(),
            TOO_DEEP_HINT,
        );
        return report.problems;
    }
    let document = match source::Document::parse(text) {
        Ok(document) => document,
        Err(error) => {
            let mut report = Report::new(file_label, None);
            report.at_line(
                error.line,
                "definition_parse_error",
                &format!("invalid TOML: {}", error.message),
                "fix the TOML syntax at this line: text goes between quotes, and there is no null (leave the field out)",
            );
            return report.problems;
        }
    };
    let mut report = Report::new(file_label, Some(&document));
    if let Some(tree) = document.to_tree(&mut report) {
        check_tree(&tree, level, context, &mut report);
    }
    report.finish()
}

/// Validate the JSON tree of a definition (a model's JSON answer, or the result of a migration).
/// Same problems and pointers as the TOML form, without line numbers.
pub fn validate_tree(
    file_label: &str,
    tree: &Value,
    level: Level,
    context: &Context<'_>,
) -> Vec<Problem> {
    let mut report = Report::new(file_label, None);
    if deeper_than(tree, MAX_DEPTH) {
        report.error(
            &[],
            "definition_too_deep",
            &too_deep_message(),
            TOO_DEEP_HINT,
        );
    } else {
        check_tree(tree, level, context, &mut report);
    }
    report.finish()
}

pub(crate) const TOO_DEEP_HINT: &str =
    "no field of the definition needs this much nesting; flatten it";

pub(crate) fn too_deep_message() -> String {
    format!("tables and lists are nested more than {MAX_DEPTH} levels deep")
}

/// Stops descending at the limit, so a hostile tree cannot exhaust the stack.
fn deeper_than(value: &Value, levels: usize) -> bool {
    match value {
        Value::Array(items) => levels == 0 || items.iter().any(|v| deeper_than(v, levels - 1)),
        Value::Object(map) => levels == 0 || map.values().any(|v| deeper_than(v, levels - 1)),
        _ => false,
    }
}

fn check_tree(tree: &Value, level: Level, context: &Context<'_>, report: &mut Report<'_>) {
    let version = &["schema_version".to_string()];
    if let Some(map) = tree.as_object() {
        match map.get("schema_version").map(Value::as_i64) {
            None => report.error(
                &[],
                "schema_version_missing",
                "missing required field \"schema_version\"",
                &format!("add schema_version = {CURRENT_SCHEMA_VERSION}"),
            ),
            // Another version means another schema: checking against this one would mislead.
            Some(Some(found)) if (0..CURRENT_SCHEMA_VERSION).contains(&found) => {
                return report.error(
                    version,
                    "definition_outdated",
                    &format!(
                        "the definition follows schema version {found}, this version of Spillway reads version {CURRENT_SCHEMA_VERSION}"
                    ),
                    "run `spillway-project upgrade`",
                )
            }
            Some(Some(found)) if found > CURRENT_SCHEMA_VERSION => {
                return report.error(
                    version,
                    "definition_too_new",
                    &format!(
                        "the definition follows schema version {found}, this version of Spillway reads version {CURRENT_SCHEMA_VERSION}"
                    ),
                    "update `spillway-project`",
                )
            }
            // Not a version number at all: the schema says what is expected.
            Some(_) => {}
        }
    }
    schema::check(tree, report);
    github::check(tree, report);
    if level == Level::Final {
        semantic::check(tree, context, report);
    }
}

enum ReadError {
    Missing,
    Io(String),
    TooLarge,
    NotUtf8,
}

fn read_definition(path: &Path) -> Result<String, ReadError> {
    let io = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => ReadError::Missing,
        kind => ReadError::Io(format!("cannot read the file: {kind}")),
    };
    // Checked before opening: opening a named pipe would block.
    if !path.metadata().map_err(io)?.is_file() {
        return Err(ReadError::Io("not a regular file".into()));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(io)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() > MAX_BYTES {
        return Err(ReadError::TooLarge);
    }
    String::from_utf8(bytes).map_err(|_| ReadError::NotUtf8)
}

pub(crate) fn file_problem(file: &str, code: &str, message: &str, hint: &str) -> Problem {
    let mut report = Report::new(file, None);
    report.error(&[], code, message, hint);
    report.problems.remove(0)
}

pub(crate) fn too_large(file: &str) -> Problem {
    file_problem(
        file,
        "definition_too_large",
        &format!("the file is larger than {MAX_BYTES} bytes"),
        "keep facts only: move long texts and scripts to their own files",
    )
}

fn with_stray(stray: bool, mut problems: Vec<Problem>) -> Vec<Problem> {
    if stray {
        problems.insert(
            0,
            file_problem(
                STRAY_JSON_PATH,
                "definition_ambiguous",
                "a JSON definition exists next to .spillway/project.toml",
                "delete .spillway/project.json: only the TOML file is read",
            ),
        );
    }
    problems
}

/// Collects problems of one file and maps pointers to lines.
struct Report<'a> {
    file: &'a str,
    document: Option<&'a source::Document<'a>>,
    problems: Vec<Problem>,
    errors: usize,
    warnings: usize,
}

impl<'a> Report<'a> {
    fn new(file: &'a str, document: Option<&'a source::Document<'a>>) -> Self {
        Report {
            file,
            document,
            problems: Vec::new(),
            errors: 0,
            warnings: 0,
        }
    }

    /// Count one more problem; `false` when there are too many to list it.
    fn count(&mut self, severity: Severity) -> bool {
        let count = match severity {
            Severity::Error => &mut self.errors,
            Severity::Warning => &mut self.warnings,
        };
        *count += 1;
        *count <= MAX_LISTED
    }

    fn error(&mut self, path: &[String], code: &str, message: &str, hint: &str) {
        self.push(Severity::Error, path, code, message, hint);
    }

    fn warning(&mut self, path: &[String], code: &str, message: &str, hint: &str) {
        self.push(Severity::Warning, path, code, message, hint);
    }

    fn push(&mut self, severity: Severity, path: &[String], code: &str, message: &str, hint: &str) {
        if !self.count(severity) {
            return;
        }
        self.problems.push(Problem {
            severity,
            code: code.to_string(),
            file: self.file.to_string(),
            line: self.document.and_then(|d| d.line_of(path)),
            pointer: pointer(path),
            message: render::printable(message),
            hint: render::printable(hint),
        });
    }

    fn at_line(&mut self, line: Option<u32>, code: &str, message: &str, hint: &str) {
        self.error(&[], code, message, hint);
        if let Some(problem) = self.problems.last_mut() {
            problem.line = line;
        }
    }

    /// Problems in the order of the file; those of other files stay last.
    fn finish(mut self) -> Vec<Problem> {
        let main = self.file;
        self.problems.sort_by_key(|p| (p.file != main, p.line));
        let omitted = self.errors + self.warnings - self.problems.len();
        if let (1.., Some(last)) = (omitted, self.problems.last_mut()) {
            last.message
                .push_str(&format!(" (and {omitted} more problems, not listed)"));
        }
        self.problems
    }
}

/// JSON pointer of a path. Long key names are shortened: no valid key needs more than 100
/// characters, and thousands of problems under a huge key must not multiply its size.
fn pointer(path: &[String]) -> String {
    let mut out = String::new();
    for segment in path {
        out.push('/');
        out.push_str(&shorten(segment).replace('~', "~0").replace('/', "~1"));
    }
    out
}

pub(crate) fn shorten(name: &str) -> String {
    match name.char_indices().nth(100) {
        Some((end, _)) => format!("{}…", &name[..end]),
        None => name.to_string(),
    }
}
