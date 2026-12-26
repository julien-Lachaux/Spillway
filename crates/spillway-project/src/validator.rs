//! The project definition as `check` sees it: the library `spillway_project::definition`, on the
//! working tree or on the tree of a commit.

use std::cell::RefCell;

use spillway_project::definition::{
    self, validate_project, validate_toml_with, Context, FileStatus, Level, ProjectFiles,
};

use crate::output::{Problem, Severity};
use crate::paths::{DEFINITION, DEFINITION_JSON};
use crate::tree::{CommitTree, Entry, Tree, WorkTree};

const MAX_BYTES: u64 = definition::MAX_BYTES as u64;

/// Validate the definition of the working tree at the final level.
pub fn work_tree(tree: &WorkTree) -> Vec<Problem> {
    // The library follows symbolic links; here, as in a commit, the definition is a real file.
    if let Ok(Entry::NotAFile) = tree.read(DEFINITION, MAX_BYTES) {
        return vec![not_a_file()];
    }
    validate_project(&tree.root, Level::Final)
        .into_iter()
        .map(convert)
        .collect()
}

/// Validate the definition of a commit at the final level. Everything it refers to is read from
/// that commit too, never from the working tree.
pub fn commit(tree: &CommitTree) -> Vec<Problem> {
    read_commit(tree).unwrap_or_else(|p| vec![p])
}

fn read_commit(tree: &CommitTree) -> Result<Vec<Problem>, Problem> {
    // Only its presence matters: read none of it.
    let stray = tree.read(DEFINITION_JSON, 0)? != Entry::Missing;
    let mut problems = match tree.read(DEFINITION, MAX_BYTES)? {
        Entry::Missing => {
            let missing = Problem::error(
                "definition_missing",
                DEFINITION,
                format!("there is no project definition in {}.", tree.name()),
            );
            return Ok(vec![missing.fix(if stray {
                "Only TOML is accepted: convert .spillway/project.json to .spillway/project.toml, \
                 then delete the JSON file."
            } else {
                "Write it (see specs/spec-project-definition.md of Spillway) and commit it."
            })]);
        }
        Entry::NotAFile => vec![not_a_file()],
        Entry::TooLarge => vec![Problem::error(
            "definition_too_large",
            DEFINITION,
            format!("the file is larger than {MAX_BYTES} bytes."),
        )
        .fix("Keep facts only: move long texts and scripts to their own files.")],
        Entry::File(bytes) => match String::from_utf8(bytes) {
            Ok(text) => validate_text(tree, &text),
            Err(_) => vec![Problem::error(
                "definition_parse_error",
                DEFINITION,
                "the file is not valid UTF-8.",
            )
            .fix("Save it as UTF-8 text.")],
        },
    };
    if stray {
        problems.push(
            Problem::error(
                "definition_ambiguous",
                DEFINITION_JSON,
                "a JSON definition exists next to .spillway/project.toml.",
            )
            .fix("Delete it: only the TOML file is read."),
        );
    }
    Ok(problems)
}

fn validate_text(tree: &CommitTree, text: &str) -> Vec<Problem> {
    let files = CommitFiles {
        tree,
        failure: RefCell::new(None),
    };
    let catalog = spillway_project::catalog::keys();
    let context = Context {
        files: Some(&files),
        catalog: Some(&catalog),
    };
    let mut problems: Vec<_> = validate_toml_with(DEFINITION, text, Level::Final, &context)
        .into_iter()
        .map(convert)
        .collect();
    problems.extend(files.failure.into_inner());
    problems
}

fn not_a_file() -> Problem {
    Problem::error("definition_invalid", DEFINITION, "must be a regular file.")
}

/// The files of a commit, as the semantic checks see them.
struct CommitFiles<'a> {
    tree: &'a CommitTree,
    /// The first Git failure. `ProjectFiles` cannot return it, and a check that could not read
    /// the commit must not pass.
    failure: RefCell<Option<Problem>>,
}

impl CommitFiles<'_> {
    fn keep<T>(&self, result: Result<T, Problem>) -> Option<T> {
        result
            .map_err(|p| self.failure.borrow_mut().get_or_insert(p).clone())
            .ok()
    }
}

impl ProjectFiles for CommitFiles<'_> {
    fn status(&self, path: &str) -> FileStatus {
        self.keep(self.tree.status(path))
            .unwrap_or(FileStatus::Unknown)
    }

    fn read(&self, path: &str, limit: usize) -> Option<Vec<u8>> {
        self.keep(self.tree.read_linked(path, limit))
    }
}

pub fn convert(p: definition::Problem) -> Problem {
    Problem {
        severity: match p.severity {
            definition::Severity::Error => Severity::Error,
            definition::Severity::Warning => Severity::Warning,
        },
        code: p.code,
        path: p.file,
        line: p.line,
        pointer: p.pointer,
        message: sentence(p.message),
        fix: sentence(capitalised(p.hint)),
    }
}

/// Start a sentence with a capital, unless it starts with a name such as `project.name`.
fn capitalised(text: String) -> String {
    let word = text.split(' ').next().unwrap_or("");
    if word.is_empty() || !word.bytes().all(|b| b.is_ascii_lowercase()) {
        return text;
    }
    text[..1].to_ascii_uppercase() + &text[1..]
}

/// The library leaves out the full stop; here the message and the fix share one line.
fn sentence(mut text: String) -> String {
    if !text.is_empty() && !text.ends_with(['.', '!', '?']) {
        text.push('.');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_of_a_problem_is_kept() {
        let from = definition::Problem {
            severity: definition::Severity::Warning,
            code: "secret_suspected".into(),
            file: ".env.example".into(),
            line: Some(2),
            pointer: "/runs/env_template".into(),
            message: "looks like a secret".into(),
            hint: "remove it".into(),
        };
        let to = convert(from);
        assert_eq!(to.severity, Severity::Warning);
        assert_eq!(
            to.render(),
            "warning: .env.example:2:/runs/env_template: secret_suspected: \
             looks like a secret. Remove it."
        );
    }

    #[test]
    fn a_fix_that_starts_with_a_name_is_left_alone() {
        for text in ["project.name is the repository name", "", "Écrire", "été"] {
            assert_eq!(capitalised(text.into()), text);
        }
    }
}
