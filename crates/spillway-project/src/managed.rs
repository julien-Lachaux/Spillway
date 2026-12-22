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

/// Where the managed hook lives, and what `core.hooksPath` must name.
pub const HOOKS_DIR: &str = ".spillway/hooks";

/// Sorted by path.
pub const SET: &[Embedded] = &[
    // PLACEHOLDER (Q3).
    Embedded {
        path: ".claude/agents/spillway-placeholder.md",
        kind: Kind::AgentDefinition,
        content: include_str!("../placeholders/agent-definition.md"),
        executable: false,
    },
    // PLACEHOLDER (Q3).
    Embedded {
        path: ".spillway/agent-instructions.md",
        kind: Kind::AgentInstructions,
        content: include_str!("../placeholders/agent-instructions.md"),
        executable: false,
    },
    Embedded {
        path: ".spillway/hooks/pre-push",
        kind: Kind::Hook,
        content: include_str!("../hooks/pre-push"),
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
/// so a hand-edited one must not be able to have any file removed.
pub fn removable(path: &str) -> bool {
    path.starts_with(".spillway/") || path.starts_with(".claude/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::check_managed;

    #[test]
    fn the_set_is_sorted_valid_and_without_the_brief_prompt() {
        assert!(SET.windows(2).all(|w| w[0].path < w[1].path));
        for f in SET {
            assert_eq!(check_managed(f.path), Ok(()));
            assert!(removable(f.path), "{}", f.path);
            assert!(!f.path.contains("brief"), "{}", f.path);
        }
    }
}
