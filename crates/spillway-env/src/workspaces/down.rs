//! `workspace.down`: route, the project's command, leftovers, worktree. The branch is kept.

use std::path::Path;

use serde::Serialize;
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::workspace::WorkspaceState;
use spillway_engine::workspace::{self, ObjectType};

use super::approval::Hook;
use super::git::Git;
use super::project::{self, Definition};
use super::store::{canonical, Record};
use super::{agent, application, engine_error, runtime, tests_run, up, Context, Output};

#[derive(Debug, Serialize)]
pub struct RemovedObject {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct Removal {
    pub slug: String,
    pub removed: Vec<RemovedObject>,
}

fn dirty(slug: &str) -> ContractError {
    ContractError::new(
        ErrorCode::WorktreeDirty,
        "the worktree holds uncommitted or untracked changes: commit them, or force",
    )
    .detail("slug", slug)
}

pub async fn run(context: &Context<'_>, slug: &str, force: bool) -> Result<Output, ContractError> {
    // Before the lock: no lock file for a slug nobody has.
    context.store.load(slug)?;
    let _repositories = context.store.lock_repositories()?;
    let _lock = context.store.lock_workspace(slug)?;
    let mut record = context.store.load(slug)?;
    // Forced or not: nothing is removed under a working agent.
    if agent::is_busy(context, slug).await? {
        return Err(ContractError::new(
            ErrorCode::Busy,
            "an agent is at work in this workspace: `agent stop` it first",
        )
        .detail("slug", slug));
    }
    let git = Git::new(context.machine)?;
    // The clone: it may have gone, the workspace is still removed.
    let project = project::resolve(&context.root, &record.project).ok();
    let worktree = record.worktree.clone();
    let ours = project
        .as_ref()
        .is_some_and(|p| worktree == p.worktrees().join(slug));
    // At its place, not a link to another folder, and known to the clone: Git run in any
    // other folder would answer for a repository above it.
    let mut present = false;
    if let Some(project) = project.as_ref().filter(|_| ours) {
        if worktree.is_dir() && !worktree.is_symlink() {
            let here = canonical(&worktree);
            let registered = git.worktrees(&project.repo).await?;
            present = registered.iter().any(|w| canonical(&w.path) == here);
        }
    }
    // Refuse before anything changes.
    if present && !force && git.dirty_files(&worktree).await? > 0 {
        return Err(dirty(slug));
    }
    // Read once: what is checked for approval is what runs.
    let definition = present.then(|| project::definition(&record.worktree));

    // Before anything is removed: a run still writes, and starts containers.
    tests_run::end(context, slug).await?;

    record.state = WorkspaceState::Removing;
    record.step = None;
    record.error = None;
    context.store.save(&record)?;
    let removed = match remove(context, &git, &mut record, definition, force).await {
        Ok(removed) => application::forget(context, slug).await.map(|()| removed),
        Err(error) => Err(error),
    };
    match removed {
        Ok(removed) => {
            if let Some(project) = &project {
                git.prune_worktrees(&project.repo).await?;
            }
            agent::forget(context, slug)?;
            tests_run::forget(context, slug).await?;
            context.store.delete(slug)?;
            Ok(Output::Down(Removal {
                slug: slug.into(),
                removed,
            }))
        }
        Err(error) => {
            record.fail(&error);
            context.store.save(&record)?;
            Err(error.detail("slug", slug))
        }
    }
}

async fn remove(
    context: &Context<'_>,
    git: &Git<'_>,
    record: &mut Record,
    definition: Option<Result<Definition, ContractError>>,
    force: bool,
) -> Result<Vec<RemovedObject>, ContractError> {
    context.events.step("route", "removing the route");
    context
        .routes
        .remove(&record.slug)
        .map_err(|e| runtime(format!("cannot remove the route: {e}")))?;

    let present = definition.is_some();
    if let Some(definition) = definition {
        run_down(context, record, definition).await;
    } else {
        context.events.warning(
            "no_worktree",
            "no worktree of the clone at its place: the down command is skipped",
        );
    }

    context
        .events
        .step("cleanup", "removing the workspace's leftovers");
    let engine = context.engine_for_changes()?;
    let report = {
        let _environment = context.store.lock_environment()?;
        let scope = context.scope(&record.slug, &context.store.load_all()?)?;
        workspace::cleanup(engine.as_ref(), &scope)
            .await
            .map_err(engine_error)?
    };
    let removed: Vec<RemovedObject> = report
        .removed
        .iter()
        .map(|o| RemovedObject {
            kind: kind(o.object),
            name: o.name.clone(),
        })
        .collect();
    for object in &removed {
        let message = format!("removed {} {}", object.kind, object.name);
        context.events.step("cleanup", &message);
    }
    // State and worktree stay until it is all gone, so that `down` can be run again.
    if let Some(failure) = report.failures.first() {
        return Err(runtime(format!(
            "not fully removed ({} failures, first: {} {}: {}): run down again",
            report.failures.len(),
            kind(failure.object),
            failure.name.as_deref().unwrap_or("list"),
            failure.error
        ))
        .detail("engine_error", failure.error.variant()));
    }

    // What bears the name and is not provably the workspace's stays: say so.
    for line in up::kept_containers(context, &record.slug).await {
        context.events.warning(
            "container_kept",
            &format!(
                "{line}: not removed, and it may make a later up fail; if it is left over, \
                 remove it with the container engine"
            ),
        );
    }

    if present {
        remove_worktree(context, git, record, force).await?;
    }
    Ok(removed)
}

fn kind(object: ObjectType) -> &'static str {
    match object {
        ObjectType::Container => "container",
        ObjectType::Volume => "volume",
        ObjectType::Network => "network",
    }
}

