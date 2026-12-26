//! Where the projects are (`<root>/[<group>/]<project>/repo`), and what must be true of the
//! machine before anything is changed there.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::Kind;

use super::files::{is_real_folder, private_folder};
use crate::machine::{read_bounded, Machine};
use crate::settings::{self, Settings, Source};

pub const GROUP_MARKER: &str = ".spillway-group";
/// Folder of a group that holds its shared context, not a project.
pub const GROUP_CONTEXT: &str = "context";
const MAX_NAME_LEN: usize = 100;

/// The layout of the machine these commands write (`spillway-migrate`).
const LAYOUT_VERSION: u32 = 5;
const LAYOUT_FILE: &str = "etc/spillway/layout-version";
const MIGRATION_LOCK: &str = "run/spillway/spillway-migrate.lock";
const REPO_LOCK: &str = ".local/state/spillway/repos.lock";
const WORKSPACES: &str = ".local/state/spillway/workspaces";

fn failure(message: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, message)
}

/// The folder of the projects. A wrong setting is an error: the default would be another place.
pub fn root(machine: &Machine, settings: &Settings) -> Result<PathBuf, ContractError> {
    let not_configured = |why: &str| ContractError::new(ErrorCode::NotConfigured, why);
    if let Source::Unreadable(..) = settings.source {
        return Err(not_configured("the settings file cannot be read"));
    }
    if settings.is_invalid(settings::ROOT) {
        return Err(not_configured(
            "invalid SPILLWAY_ROOT: it must be an absolute path without '..'",
        ));
    }
    settings
        .projects_root(machine)
        .ok_or_else(|| not_configured("the home folder cannot be found"))
}

/// Why nothing may be changed now: a migration is running, or the machine is not at the layout
/// these commands know. A local environment without a version was never migrated: it is fine.
pub fn check_layout(machine: &Machine, settings: &Settings) -> Result<(), ContractError> {
    if let Ok(lock) = fs::File::open(machine.path(MIGRATION_LOCK)) {
        if lock.try_lock_shared().is_err() {
            return Err(ContractError::new(
                ErrorCode::Busy,
                "a migration of this environment is in progress",
            ));
        }
    }
    let version = match read_bounded(&machine.path(LAYOUT_FILE), 32) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).trim().parse::<u32>().ok(),
        Err(e) if e.kind() == io::ErrorKind::NotFound && settings.kind == Kind::Local => {
            return Ok(())
        }
        Err(_) => None,
    };
    let advice = match version {
        Some(LAYOUT_VERSION) => return Ok(()),
        Some(v) if v < LAYOUT_VERSION => "the operator must run spillway-migrate apply",
        Some(_) => "the operator must update Spillway",
        None => "its layout version is unknown: the operator must run spillway-update",
    };
    Err(ContractError::new(
        ErrorCode::NotConfigured,
        format!("this environment is not at layout version {LAYOUT_VERSION}: {advice}"),
    )
    .detail("layout_version", version))
}

/// One change of the repositories at a time.
pub fn lock(machine: &Machine) -> Result<fs::File, ContractError> {
    let path = machine
        .in_home(REPO_LOCK)
        .ok_or_else(|| failure("the home folder cannot be found"))?;
    let file = path
        .parent()
        .map_or(Ok(()), private_folder)
        .and_then(|()| fs::OpenOptions::new().append(true).create(true).open(&path))
        .map_err(|e| failure(format!("cannot lock the repositories: {e}")))?;
    file.try_lock().map_err(|_| {
        ContractError::new(
            ErrorCode::Busy,
            "another command is changing the repositories",
        )
    })?;
    Ok(file)
}

/// A group or project name: one folder, nothing hidden in it.
pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && name != "."
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub fn is_group(folder: &Path) -> bool {
    folder.join(GROUP_MARKER).is_file()
}

/// The names of the groups, sorted.
pub fn groups(root: &Path) -> Vec<String> {
    let mut names: Vec<_> = crate::projects::folders(root)
        .into_iter()
        .filter(|folder| is_real_folder(folder) && is_group(folder))
        .filter_map(|folder| Some(folder.file_name()?.to_str()?.to_string()))
        .filter(|name| is_name(name))
        .collect();
    names.sort();
    names
}

/// One project folder of the root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub group: Option<String>,
    pub name: String,
}

impl Project {
    /// `[<group>/]<project>`.
    pub fn id(&self) -> String {
        match &self.group {
            Some(group) => format!("{group}/{}", self.name),
            None => self.name.clone(),
        }
    }

    pub fn folder(&self, root: &Path) -> PathBuf {
        match &self.group {
            Some(group) => root.join(group).join(&self.name),
            None => root.join(&self.name),
        }
    }

    pub fn clone_folder(&self, root: &Path) -> PathBuf {
        self.folder(root).join("repo")
    }

    /// Refuse a place where a symbolic link could lead out of the root.
    pub fn check_folders(&self, root: &Path) -> Result<(), ContractError> {
        let mut places = vec![self.folder(root), self.clone_folder(root)];
        places.extend(self.group.as_ref().map(|group| root.join(group)));
        for place in places {
            if fs::symlink_metadata(&place).is_ok() && !is_real_folder(&place) {
                return Err(failure(format!(
                    "{} is not a folder (a symbolic link?): nothing is done through it",
                    place.display()
                )));
            }
        }
        Ok(())
    }

