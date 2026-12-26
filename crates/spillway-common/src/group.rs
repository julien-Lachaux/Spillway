//! Results of the `group.*` commands (`specs/spec-groups.md`), and the rules of their values,
//! which the client applies before it asks.

use serde::{Deserialize, Serialize};

use crate::repository::DeployKey;

const MAX_NAME_LEN: usize = 100;
const MAX_DESCRIPTION_CHARS: usize = 500;

/// The shared context of a group: a repository cloned next to its projects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedContext {
    /// `<forge>/<owner>/<repo>`, the forge by its short name.
    pub remote: String,
    /// Where it is cloned, or will be.
    pub dir: String,
    pub cloned: bool,
    /// The commit checked out. `None` until cloned, and for an empty repository.
    pub commit: Option<String>,
    /// UTC, RFC 3339.
    pub last_fetch: Option<String>,
    pub key: DeployKey,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    /// Empty when there is none.
    pub description: String,
    pub context: Option<SharedContext>,
    /// `<group>/<project>`, of this environment.
    pub projects: Vec<String>,
    /// UTC, RFC 3339. `None`: the group was made without `group.set`.
    pub updated_at: Option<String>,
}

/// `group.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupList {
    pub groups: Vec<Group>,
}

/// `group.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedGroup {
    #[serde(flatten)]
    pub group: Group,
    /// Fingerprint of the key of the former context, to delete on the forge.
    pub removed_key: Option<String>,
}

/// The name of a new group.
pub fn is_new_name(name: &str) -> bool {
    name.len() <= MAX_NAME_LEN
        && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// One short line that displays as it is written.
pub fn is_description(text: &str) -> bool {
    let misleading = |c: char| {
        c.is_control()
            || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}')
    };
    text.chars().count() <= MAX_DESCRIPTION_CHARS && !text.chars().any(misleading)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_name_is_a_plain_lowercase_folder_name() {
        for good in ["shop", "a", "9-lives", &"a".repeat(100)] {
            assert!(is_new_name(good), "{good}");
        }
        for bad in [
            "",
            "-shop",
            "Shop",
            "my shop",
            "a/b",
            "..",
            ".git",
            "é",
            &"a".repeat(101),
        ] {
            assert!(!is_new_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_description_is_one_short_line() {
        for good in ["", "Site public et API : « boutique ».", &"é".repeat(500)] {
            assert!(is_description(good), "{good}");
        }
        for bad in ["a\nb", "a\u{1b}[2J", "a\u{202e}b", &"a".repeat(501)] {
            assert!(!is_description(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_saved_group_is_the_group_and_the_key_to_delete() {
        let value = serde_json::json!({
            "name": "shop", "description": "", "context": null, "projects": [],
            "updated_at": null, "removed_key": "SHA256:x",
        });
        let saved: SavedGroup = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(saved).unwrap(), value);
    }
}