/// A `down` command that fails, or that is not approved and so never runs, does not keep a
/// workspace: the leftovers are removed anyway.
async fn run_down(
    context: &Context<'_>,
    record: &mut Record,
    definition: Result<Definition, ContractError>,
) {
    // Not known is not "standard": the files may be an isolated agent's.
    let why = match agent::isolation(context, record).await {
        Ok(None) => None,
        // Nor did its `up` run.
        Ok(Some(_)) => Some("the project isolates its agents".to_string()),
        Err(error) => Some(error.message),
    };
    if let Some(why) = why {
        if !matches!(&definition, Ok(d) if d.down.is_none()) {
            context.events.warning(
                "isolated_project",
                &format!(
                    "the workspace.down command was not run on the environment: {why}. Removing \
                     the leftovers without it: what it cleans up elsewhere may remain"
                ),
            );
        }
        return;
    }
    let result = match definition {
        Ok(definition) => match definition.down.clone() {
            Some(argv) => {
                context
                    .events
                    .step("hook", "running the project's down command");
                up::run_command(context, record, &definition, Hook::Down, &argv).await
            }
            None => Ok(()),
        },
        Err(error) => Err(error),
    };
    if let Err(error) = result {
        let message = if error.code == ErrorCode::CommandNotApproved {
            format!(
                "the workspace.down command of {} was not run: it was never approved, or it or a \
                 file its approval covers has changed. Removing the leftovers without it: what it \
                 cleans up elsewhere may remain",
                record.project
            )
        } else {
            format!("{}: removing the leftovers anyway", error.message)
        };
        context.events.warning(error.code.as_str(), &message);
    }
}

async fn remove_worktree(
    context: &Context<'_>,
    git: &Git<'_>,
    record: &Record,
    force: bool,
) -> Result<(), ContractError> {
    let worktree: &Path = &record.worktree;
    let project = project::resolve(&context.root, &record.project)?;
    context.events.step("worktree", "removing the worktree");
    match git.remove_worktree(&project.repo, worktree, force).await {
        Ok(()) => Ok(()),
        // Changed since the first look, for instance by the `down` command.
        Err(_) if !force && git.dirty_files(worktree).await.is_ok_and(|n| n > 0) => {
            Err(dirty(&record.slug))
        }
        Err(error) => Err(error),
    }
}