    /// Refuse a group and a project sharing a name at the root.
    pub fn check_names(&self, root: &Path) -> Result<(), String> {
        match &self.group {
            Some(group) if is_real_folder(&root.join(group).join("repo")) => Err(format!(
                "'{group}' is already a project at the root; choose another group name"
            )),
            Some(_) if self.name == GROUP_CONTEXT => Err(format!(
                "'{GROUP_CONTEXT}' is the shared context of a group, not a project name"
            )),
            None if is_group(&root.join(&self.name)) => Err(format!(
                "'{}' is already a group; a project of that name must be in a group",
                self.name
            )),
            _ => Ok(()),
        }
    }
}

/// The folders that hold a clone, at the root and one level down in the groups.
pub fn projects(root: &Path) -> Vec<Project> {
    let mut found: Vec<_> = crate::projects::repos(root)
        .iter()
        .filter_map(|repo| {
            let mut parts = repo.strip_prefix(root).ok()?.iter().map(|p| p.to_str());
            let project = match (parts.next()??, parts.next()??, parts.next()) {
                (name, "repo", None) => Project {
                    group: None,
                    name: name.into(),
                },
                (group, name, Some(_)) => Project {
                    group: Some(group.into()),
                    name: name.into(),
                },
                _ => return None,
            };
            let named = is_name(&project.name) && project.group.as_deref().is_none_or(is_name);
            (named && project.check_folders(root).is_ok()).then_some(project)
        })
        .collect();
    found.sort_by_key(Project::id);
    found
}

/// The project called `reference`: `<group>/<project>`, or a bare name that only one has.
pub fn find(root: &Path, reference: &str) -> Result<Project, ContractError> {
    let all = projects(root);
    let matches: Vec<_> = if reference.contains('/') {
        all.into_iter().filter(|p| p.id() == reference).collect()
    } else {
        all.into_iter().filter(|p| p.name == reference).collect()
    };
    match matches.as_slice() {
        [project] => Ok(project.clone()),
        [] => Err(ContractError::new(
            ErrorCode::UnknownRepo,
            "no repository of that name on this environment (see repo list)",
        )),
        several => {
            let ids: Vec<_> = several.iter().map(Project::id).collect();
            Err(ContractError::invalid(format!(
                "several projects have that name: {}",
                ids.join(", ")
            ))
            .detail("candidates", ids))
        }
    }
}

/// The stored workspaces among those whose worktree would be at one of `worktrees` or in the
/// `worktrees/` folder of the project. A worktree folder has the slug of its workspace.
pub fn workspaces(
    machine: &Machine,
    project_folder: &Path,
    worktrees: &[PathBuf],
) -> Result<Vec<String>, ContractError> {
    let Some(state) = machine.in_home(WORKSPACES) else {
        return Err(failure("the home folder cannot be found"));
    };
    let mut names: Vec<_> = worktrees
        .iter()
        .filter_map(|path| path.file_name()?.to_str().map(String::from))
        .collect();
    match fs::read_dir(project_folder.join("worktrees")) {
        Ok(entries) => names.extend(
            entries
                .filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok()),
        ),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(failure(format!("cannot list the worktrees: {e}"))),
    }
    names.retain(|slug| state.join(format!("{slug}.workspace")).exists());
    names.sort();
    names.dedup();
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clone(root: &Path, path: &str) {
        fs::create_dir_all(root.join(path).join("repo")).unwrap();
    }

    fn group(root: &Path, name: &str) {
        fs::create_dir_all(root.join(name)).unwrap();
        fs::write(root.join(name).join(GROUP_MARKER), "").unwrap();
    }

    #[test]
    fn a_name_is_one_folder() {
        for good in ["demo", "my_site-2", ".github", "a.b"] {
            assert!(is_name(good), "{good}");
        }
        for bad in ["", ".", "..", "a/b", "a..b", "a b", &"a".repeat(101)] {
            assert!(!is_name(bad), "{bad}");
        }
    }

    #[test]
    fn projects_are_found_by_id_or_by_a_name_only_one_has() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        clone(root, "demo");
        clone(root, "grp/demo");
        clone(root, "grp/other");
        group(root, "grp");
        let ids: Vec<_> = projects(root).iter().map(Project::id).collect();
        assert_eq!(ids, ["demo", "grp/demo", "grp/other"]);
        assert_eq!(find(root, "other").unwrap().id(), "grp/other");
        assert_eq!(find(root, "grp/demo").unwrap().id(), "grp/demo");
        let error = find(root, "demo").unwrap_err();
        assert_eq!(error.details["candidates"].as_array().unwrap().len(), 2);
        for unknown in ["none", "../demo", "grp/none", "/demo"] {
            assert_eq!(
                find(root, unknown).unwrap_err().code,
                ErrorCode::UnknownRepo
            );
        }
    }

    #[test]
    fn a_group_and_a_project_do_not_share_a_name() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        clone(root, "demo");
        group(root, "grp");
        let project = |group: Option<&str>, name: &str| Project {
            group: group.map(Into::into),
            name: name.into(),
        };
        assert!(project(Some("demo"), "x").check_names(root).is_err());
        assert!(project(None, "grp").check_names(root).is_err());
        assert!(project(Some("grp"), "context").check_names(root).is_err());
        assert!(project(Some("grp"), "demo").check_names(root).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_project_is_not_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        fs::create_dir(&root).unwrap();
        clone(dir.path(), "outside");
        std::os::unix::fs::symlink(dir.path().join("outside"), root.join("linked")).unwrap();
        assert!(projects(&root).is_empty());
    }
}
