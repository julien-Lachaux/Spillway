//! `worktree.list|remove` and `route.list|remove`: what is there, including what was made by
//! hand or left by an interruption.

use std::path::Path;

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::Kind;
use spillway_common::workspace::{Route, Worktree};

use super::git::Git;
use super::project::{self, Project};
use super::route::{self, RouteFile};
use super::store::{canonical, Stored};
use super::{runtime, Context, Output};

async fn worktree_of(
    git: &Git<'_>,
    project: &Project,
    entry: &super::git::WorktreeEntry,
    stored: &Stored,
    main: bool,
) -> Worktree {
    let there = entry.path.is_dir();
    let dirty_files = match there {
        true => git.dirty_files(&entry.path).await.ok(),
        false => Some(0),
    };
    let ahead = match there {
        true => git.ahead(&entry.path).await.ok().flatten(),
        false => None,
    };
    Worktree {
        path: entry.path.display().to_string(),
        project: project.id.clone(),
        branch: entry.branch.clone(),
        workspace: stored.owner_of(&entry.path).map(str::to_string),
        main,
        dirty: dirty_files.is_none_or(|n| n > 0),
        dirty_files,
        ahead,
    }
}

pub async fn list(context: &Context<'_>, project: Option<&str>) -> Result<Output, ContractError> {
    let git = Git::new(context.machine)?;
    let stored = context.store.load_all()?;
    let mut worktrees = Vec::new();
    for found in project::all(&context.root) {
        if project.is_some_and(|p| p != found.id) {
            continue;
        }
        match git.worktrees(&found.repo).await {
            Ok(entries) => {
                for (at, entry) in entries.iter().enumerate() {
                    worktrees.push(worktree_of(&git, &found, entry, &stored, at == 0).await);
                }
            }
            // One broken clone does not hide the others.
            Err(error) => context
                .events
                .warning("git_failed", &format!("{}: {}", found.id, error.message)),
        }
    }
    Ok(Output::Worktrees { worktrees })
}

pub async fn remove(
    context: &Context<'_>,
    path: &str,
    force: bool,
) -> Result<Output, ContractError> {
    let git = Git::new(context.machine)?;
    let _repositories = context.store.lock_repositories()?;
    // No `up` creates or claims a worktree meanwhile.
    let _environment = context.store.lock_environment()?;
    let stored = context.store.load_all()?;
    let wanted = canonical(Path::new(path));
    for project in project::all(&context.root) {
        let Ok(entries) = git.worktrees(&project.repo).await else {
            continue;
        };
        let Some((at, entry)) = entries
            .iter()
            .enumerate()
            .find(|(_, e)| e.path == Path::new(path) || canonical(&e.path) == wanted)
        else {
            continue;
        };
        let in_use = |why: &str| ContractError::new(ErrorCode::WorktreeInUse, why.to_string());
        if at == 0 {
            return Err(in_use("this is the clone itself, not a worktree of it"));
        }
        if let Some(slug) = stored.owner_of(&entry.path) {
            return Err(in_use(&format!(
                "the workspace {slug} uses it: remove that workspace with workspace down"
            ))
            .detail("workspace", slug));
        }
        if !entry.path.is_dir() {
            git.prune_worktrees(&project.repo).await?;
        } else {
            if !force && !git.dirty_files(&entry.path).await.is_ok_and(|n| n == 0) {
                return Err(ContractError::new(
                    ErrorCode::WorktreeDirty,
                    "the worktree holds uncommitted or untracked changes: commit them, or force",
                ));
            }
            git.remove_worktree(&project.repo, &entry.path, force)
                .await?;
        }
        return Ok(Output::WorktreeRemoved {
            path: entry.path.display().to_string(),
        });
    }
    Err(ContractError::new(
        ErrorCode::UnknownWorktree,
        "no project of this environment has a worktree at this path",
    ))
}

/// The workspace a route belongs to: the one its file is named after.
fn owner<'a>(file: &RouteFile, stored: &'a Stored) -> Option<&'a str> {
    let slug = file.slug.as_deref()?;
    stored.slugs().find(|s| *s == slug)
}

fn entry(context: &Context<'_>, file: &RouteFile, stored: &Stored) -> Route {
    let scheme = match context.settings.kind {
        Kind::Remote => "https",
        Kind::Local => "http",
    };
    Route {
        url: file.host.as_ref().map(|h| format!("{scheme}://{h}")),
        host: file.host.clone(),
        workspace: owner(file, stored).map(str::to_string),
        status: None,
        responds: None,
    }
}

fn route_files(context: &Context<'_>) -> Result<Vec<RouteFile>, ContractError> {
    context
        .routes
        .list()
        .map_err(|e| runtime(format!("cannot list the routes: {e}")))
}

pub async fn routes(context: &Context<'_>, probe: bool) -> Result<Output, ContractError> {
    let stored = context.store.load_all()?;
    let tls = context.settings.kind == Kind::Remote;
    let mut routes = Vec::new();
    for file in route_files(context)? {
        let mut found = entry(context, &file, &stored);
        if probe {
            if let Some(host) = &file.host {
                found.status = route::probe(context.machine, host, tls).await;
                found.responds = Some(route::responds(found.status));
            }
        }
        routes.push(found);
    }
    Ok(Output::Routes { routes })
}

/// `address`: the host or the URL of an orphaned route.
pub fn remove_route(context: &Context<'_>, address: &str) -> Result<Output, ContractError> {
    let host = address
        .split_once("://")
        .map_or(address, |(_, host)| host)
        .trim_end_matches('/');
    if !route::is_host(host) {
        return Err(
            ContractError::invalid("`address` is not a host name or URL")
                .detail("argument", "address"),
        );
    }
    let _environment = context.store.lock_environment()?;
    let stored = context.store.load_all()?;
    let found: Vec<RouteFile> = route_files(context)?
        .into_iter()
        .filter(|f| f.host.as_deref() == Some(host))
        .collect();
    if found.is_empty() {
        return Err(
            ContractError::invalid("no route has this address").detail("argument", "address")
        );
    }
    // All or nothing.
    if let Some(slug) = found.iter().find_map(|f| owner(f, &stored)) {
        let record = stored.records.iter().find(|r| r.slug == slug);
        let mut error = ContractError::new(
            ErrorCode::RouteInUse,
            format!("the workspace {slug} owns this route: remove it with workspace down"),
        )
        .detail("workspace", slug);
        if let Some(record) = record {
            error = error
                .detail("project", record.project.as_str())
                .detail("branch", record.branch.as_str());
        }
        return Err(error);
    }
    let mut removed = Vec::new();
    for file in found {
        removed.push(entry(context, &file, &stored));
        std::fs::remove_file(&file.file)
            .map_err(|e| runtime(format!("cannot remove the route: {e}")))?;
    }
    Ok(Output::RouteRemoved { removed })
}
