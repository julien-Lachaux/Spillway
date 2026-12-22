//! The session folder check of `workspace up` and `down` (`spec-spillway-env`, section 6): on the
//! command line, they run from the target workspace's worktree, from the main clone of its
//! project, or from a folder outside every clone and worktree. `rpc` calls have no session.
//!
//! It guards against an agent's mistake, not against a hostile one, which can change folder.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use spillway_common::envelope::{ContractError, ErrorCode};

use super::git::Git;
use super::project::{self, Project};
use super::store::canonical;
use super::Context;

/// A clone or one of its worktrees.
struct Place {
    project: String,
    dir: PathBuf,
    /// The main clone.
    main: bool,
    branch: Option<String>,
}

/// The workspace a command is about to change.
struct Target {
    project: String,
    /// `None`: the workspace does not exist yet.
    slug: Option<String>,
    worktree: Option<PathBuf>,
    branch: String,
}

/// Before `workspace up` changes anything.
pub async fn check_up(
    context: &Context<'_>,
    repo: &str,
    branch: &str,
) -> Result<(), ContractError> {
    let Some(place) = current(context).await? else {
        return Ok(());
    };
    let project = project::resolve(&context.root, repo)?;
    let stored = context.store.load_all()?;
    let existing = stored
        .records
        .into_iter()
        .find(|r| r.project == project.id && r.branch == branch);
    let (slug, worktree) = existing.map(|r| (r.slug, r.worktree)).unzip();
    let target = Target {
        project: project.id,
        slug,
        worktree,
        branch: branch.into(),
    };
    check(&place, &target)
}

/// Before `workspace down` changes anything.
pub async fn check_down(context: &Context<'_>, slug: &str) -> Result<(), ContractError> {
    let Some(place) = current(context).await? else {
        return Ok(());
    };
    let record = context.store.load(slug)?;
    let target = Target {
        project: record.project,
        slug: Some(record.slug),
        worktree: Some(record.worktree),
        branch: record.branch,
    };
    check(&place, &target)
}

/// Where the command was run from. `None`: not a session (`rpc`, or outside every project).
async fn current(context: &Context<'_>) -> Result<Option<Place>, ContractError> {
    let Some(dir) = &context.machine.session else {
        return Ok(None);
    };
    let git = Git::new(context.machine)?;
    let mut places = Vec::new();
    for project in project::all(&context.root) {
        places_of(&git, &project, &mut places).await;
    }
    Ok(locate(dir, places))
}

/// The clone, the worktrees Git knows (some made by hand, anywhere) and the folders of
/// `worktrees/`, which are still recognised when Git cannot answer.
async fn places_of(git: &Git<'_>, project: &Project, places: &mut Vec<Place>) {
    let listed = git.worktrees(&project.repo).await.unwrap_or_default();
    let place = |dir: PathBuf, main: bool, branch: Option<String>| Place {
        project: project.id.clone(),
        dir,
        main,
        branch,
    };
    let branch = listed.first().and_then(|e| e.branch.clone());
    places.push(place(project.repo.clone(), true, branch));
    let known: Vec<PathBuf> = listed.iter().map(|e| canonical(&e.path)).collect();
    for entry in listed.into_iter().skip(1) {
        places.push(place(entry.path, false, entry.branch));
    }
    let Ok(folders) = fs::read_dir(project.worktrees()) else {
        return;
    };
    for folder in folders.filter_map(Result::ok) {
        let real = folder.file_type().is_ok_and(|t| t.is_dir());
        if real && !known.contains(&canonical(&folder.path())) {
            places.push(place(folder.path(), false, None));
        }
    }
}

/// The innermost place holding `dir`. Paths are compared without links and by whole names, so
/// that `/a/demo-2` is not in `/a/demo`.
fn locate(dir: &Path, places: Vec<Place>) -> Option<Place> {
    let dir = canonical(dir);
    places
        .into_iter()
        .filter_map(|place| {
            let at = canonical(&place.dir);
            let depth = at.components().count();
            dir.starts_with(&at).then_some((depth, place))
        })
        .max_by_key(|(depth, _)| *depth)
        .map(|(_, place)| place)
}

