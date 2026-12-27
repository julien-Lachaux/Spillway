//! The projects of the environment: `<root>/[<group>/]<project>/repo`
//! (`specs/spec-spillway-layout.md`), read for what `environment.*` reports, and how a
//! definition asks its agents to be isolated.

use std::path::{Path, PathBuf};

/// How a project has its agents run: `agents.isolation` of its definition.
pub use spillway_project::definition::Isolation as Mode;

use spillway_common::environment::{Kind, Role};
use spillway_common::repository::IsolationRequired;

use crate::machine::{read_bounded, Machine};
use crate::settings::Settings;
use crate::trust::Trusted;
use crate::workspaces::git::Git;

const MAX_DEFINITION_BYTES: u64 = 64 * 1024;
/// Entries looked at in one folder.
const MAX_ENTRIES: usize = 1000;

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

/// Folders of the account that programs are not in, or that hold keys, tokens and what other
/// programs remember.
const PRIVATE: [&str; 12] = [
    ".aws",
    ".azure",
    ".config",
    ".docker",
    ".gnupg",
    ".kube",
    ".local/share/containers",
    ".local/share/keyrings",
    ".local/state",
    ".mozilla",
    ".password-store",
    ".ssh",
];
/// Refused with whatever holds them, beside [`PRIVATE`]: folders of many programs, and keys kept
/// beside a program.
const HELD: [&str; 6] = [
    ".cache",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    ".gem/credentials",
    ".local/bin",
    ".local/share",
];
const SYSTEM: [&str; 6] = ["/boot", "/dev", "/etc", "/proc", "/run", "/sys"];
const SYSTEM_HELD: [&str; 5] = ["/opt", "/usr/bin", "/usr/lib", "/usr/local/bin", "/var/lib"];

/// `path`, the links of its folders followed even when it is not there.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => canonical(parent).join(name),
        _ => path.to_path_buf(),
    })
}

/// Whether a folder, its links followed, holds more than the programs an agent may read: a folder of
/// the system or of the account, or something private. `root` is the folder of the projects.
pub fn holds_more(machine: &Machine, root: &Path, folder: &Path) -> bool {
    let in_home = |names: &[&str]| -> Vec<PathBuf> {
        let paths = names.iter().filter_map(|name| machine.in_home(name));
        paths.map(|path| canonical(&path)).collect()
    };
    let mut private = in_home(&PRIVATE);
    private.push(canonical(root));
    private.extend(SYSTEM.map(|path| canonical(Path::new(path))));
    let mut held = in_home(&HELD);
    held.extend(SYSTEM_HELD.map(|path| canonical(Path::new(path))));
    // The homes are there on some systems.
    let in_var = folder.starts_with("/var")
        && !machine
            .home
            .as_deref()
            .is_some_and(|home| folder.starts_with(canonical(home)));
    in_var
        || private.iter().any(|path| folder.starts_with(path))
        || private
            .iter()
            .chain(&held)
            .any(|path| path.starts_with(folder))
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

/// Whether agents of the shared account can reach more here than their own project: another one, or
/// what the other roles and a workstation hold. What cannot be told counts as shared.
pub fn is_shared(settings: &Settings, root: &Path) -> bool {
    settings.kind == Kind::Local
        || settings.roles().is_none_or(|roles| roles != [Role::Dev])
        || repos(root).len() != 1
}

/// Which agents of a repository, given by its identity, run only in a sandbox or a container.
pub fn isolation_required(
    settings: &Settings,
    trusted: &Trusted,
    root: &Path,
    repository: Option<&str>,
) -> IsolationRequired {
    if !trusted.trusts(repository) {
        IsolationRequired::Always
    } else if is_shared(settings, root) {
        IsolationRequired::TopLevel
    } else {
        IsolationRequired::Never
    }
}

/// How the clones of an environment stand with the list of the operator.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Trust {
    /// The projects without agents: untrusted, and in the standard mode.
    pub without_agents: Vec<String>,
    /// The trusted repositories that are not there: to clone, or misspelt.
    pub absent: Vec<String>,
}

pub async fn trust(trusted: &Trusted, root: &Path, git: &Git<'_>) -> Trust {
    let mut found = Trust::default();
    let mut there = Vec::new();
    for repo in repos(root) {
        let repository = git.repository(&repo).await.ok().flatten();
        let isolated = matches!(mode_of(&repo), Some(Mode::Sandbox | Mode::Container));
        if !isolated && !trusted.trusts(repository.as_deref()) {
            let name = repository.clone().or_else(|| name_of(&repo));
            found.without_agents.extend(name);
        }
        there.extend(repository);
    }
    found.without_agents.sort();
    let absent = |name: &&String| !there.iter().any(|t| t.eq_ignore_ascii_case(name));
    found.absent = trusted
        .repositories
        .iter()
        .filter(absent)
        .cloned()
        .collect();
    found
}

