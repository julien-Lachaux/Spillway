//! The environment file a project declares for its workspaces (`workspace.env_file`): Spillway
//! fills it in, so that two workspaces of the project never share a name or a port.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use super::{validate_toml, Level, Problem, Severity, DEFINITION_PATH};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EnvFile {
    /// Relative to the worktree.
    pub path: String,
    /// Values with their placeholders, not filled in.
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
}

impl EnvFile {
    /// Whether the approval of a command would cover the file: it is named by the argv, or listed
    /// in `reads`, itself or through a folder. Its content differs in each workspace, so no
    /// approval would hold.
    pub fn is_covered(&self, argv: &[String], reads: &[String]) -> bool {
        let is_it = |text: &str| text.strip_prefix("./").unwrap_or(text) == self.path;
        let named = argv.iter().any(|argument| {
            is_it(argument) || argument.split_once('=').is_some_and(|(_, v)| is_it(v))
        });
        named
            || reads.iter().any(|read| {
                self.path
                    .strip_prefix(read.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
    }
}

/// The environment file of a definition, or the errors that make the definition unusable.
pub fn workspace_env_file(text: &str) -> Result<Option<EnvFile>, Vec<Problem>> {
    let problems = validate_toml(DEFINITION_PATH, text, Level::Draft);
    if problems.iter().any(|p| p.severity == Severity::Error) {
        return Err(problems);
    }
    // Valid at the draft level: it parses, and has the shape of the schema.
    let Ok(tree) = toml::from_str::<Value>(text) else {
        return Err(problems);
    };
    match tree["workspace"].get("env_file") {
        None => Ok(None),
        Some(file) => serde_json::from_value(file.clone())
            .map(Some)
            .map_err(|_| problems),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n";

    fn codes(level: Level, more: &str) -> Vec<String> {
        validate_toml(DEFINITION_PATH, &format!("{HEAD}{more}"), level)
            .into_iter()
            .map(|p| p.code)
            .collect()
    }

    fn with_value(value: &str) -> String {
        format!("[workspace.env_file]\npath = \".env\"\nvariables = {{ A = '{value}' }}\n")
    }

    #[test]
    fn the_file_is_read_as_declared() {
        assert_eq!(workspace_env_file(HEAD), Ok(None));
        let text = format!("{HEAD}{}", with_value("{name}-x"));
        let file = workspace_env_file(&text).unwrap().unwrap();
        assert_eq!(file.path, ".env");
        assert_eq!(file.variables["A"], "{name}-x");
        assert!(workspace_env_file("nothing").is_err());
    }

    #[test]
    fn values_hold_only_known_placeholders_and_no_quote() {
        for good in [
            "",
            "plain value",
            "{slug}{name}{host}{url}",
            "postgres://localhost:{port:db}/app?x=1&y=$2#z",
        ] {
            assert_eq!(codes(Level::Draft, &with_value(good)), [""; 0], "{good}");
        }
        for bad in [
            "{port}",
            "{port:}",
            "{port:DB}",
            "{other}",
            "{",
            "}",
            "${A}",
            "a\\b",
        ] {
            assert_ne!(codes(Level::Draft, &with_value(bad)), [""; 0], "{bad}");
        }
        let text = "[workspace.env_file]\npath = \".env\"\nvariables = { A = \"it's\" }\n";
        assert_ne!(codes(Level::Draft, text), [""; 0]);
        let text = "[workspace.env_file]\npath = \".env\"\nvariables = { A = \"a\\nB=1\" }\n";
        assert_ne!(codes(Level::Draft, text), [""; 0]);
    }

    #[test]
    fn the_path_stays_in_the_worktree_and_the_names_are_the_projects() {
        for bad in [
            "path = \"../.env\"",
            "path = \"/etc/env\"",
            "",
            "path = \".env\"\nvariables = { SPILLWAY_X = \"1\" }",
            "path = \".env\"\nvariables = { lower = \"1\" }",
        ] {
            let text = format!("[workspace.env_file]\n{bad}\n");
            assert_ne!(codes(Level::Draft, &text), [""; 0], "{bad}");
        }
    }

    #[test]
    fn a_file_that_an_approval_would_cover_is_an_error() {
        let file = EnvFile {
            path: "docker/.env".into(),
            variables: BTreeMap::new(),
        };
        let list = |words: &[&str]| words.iter().map(ToString::to_string).collect::<Vec<_>>();
        for (argv, reads, covered) in [
            (&["tool", "up"][..], &["compose.yaml", "dock"][..], false),
            (&["tool", "docker/.env"], &[], true),
            (&["tool", "--env-file=./docker/.env"], &[], true),
            (&[], &["docker/.env"], true),
            (&[], &["docker"], true),
        ] {
            let found = file.is_covered(&list(argv), &list(reads));
            assert_eq!(found, covered, "{argv:?} {reads:?}");
        }
        let text = "[workspace]\nup = [\"tool\"]\nreads = [\".env\"]\n".to_string();
        let found = codes(Level::Final, &(text + &with_value("x")));
        assert!(found.contains(&"env_file_covered".to_string()), "{found:?}");
    }

    #[test]
    fn a_value_that_looks_like_a_secret_is_a_warning() {
        let text = "[workspace.env_file]\npath = \".env\"\nvariables = { API_TOKEN = \"abc\" }\n";
        assert_eq!(codes(Level::Final, text), ["secret_suspected"]);
    }
}
