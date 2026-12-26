//! `project.refs`, `rule.start` and `rule.show`: what the orchestrator needs to react to the
//! events of a project, and the run of one rule on the runner (`specs/spec-rules.md`).
//!
//! The command is the one the base branch declares, approved by the operator; what it runs on is
//! the commit of the event, in a worktree of its own without a branch. It takes no workspace and
//! starts no application. As the tests of a workspace, the run outlives the call.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use spillway_common::contract::is_dns_label;
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::request::{Actor, Request};

use super::agent::{end_processes, lock_soon, now};
use super::approval::{self, Hook};
use super::declared;
use super::git::{is_commit, Git, RemoteRef};
use super::project;
use super::tests_run::{self, Files, Place, Run};
use super::{internal, Context, Output};

/// Finished runs are deleted after this, when another one starts.
const KEPT: Duration = Duration::from_secs(7 * 24 * 3600);
const MAX_ID_CHARS: usize = 100;
/// Most branches, and most pull requests, given in one answer.
const MAX_REFS: usize = 1000;
const TREE: &str = "tree";
const PROJECT: &str = "project";

#[derive(Debug, Serialize)]
pub struct Refs {
    pub project: String,
    pub branches: Vec<BranchHead>,
    /// The highest numbers first.
    pub pull_requests: Vec<PullRequestHead>,
    /// Some are left out.
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct BranchHead {
    pub name: String,
    pub commit: String,
}

#[derive(Debug, Serialize)]
pub struct PullRequestHead {
    pub number: u64,
    pub commit: String,
}

#[derive(Debug, Serialize)]
pub struct RuleStatus {
    pub id: String,
    /// `running` or `exited`.
    pub state: &'static str,
    /// As `workspace.tests-show`, without `none`.
    pub outcome: Option<String>,
    pub commit: String,
    pub exit_code: Option<i32>,
    pub started_at: String,
    pub finished_at: Option<String>,
    /// The end of the output.
    pub lines: Vec<String>,
}

/// `project.refs`: the heads the forge has now, read with the deploy key.
pub async fn refs(context: &Context<'_>, reference: &str) -> Result<Output, ContractError> {
    let project = project::resolve(&context.root, reference)?;
    let git = Git::new(context.machine)?;
    let (mut branches, mut pull_requests) = (Vec::new(), Vec::new());
    for found in git.remote_refs(&project.repo).await? {
        match found {
            RemoteRef::Branch { name, commit } => branches.push(BranchHead { name, commit }),
            RemoteRef::PullRequest { number, commit } => {
                pull_requests.push(PullRequestHead { number, commit });
            }
        }
    }
    pull_requests.sort_by_key(|p| std::cmp::Reverse(p.number));
    let truncated = branches.len() > MAX_REFS || pull_requests.len() > MAX_REFS;
    branches.truncate(MAX_REFS);
    pull_requests.truncate(MAX_REFS);
    Ok(Output::Refs(Refs {
        project: project.id,
        branches,
        pull_requests,
        truncated,
    }))
}

pub struct Asked<'a> {
    pub project: &'a str,
    pub rule: &'a str,
    pub base: &'a str,
    /// The commit of the event.
    pub commit: &'a str,
    /// Chosen by the caller, so that it can ask again after a lost answer.
    pub id: &'a str,
}

/// An id is also a folder name.
fn files(context: &Context<'_>, id: &str) -> Result<Files, ContractError> {
    let plain = !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if !plain {
        return Err(ContractError::invalid(
            "`id` must be 1 to 100 letters, digits and hyphens",
        ));
    }
    Ok(Files {
        dir: context.store.dir().join("rules").join(id),
    })
}

/// Where the project of a run is written.
pub(super) fn project_file(context: &Context<'_>, id: &str) -> Result<PathBuf, ContractError> {
    Ok(files(context, id)?.dir.join(PROJECT))
}

fn status(files: &Files, id: &str, tail: usize) -> Result<Output, ContractError> {
    let (run, running, lines) = tests_run::look(files, tail)?;
    let run = run.ok_or_else(|| {
        ContractError::new(
            ErrorCode::UnknownRun,
            "there is no run of a rule with this id",
        )
    })?;
    Ok(Output::Rule(Box::new(RuleStatus {
        id: id.into(),
        state: if running { "running" } else { "exited" },
        outcome: run.outcome,
        commit: run.commit,
        exit_code: run.exit_code,
        started_at: run.started_at,
        finished_at: run.finished_at,
        lines,
    })))
}

pub fn show(context: &Context<'_>, id: &str, tail: u32) -> Result<Output, ContractError> {
    status(&files(context, id)?, id, tail as usize)
}