fn allows(place: &Place, target: &Target) -> bool {
    if place.project != target.project {
        return false;
    }
    place.main
        || match &target.worktree {
            Some(worktree) => canonical(worktree) == canonical(&place.dir),
            None => place.branch.as_deref() == Some(target.branch.as_str()),
        }
}

fn check(place: &Place, target: &Target) -> Result<(), ContractError> {
    if allows(place, target) {
        return Ok(());
    }
    Err(refuse(place, target))
}

/// Every refusal goes through here: the journal entry of the contract is to be written here
/// once `spillway-log` exists.
fn refuse(place: &Place, target: &Target) -> ContractError {
    let other = if place.project != target.project {
        format!("the project {}", place.project)
    } else {
        "another workspace".into()
    };
    let message = format!(
        "this session is in the folder of {other}: run this from the worktree of the workspace, \
         or from the main clone of {}",
        target.project
    );
    crate::log(&format!(
        "warning: session_mismatch: refused from {}, nothing was changed",
        place.dir.display()
    ));
    let path = |p: &Path| Value::from(p.display().to_string());
    ContractError::new(ErrorCode::SessionMismatch, message)
        .detail(
            "session",
            json!({
                "project": place.project,
                "worktree": path(&place.dir),
                "branch": place.branch,
            }),
        )
        .detail(
            "target",
            json!({
                "project": target.project,
                "slug": target.slug,
                "worktree": target.worktree.as_deref().map(path),
                "branch": target.branch,
            }),
        )
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    /// `demo` with two worktrees, one of them inside the clone, and `demo-2` beside it.
    fn places(root: &Path) -> Vec<Place> {
        [
            ("demo", "demo/repo", true, "main"),
            ("demo", "demo/worktrees/feat", false, "feat"),
            ("demo", "demo/repo/nested", false, "other"),
            ("demo-2", "demo-2/repo", true, "main"),
        ]
        .map(|(project, dir, main, branch)| {
            fs::create_dir_all(root.join(dir).join("src")).unwrap();
            Place {
                project: project.into(),
                dir: root.join(dir),
                main,
                branch: Some(branch.into()),
            }
        })
        .into()
    }

    /// Whether `up` or `down` of the workspace of `demo`'s branch `feat` runs from `dir`;
    /// `None` when `dir` is not a session.
    fn from(root: &Path, dir: &str, exists: bool) -> Option<bool> {
        let target = Target {
            project: "demo".into(),
            slug: exists.then(|| "demo-feat".into()),
            worktree: exists.then(|| root.join("demo/worktrees/feat")),
            branch: "feat".into(),
        };
        locate(&root.join(dir), places(root)).map(|place| allows(&place, &target))
    }

    #[test]
    fn the_target_worktree_and_the_main_clone_are_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        places(root);
        for exists in [true, false] {
            for at in [
                "demo/worktrees/feat",
                "demo/worktrees/feat/src",
                "demo/repo",
                "demo/repo/src",
            ] {
                assert_eq!(from(root, at, exists), Some(true), "{at} {exists}");
            }
        }
    }

    #[test]
    fn another_workspace_or_project_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        places(root);
        for exists in [true, false] {
            for at in [
                "demo/repo/nested",
                "demo/repo/nested/src",
                "demo-2/repo/src",
            ] {
                assert_eq!(from(root, at, exists), Some(false), "{at} {exists}");
            }
        }
    }

    #[test]
    fn a_folder_outside_every_clone_and_worktree_is_not_a_session() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        places(root);
        fs::create_dir_all(root.join("demo/repo-2")).unwrap();
        for at in [".", "demo", "demo/worktrees", "demo/repo-2"] {
            assert_eq!(from(root, at, true), None, "{at}");
        }
    }

    #[test]
    fn links_are_followed_on_both_sides() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        places(&root);
        symlink(root.join("demo/worktrees/feat"), root.join("to-feat")).unwrap();
        symlink(root.join("demo-2/repo"), root.join("demo/repo/to-2")).unwrap();
        assert_eq!(from(&root, "to-feat/src", true), Some(true));
        assert_eq!(from(&root, "demo/repo/to-2", true), Some(false));
        // The projects themselves reached through a link.
        let linked = dir.path().join("linked");
        symlink(&root, &linked).unwrap();
        assert_eq!(from(&linked, "demo/worktrees/feat", true), Some(true));
    }
}
