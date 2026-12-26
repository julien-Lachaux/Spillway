//! The projects of the environment: `<root>/[<group>/]<project>/repo`
//! (`specs/spec-spillway-layout.md`), read for what `environment.*` reports, and how a
//! definition asks its agents to be isolated.

use std::path::{Path, PathBuf};

use crate::machine::{read_bounded, Machine};

const MAX_DEFINITION_BYTES: u64 = 64 * 1024;
/// Entries looked at in one folder.
const MAX_ENTRIES: usize = 1000;

/// How a project has its agents run: `agents.isolation` of its definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Under the account of the agents, like any program of it.
    Standard,
    Sandbox,
    Container,
}

/// How many projects have each mode.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct IsolationModes {
    pub sandbox: usize,
    pub container: usize,
    pub standard: usize,
    /// Definitions that cannot be read, counted in `standard`, the mode without protection.
    pub unreadable: usize,
}

impl IsolationModes {
    /// A `standard` agent owns every worktree, those of the isolated projects included.
    pub fn mixed(&self) -> bool {
        self.sandbox + self.container > 0 && self.standard > 0
    }

    pub fn message(&self) -> String {
        let isolated: Vec<String> = [(self.sandbox, "sandbox"), (self.container, "container")]
            .into_iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, mode)| format!("{count} {mode}"))
            .collect();
        let isolated = isolated.join(", ");
        let mut text = if self.mixed() {
            format!(
                "projects mix agent isolation modes ({isolated}, {} standard): the standard \
                 agents can reach every worktree, which cancels the protection of the others",
                self.standard
            )
        } else if !isolated.is_empty() {
            format!("every project isolates its agents ({isolated})")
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
        match mode_of(&repo) {
            Some(Mode::Standard) => modes.standard += 1,
            Some(Mode::Sandbox) => modes.sandbox += 1,
            Some(Mode::Container) => modes.container += 1,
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

/// Whether a folder, its links followed, holds more than the programs an agent may read: a folder of
/// the system or of the account, or something private. `root` is the folder of the projects.
pub fn holds_more(machine: &Machine, root: &Path, folder: &Path) -> bool {
    let homes = [
        ".config",
        ".local/bin",
        ".local/share",
        ".local/state",
        ".ssh",
    ];
    let in_home = homes.iter().filter_map(|p| machine.in_home(p));
    let system = [
        "/etc",
        "/usr/local/bin",
        "/usr/bin",
        "/usr/lib",
        "/var/lib",
        "/run",
        "/opt",
    ];
    let kept = in_home
        .chain(system.map(PathBuf::from))
        .chain([root.to_path_buf()]);
    let canonical = |path: PathBuf| std::fs::canonicalize(&path).unwrap_or(path);
    let wide = kept.map(canonical).any(|path| path.starts_with(folder));
    let private = [".ssh", ".config/spillway", ".local/state/spillway"]
        .iter()
        .filter_map(|p| machine.in_home(p))
        .chain([
            root.to_path_buf(),
            "/etc".into(),
            "/proc".into(),
            "/run".into(),
        ])
        .map(canonical)
        .any(|path| folder.starts_with(path));
    wide || private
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
fn mode_of(repo: &Path) -> Option<Mode> {
    let bytes = match read_bounded(&repo.join(".spillway/project.toml"), MAX_DEFINITION_BYTES) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Mode::Standard),
        Err(_) => return None,
    };
    mode(std::str::from_utf8(&bytes).ok()?)
}

/// `agents.isolation` of the text of a definition, `standard` when it says nothing. `None`: it
/// cannot be understood.
pub fn mode(definition: &str) -> Option<Mode> {
    let definition: toml::Table = definition.parse().ok()?;
    let isolation = match definition.get("agents") {
        Some(agents) => agents.as_table()?.get("isolation"),
        None => None,
    };
    match isolation.map(toml::Value::as_str) {
        None | Some(Some("standard")) => Some(Mode::Standard),
        Some(Some("sandbox")) => Some(Mode::Sandbox),
        Some(Some("container")) => Some(Mode::Container),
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
        assert!(modes.message().contains("(2 container)"));

        project(root, "three", None);
        let modes = isolation_modes(root);
        assert_eq!((modes.container, modes.standard), (2, 1));
        assert!(modes.mixed());
        assert!(modes.message().contains("2 container, 1 standard"));

        project(root, "three", Some("[agents]\nisolation = \"sandbox\"\n"));
        let modes = isolation_modes(root);
        assert!(!modes.mixed());
        assert!(modes.message().contains("(1 sandbox, 2 container)"));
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
