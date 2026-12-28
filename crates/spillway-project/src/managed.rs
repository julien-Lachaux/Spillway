//! The managed set embedded in this release: `sync` and `upgrade` copy from here, so the checksum
//! of the binary covers these files too.
//!
//! PLACEHOLDER (Q3 of the spec): which files Spillway manages, and where, is not decided. Only the
//! pre-push hook is final. The brief prompt is not a managed file.

use crate::fingerprint;
use crate::lock::{Kind, ManagedFile};

pub struct Embedded {
    pub path: &'static str,
    pub kind: Kind,
    pub content: &'static str,
    pub executable: bool,
}

/// Where the managed hook is committed, for review and the drift check. It is never run from
/// there: a checkout could change what runs.
pub const HOOKS_DIR: &str = ".spillway/hooks";

/// The folder of the clone's common Git directory that holds the hook Git runs, and what
/// `core.hooksPath` must name.
pub const INSTALLED_HOOKS: &str = "spillway-hooks";

pub const PRE_PUSH: &str = include_str!("../hooks/pre-push");

macro_rules! agent {
    ($key:literal) => {
        Embedded {
            path: concat!(".spillway/agents/", $key, ".md"),
            kind: Kind::AgentDefinition,
            content: include_str!(concat!("../managed/agents/", $key, ".md")),
            executable: false,
        }
    };
}

/// Sorted by path. Every agent of the catalogue has its definition, active in the project or not.
pub const SET: &[Embedded] = &[
    Embedded {
        path: ".spillway/agent-instructions.md",
        kind: Kind::AgentInstructions,
        content: include_str!("../managed/agent-instructions.md"),
        executable: false,
    },
    agent!("dev-back"),
    agent!("dev-front"),
    agent!("fixer"),
    agent!("lead-architect"),
    agent!("project-lead"),
    agent!("qa-back"),
    agent!("qa-front"),
    agent!("review-accessibility"),
    agent!("review-code"),
    agent!("review-pr"),
    agent!("review-release"),
    agent!("review-security"),
    Embedded {
        path: ".spillway/hooks/pre-push",
        kind: Kind::Hook,
        content: PRE_PUSH,
        executable: true,
    },
    // PLACEHOLDER location (Q3); the content is the real schema.
    Embedded {
        path: ".spillway/schema/project-definition.schema.json",
        kind: Kind::Schema,
        content: include_str!("../../../specs/project-definition.schema.json"),
        executable: false,
    },
];

impl Embedded {
    pub fn sha256(&self) -> String {
        fingerprint::of_text(self.content.as_bytes()).expect("an embedded file is text")
    }

    pub fn entry(&self) -> ManagedFile {
        ManagedFile {
            path: self.path.into(),
            sha256: self.sha256(),
            kind: self.kind,
        }
    }
}

/// The only folders of a project where `upgrade` may delete a file: the lock is in the repository,
/// so a hand-edited one must not be able to have any file removed. The definitions of the agents
/// were in `.claude/`.
pub fn removable(path: &str) -> bool {
    path.starts_with(".spillway/") || path.starts_with(".claude/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::check_managed;

    /// A build on Windows from a CRLF checkout would write a hook that does not start.
    #[test]
    fn embedded_files_have_unix_line_endings() {
        for file in SET {
            assert!(!file.content.contains('\r'), "{} has a CR", file.path);
        }
    }

    #[test]
    fn whoever_writes_briefs_is_told_to_wait_for_the_approval_of_level_5() {
        for path in [
            ".spillway/agents/project-lead.md",
            ".spillway/agent-instructions.md",
        ] {
            let file = SET.iter().find(|f| f.path == path).unwrap();
            for rule in [
                "Never choose level 5",
                "awaiting-approval",
                "Never write the approval yourself",
            ] {
                assert!(file.content.contains(rule), "{path}: {rule}");
            }
            // The matrix picks the model, not a definition.
            assert!(!file.content.contains("\nmodel:"), "{path}");
        }
    }

    #[test]
    fn the_set_is_sorted_valid_and_without_the_brief_prompt() {
        assert!(SET.windows(2).all(|w| w[0].path < w[1].path));
        for f in SET {
            assert_eq!(check_managed(f.path), Ok(()));
            assert!(removable(f.path), "{}", f.path);
            assert!(!f.path.contains("brief"), "{}", f.path);
        }
    }

    #[test]
    fn every_catalogue_agent_has_one_definition_and_no_other_is_managed() {
        let mut keys = spillway_project::catalog::keys().agents;
        keys.sort();
        let defined: Vec<_> = definitions().map(|(key, _)| key.to_string()).collect();
        assert_eq!(defined, keys);
        for (key, file) in definitions() {
            assert_eq!(file.path, spillway_project::catalog::definition_path(key));
        }
    }

    #[test]
    fn a_definition_names_no_model_no_technology_and_only_writers_may_edit() {
        // Languages and test tools: the project chooses them.
        const TECHNOLOGIES: &str = "rust cargo python pytest javascript typescript node npm \
             jest vitest mocha playwright cypress selenium java junit kotlin swift ruby rspec \
             php phpunit golang scala dotnet";
        const WRITERS: [&str; 6] = [
            "dev-back",
            "dev-front",
            "fixer",
            "lead-architect",
            "qa-back",
            "qa-front",
        ];
        for (key, file) in definitions() {
            let (front, _) = file.content[4..]
                .split_once("\n---\n")
                .expect("front matter");
            assert!(
                front.starts_with(&format!("name: spillway-{key}\n")),
                "{key}"
            );
            assert!(!front.contains("\nmodel:"), "{key}");
            let tools = front
                .lines()
                .find_map(|l| l.strip_prefix("tools: "))
                .expect(key);
            let edits = tools.split(", ").any(|t| t == "Edit" || t == "Write");
            assert_eq!(edits, WRITERS.contains(&key), "{key}: {tools}");
            assert_eq!(
                tools.contains("Bash"),
                edits && key != "lead-architect",
                "{key}: {tools}"
            );
            assert!(
                file.content
                    .contains(&format!(".spillway/overlays/{key}.md")),
                "{key}"
            );
            assert!(
                file.content.contains(&format!("agents.{key}.overlay")),
                "{key}"
            );
        }
        let instructions = SET
            .iter()
            .find(|f| f.kind == Kind::AgentInstructions)
            .unwrap();
        for file in definitions().map(|(_, f)| f).chain([instructions]) {
            let words: std::collections::HashSet<String> = file
                .content
                .split(|c: char| !c.is_alphanumeric())
                .map(str::to_lowercase)
                .collect();
            for name in TECHNOLOGIES.split_whitespace() {
                assert!(!words.contains(name), "{}: {name}", file.path);
            }
        }
        for key in spillway_project::catalog::keys().conventions {
            assert!(
                instructions.content.contains(&format!("### {key}\n")),
                "{key}"
            );
        }
    }

    fn definitions() -> impl Iterator<Item = (&'static str, &'static Embedded)> {
        SET.iter().filter_map(|file| {
            let name = file.path.strip_prefix(".spillway/agents/")?;
            Some((name.strip_suffix(".md")?, file))
        })
    }
}
