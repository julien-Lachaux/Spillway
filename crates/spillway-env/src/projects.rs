//! The projects of the environment: `<root>/[<group>/]<project>/repo`
//! (`specs/spec-spillway-layout.md`), read for what `environment.*` reports, and how a
//! definition asks its agents to be isolated.

use std::path::{Path, PathBuf};

use crate::machine::read_bounded;

const MAX_DEFINITION_BYTES: u64 = 64 * 1024;
/// Entries looked at in one folder.
const MAX_ENTRIES: usize = 1000;

/// How the agents of the projects run (`agents.isolation` of the project definitions).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct IsolationModes {
    pub container: usize,
    pub standard: usize,
    /// Definitions that cannot be read, counted in `standard`, the mode without protection.
    pub unreadable: usize,
}

impl IsolationModes {
    /// A `standard` agent owns every worktree, those of `container` projects included.
    pub fn mixed(&self) -> bool {
        self.container > 0 && self.standard > 0
    }

    /// Whether `environment.check` passes.
    pub fn ok(&self) -> bool {
        !self.mixed()
    }

    pub fn message(&self) -> String {
        let mut text = if self.mixed() {
            format!(
                "projects mix agent isolation modes ({} container, {} standard): the \
                 standard agents can reach every worktree, which cancels the protection of the \
                 others",
                self.container, self.standard
            )
        } else if self.container > 0 {
            format!(
                "every project runs its agents in containers ({})",
                self.container
            )
        } else {
            format!(
                "no project isolates its agents ({} standard)",
                self.standard
            )
        };
        if self.unreadable > 0 {
            text.push_str(&format!(
                "; {} project definitions cannot be read, counted as standard",
                self.unreadable
            ));
        }
        text
    }
}

pub fn isolation_modes(root: &Path) -> IsolationModes {
    let mut modes = IsolationModes::default();
    for repo in repos(root) {
        match uses_containers(&repo) {
            Some(true) => modes.container += 1,
            Some(false) => modes.standard += 1,
            None => {
                modes.standard += 1;
                modes.unreadable += 1;
            }
        }
    }
    modes
}

pub fn folders(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .take(MAX_ENTRIES)
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.is_dir())
        .collect()
}

/// The clones, at the root and one level down in the groups.
pub fn repos(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for folder in folders(root) {
        if folder.join(".spillway-group").is_file() {
            // The shared context may hold a folder of that name: it is not a project.
            let projects = folders(&folder)
                .into_iter()
                .filter(|p| !p.ends_with("context"));
            found.extend(projects.map(|p| p.join("repo")));
        } else {
            found.push(folder.join("repo"));
        }
    }
    found.retain(|repo| repo.is_dir());
    found
}

/// `None`: the definition is there but cannot be understood. The file is untrusted.
fn uses_containers(repo: &Path) -> Option<bool> {
    let bytes = match read_bounded(&repo.join(".spillway/project.toml"), MAX_DEFINITION_BYTES) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(false),
        Err(_) => return None,
    };
    asks_for_containers(std::str::from_utf8(&bytes).ok()?)
}

/// `agents.isolation` of the text of a definition, `standard` when it says nothing. `None`: it
/// cannot be understood.
pub fn asks_for_containers(definition: &str) -> Option<bool> {
    let definition: toml::Table = definition.parse().ok()?;
    let isolation = match definition.get("agents") {
        Some(agents) => agents.as_table()?.get("isolation"),
        None => None,
    };
    match isolation.map(toml::Value::as_str) {
        None | Some(Some("standard")) => Some(false),
        Some(Some("container")) => Some(true),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(root: &Path, path: &str, definition: Option<&str>) {
        let dir = root.join(path).join("repo/.spillway");
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(text) = definition {
            std::fs::write(dir.join("project.toml"), text).unwrap();
        }
    }

    const CONTAINER: &str = "[agents]\nisolation = \"container\"\n";

    #[test]
    fn projects_are_found_at_the_root_and_in_groups() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(isolation_modes(root), IsolationModes::default());
        assert!(!isolation_modes(&root.join("missing")).mixed());

        project(root, "one", Some(CONTAINER));
        project(root, "group/two", Some(CONTAINER));
        std::fs::write(root.join("group/.spillway-group"), "").unwrap();
        project(root, "group/context", Some(CONTAINER));
        std::fs::create_dir(root.join("not-a-project")).unwrap();
        std::fs::write(root.join("file"), "").unwrap();
        let modes = isolation_modes(root);
        assert_eq!((modes.container, modes.standard), (2, 0));
        assert!(!modes.mixed());
        assert!(modes.ok());
        assert!(modes.message().contains("in containers (2)"));

        project(root, "three", None);
        let modes = isolation_modes(root);
        assert_eq!((modes.container, modes.standard), (2, 1));
        assert!(modes.mixed());
        assert!(!modes.ok());
        assert!(modes.message().contains("2 container, 1 standard"));
    }

    #[test]
    fn an_unreadable_definition_counts_as_the_unprotected_mode() {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in [
            ("a", "not toml ["),
            ("b", "agents = 1"),
            ("c", "[agents]\nisolation = \"maybe\""),
            ("d", "[agents]\nisolation = 3"),
            ("e", &"#".repeat(MAX_DEFINITION_BYTES as usize + 1)),
        ] {
            project(dir.path(), name, Some(text));
        }
        project(dir.path(), "f", Some("[agents]\nreviewer = {}"));
        let modes = isolation_modes(dir.path());
        assert_eq!(
            (modes.container, modes.standard, modes.unreadable),
            (0, 6, 5)
        );
        assert!(modes.message().contains("5 project definitions"));
    }
}