pub async fn start(
    context: &Context<'_>,
    request: &Request,
    asked: &Asked<'_>,
) -> Result<Output, ContractError> {
    if !matches!(request.actor, Actor::Operator | Actor::Orchestrator) {
        return Err(ContractError::new(
            ErrorCode::NotPermitted,
            "rule.start is for the operator and the orchestrator",
        ));
    }
    let files = files(context, asked.id)?;
    if !is_dns_label(asked.rule) {
        return Err(ContractError::invalid("`rule` is not the name of a rule"));
    }
    if !is_commit(asked.commit) {
        return Err(ContractError::invalid("`commit` must be a full identifier"));
    }
    let _repositories = context.store.lock_repositories()?;
    let project = project::resolve(&context.root, asked.project)?;
    // One caller at a time makes or looks at this run.
    let lock = files.open_lock()?;
    let busy = || ContractError::new(ErrorCode::Busy, "this run is being started");
    match files.load()? {
        // Asked again after a lost answer.
        Some(_) => return status(&files, asked.id, 0),
        None => lock_soon(&lock).map_err(|()| busy())?,
    }
    if files.load()?.is_some() {
        return status(&files, asked.id, 0);
    }
    let git = Git::new(context.machine)?;
    match prepare(context, &git, &project, asked, &files).await {
        Ok(mut run) => {
            files.save(&run)?;
            tests_run::hand_over(&files, &mut run, lock, ["rule", "supervise", asked.id])?;
            prune(context, asked.id);
            status(&files, asked.id, 0)
        }
        Err(e) => {
            remove_tree(&git, &project.repo, &files).await;
            let _ = fs::remove_dir_all(&files.dir);
            Err(e)
        }
    }
}

/// Everything that can refuse the run, then its worktree.
async fn prepare(
    context: &Context<'_>,
    git: &Git<'_>,
    project: &project::Project,
    asked: &Asked<'_>,
    files: &Files,
) -> Result<Run, ContractError> {
    if !git.fetch(&project.repo).await? {
        return Err(super::runtime("the clone cannot be fetched"));
    }
    let commit = git
        .commit_of(&project.repo, asked.commit)
        .await
        .map_err(|_| ContractError::invalid("the repository has no such commit"))?;
    let base = declared::base_commit(git, &project.repo, asked.base).await?;
    let argv = declared::rules_text(git, &project.repo, &base)
        .await?
        .flatten()
        .and_then(|text| {
            project::rule_runs(&text)
                .into_iter()
                .find(|(name, _)| name == asked.rule)
        })
        .map(|(_, argv)| argv)
        .ok_or_else(|| {
            ContractError::invalid(
                "the base branch has no valid rule of this name that starts a run",
            )
        })?;
    let tree = files.dir.join(TREE);
    git.add_detached(&project.repo, &tree, &commit).await?;
    // The files the approval covers are those of the commit it runs on.
    let hook = Hook::Rule(asked.rule.into());
    let state = context.store.dir();
    approval::check(state, &project.id, None, &hook, &argv, &tree, &[])?;
    if tests_run::program(context.machine).is_none() {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            "runq-remote is not installed on this environment",
        ));
    }
    project::check_version(&tree, spillway_common::version())?;
    fs::write(files.dir.join(PROJECT), &project.id)
        .map_err(|e| internal(format!("cannot write the run: {e}")))?;
    let started_at = now();
    Ok(Run {
        marker: format!("rule/{}-{}", asked.id, std::process::id()),
        base: asked.base.into(),
        commit,
        commands: vec![(asked.rule.into(), argv)],
        started_at,
        finished_at: None,
        outcome: None,
        command: None,
        exit_code: None,
        supervisor: None,
    })
}

async fn remove_tree(git: &Git<'_>, repo: &Path, files: &Files) {
    let tree = files.dir.join(TREE);
    if tree.exists() && git.remove_worktree(repo, &tree, true).await.is_err() {
        let _ = fs::remove_dir_all(&tree);
        let _ = git.prune_worktrees(repo).await;
    }
}

/// Delete the old finished runs, those whose supervisor was killed included.
fn prune(context: &Context<'_>, current: &str) {
    let Ok(entries) = fs::read_dir(context.store.dir().join("rules")) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name() == current {
            continue;
        }
        let files = Files { dir: entry.path() };
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|at| SystemTime::now().duration_since(at).is_ok_and(|d| d > KEPT));
        if old && !files.supervised() {
            // A worktree left there is pruned by the next `git worktree prune` of its clone.
            let _ = fs::remove_dir_all(&files.dir);
        }
    }
}

/// The body of the supervisor (`spillway-env rule supervise <id>`).
pub async fn supervise(context: &Context<'_>, id: &str) -> Result<(), ContractError> {
    let leader = tests_run::lead();
    let files = files(context, id)?;
    let mut run = files
        .load()?
        .filter(|r| r.finished_at.is_none())
        .ok_or_else(|| ContractError::invalid("no run to supervise"))?;
    let project = match fs::read_to_string(files.dir.join(PROJECT)) {
        Ok(id) => project::resolve(&context.root, &id)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(internal("the project of the run is not known"))
        }
        Err(e) => return Err(internal(format!("cannot read the run: {e}"))),
    };
    let tree = files.dir.join(TREE);
    let label = format!("rule {}", run.commands[0].0);
    let place = Place {
        project: &project.id,
        worktree: &tree,
        slug: None,
        label: &label,
        hook: &|name| Hook::Rule(name.into()),
    };
    let done = tests_run::execute(context, &files, &mut run, leader, &place).await;
    end_processes(&run.marker, leader);
    remove_tree(&Git::new(context.machine)?, &project.repo, &files).await;
    done?;
    files.save(&run)
}