/// The name of a project, without its group, from its clone.
fn name_of(repo: &Path) -> Option<String> {
    Some(repo.parent()?.file_name()?.to_str()?.to_string())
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

    #[test]
    fn folders_of_programs_are_told_from_private_ones() {
        let dir = tempfile::tempdir().unwrap();
        // The home is behind a link, as on some systems.
        let real = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(real.join("real/me/.cargo/bin")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(real.join("real"), real.join("home")).unwrap();
        let machine = Machine {
            root: "/".into(),
            home: Some(real.join("home/me")),
            programs: None,
            uid: None,
            session: None,
        };
        let holds = |folder: PathBuf| holds_more(&machine, Path::new("/srv/projects"), &folder);
        for private in [
            "",
            ".aws",
            ".cache",
            ".cargo",
            ".config/gh",
            ".gnupg",
            ".gnupg/private-keys-v1.d",
            ".local/share/containers",
            ".local/share/containers/storage",
            ".local/state/spillway",
            ".ssh",
        ] {
            assert!(holds(real.join("real/me").join(private)), "{private}");
        }
        for programs in [
            ".cargo/bin",
            ".rustup",
            ".local/share/claude",
            ".cache/browsers",
        ] {
            assert!(!holds(real.join("real/me").join(programs)), "{programs}");
        }
        for system in [
            "/", "/dev", "/dev/shm", "/sys", "/sys/fs", "/var", "/var/log", "/srv",
        ] {
            assert!(holds(system.into()), "{system}");
        }
        for programs in ["/opt/node-22", "/srv/tools"] {
            assert!(!holds(programs.into()), "{programs}");
        }
        let elsewhere = Machine {
            home: Some("/var/home/me".into()),
            ..machine
        };
        let holds = |folder: &str| holds_more(&elsewhere, Path::new("/srv"), Path::new(folder));
        assert!(!holds("/var/home/me/.cargo/bin"));
        assert!(holds("/var/home/other/tools") && holds("/var/home/me/.ssh"));
    }

    const CONTAINER: &str = "[agents]\nisolation = \"container\"\n";

    #[test]
    fn the_environment_decides_which_agents_must_be_isolated() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        project(root, "group/demo", None);
        std::fs::write(root.join("group/.spillway-group"), "").unwrap();
        let required = |kind, text: &str| {
            let settings = Settings::parse(kind, "/conf".into(), text);
            isolation_required(
                &settings,
                &Trusted::of_settings(&settings),
                root,
                Some("github.com/acme/demo"),
            )
        };
        let (remote, local) = (Kind::Remote, Kind::Local);
        let trusted = "SPILLWAY_TRUSTED_REPOS=gitlab.com/a/b/c, github.com/Acme/demo\n";
        let dev = &format!("SPILLWAY_ROLES=dev\n{trusted}");
        // Its only project, on a machine that does nothing else.
        assert_eq!(required(remote, dev), IsolationRequired::Never);
        for (kind, text) in [
            (local, dev),
            (remote, &format!("SPILLWAY_ROLES=dev,runner\n{trusted}")),
            (remote, &format!("SPILLWAY_ROLES=what\n{trusted}")),
        ] {
            assert_eq!(required(kind, text), IsolationRequired::TopLevel, "{text}");
        }
        // Trusted by its repository only; a list that cannot be read trusts nothing.
        for list in [
            "github.com/acme/other",
            "gitlab.com/acme/demo",
            "demo",
            "acme/demo",
            "github.com/acme/*",
            "github.com/acme/demo, what",
            "https://github.com/acme/demo",
            ",",
        ] {
            let text = format!("SPILLWAY_ROLES=dev\nSPILLWAY_TRUSTED_REPOS={list}\n");
            assert_eq!(required(remote, &text), IsolationRequired::Always, "{list}");
        }
        let silent = "SPILLWAY_ROLES=dev\n";
        assert_eq!(required(remote, silent), IsolationRequired::Always);
        // A clone that does not tell its repository.
        let settings = Settings::parse(remote, "/conf".into(), dev);
        let unknown = isolation_required(&settings, &Trusted::of_settings(&settings), root, None);
        assert_eq!(unknown, IsolationRequired::Always);
        // A second project shares the machine.
        project(root, "two", Some(CONTAINER));
        assert_eq!(required(remote, dev), IsolationRequired::TopLevel);
    }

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
