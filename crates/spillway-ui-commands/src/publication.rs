//! Publishing the reviewed work of a task, and following its pull request.
//!
//! The view shows what is sent before it asks, then reads which step runs: the publication goes on
//! when the operator looks at another screen. What stopped it is kept until the next try, in
//! memory only: a publication can always be started again.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Map, Value};
use spillway::client::Environment;
use spillway::failure::Failure;
use spillway::github::{OnGithub, PullRequestState};
use spillway::publish::{self, Choice, Published, Step};
use spillway::{deploy, github, release};
use spillway_common::repository::{Repository, RepositoryList};
use spillway_common::request::Actor;
use spillway_common::workspace::Workspace;
use spillway_orchestrator::task::State;
use spillway_routing::plain;

use crate::app::lock;
use crate::github_repository::linked;
use crate::snapshots::ask;
use crate::{App, CommandError, Fleet, Program};

/// Between two looks at the open pull requests: each one is a request to GitHub, and one more to its
/// orchestrator and its environment.
const FOLLOW_EVERY: Duration = Duration::from_secs(600);

/// Requests sent to GitHub together.
const AT_ONCE: usize = 8;

/// The publications of this run of the application, by orchestrator and task, or by
/// [`of_workspace`].
pub(crate) type Publications = Mutex<BTreeMap<(String, String), Progress>>;

/// What GitHub has of each workspace, by `<environment>/<slug>`.
pub(crate) type OnGithubBySlug = BTreeMap<String, OnGithub>;

/// Whether no request to GitHub would pass: no link, no keychain to read it, no network, or its
/// rate limit. Another refusal is about one repository, as when the app may not read its pull
/// requests.
fn github_fails(failure: &Failure) -> bool {
    matches!(
        failure.code.as_str(),
        "github_not_linked" | "github_unreachable" | "keychain_missing" | "keychain_unavailable"
    ) || failure.message.to_lowercase().contains("rate limit")
}

/// Where a publication is, or what stopped it.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Progress {
    step: Step,
    failure: Option<Stopped>,
}

#[derive(Debug, Clone, Serialize)]
struct Stopped {
    code: String,
    subject: Option<String>,
    /// What the check, Git or GitHub said, line by line: text to show, never to trust.
    output: Vec<String>,
}

/// What is about to be sent.
#[derive(Debug, Serialize)]
pub(crate) struct Recap {
    /// `owner/name` on GitHub.
    repository: String,
    base: String,
    branch: String,
    commit: String,
    /// `null` when the environment cannot say, or has something else than what was reviewed.
    commits: Option<u64>,
    files: Option<usize>,
    added: Option<u64>,
    removed: Option<u64>,
    /// Whether anyone can read the repository; `null` when GitHub cannot be asked.
    public: Option<bool>,
    /// Without the release key, nothing but the branch vouches for the version it pins, which runs
    /// the check before sending.
    release_key: bool,
}

impl Recap {
    /// `changes` is the answer of `workspace.changes` for this commit.
    fn new(
        repository: &str,
        base: &str,
        branch: String,
        commit: String,
        changes: Option<&Value>,
    ) -> Self {
        let files = changes.and_then(|c| c["files"].as_array());
        let sum = |name: &str| files.map(|f| f.iter().filter_map(|f| f[name].as_u64()).sum());
        Self {
            public: public(repository),
            // One that cannot be used stops the check, which says why.
            release_key: release::has_key().unwrap_or(true),
            repository: repository.into(),
            base: plain(base),
            commits: changes.and_then(|c| c["commits"].as_u64()),
            files: files.map(Vec::len),
            added: sum("added"),
            removed: sum("removed"),
            branch,
            commit,
        }
    }
}

/// The branch of a workspace, that no task had reviewed.
#[derive(Debug, Serialize)]
pub(crate) struct WorkspaceBranch {
    #[serde(flatten)]
    recap: Recap,
    /// The first line of the message of the last commit.
    subject: String,
    /// Files that no commit holds: they are not sent. `null` when their number is not known.
    uncommitted: Option<u64>,
    /// The commits change a GitHub workflow, which may run with the secrets of the repository as
    /// soon as the branch is sent; `null` when the files are not known.
    workflows: Option<bool>,
    /// GitHub has this commit already; `null` when it cannot be asked.
    pushed: Option<bool>,
}

/// The key of the publication of a workspace: no environment has a space in its name.
fn of_workspace(environment: &str, slug: &str) -> (String, String) {
    (format!("workspace {environment}"), slug.into())
}

fn on_github(repository: &Repository) -> Result<&str, CommandError> {
    publish::on_github(&repository.remote).ok_or_else(|| {
        CommandError::new("not_on_github", "only a repository on GitHub is published")
    })
}

fn changes_args(slug: &Value, base: &str) -> Map<String, Value> {
    let mut args = Map::new();
    args.insert("slug".into(), slug.clone());
    args.insert("base".into(), json!(base));
    args
}

#[derive(Debug, Serialize)]
pub(crate) struct PullRequest {
    number: u64,
    state: &'static str,
}

fn word(value: &Value) -> Option<String> {
    value.as_str().map(plain)
}

/// Whether the repository is public, as GitHub answers the linked account.
fn public(repository: &str) -> Option<bool> {
    let answer = github::get(&deploy::token().ok()?, &format!("/repos/{repository}")).ok()?;
    answer.body["private"].as_bool().map(|private| !private)
}

impl<F: Fleet> App<F> {
    /// The orchestrator, once it is known to answer.
    fn orchestrator(&self, name: &str) -> Result<Environment, CommandError> {
        self.usable_orchestrator(name)?;
        self.listed(name)
    }

    pub(crate) fn task_publication_recap(
        &self,
        orchestrator: &str,
        id: &str,
    ) -> Result<Recap, CommandError> {
        self.usable_orchestrator(orchestrator)?;
        let shown = self.task_command(orchestrator, "task.show", json!({ "task": id }))?;
        let task = &shown["task"];
        let missing = || CommandError::new("invalid_state", "the task has nothing to publish");
        let environment = task["environment"].as_str().ok_or_else(missing)?;
        let branch = word(&task["branch"]).ok_or_else(missing)?;
        let commit = word(&task["accepted"]).ok_or_else(missing)?;
        self.usable(environment)?;
        let listed = self
            .fleet
            .call(environment, Program::Env, "repo.list", Map::new())?;
        let listed: RepositoryList =
            serde_json::from_value(listed).map_err(|_| CommandError::answer())?;
        let repository = listed
            .called(task["project"].as_str().ok_or_else(missing)?)
            .map_err(|why| CommandError::new("invalid_state", why))?
            .ok_or_else(missing)?;
        let on_github = on_github(&repository)?;
        let base = repository.default_branch.as_deref().unwrap_or("main");
        let args = changes_args(&task["workspace"], base);
        let changes = self
            .fleet
            .call(environment, Program::Env, "workspace.changes", args)
            .ok()
            .filter(|c| c["commit"].as_str() == Some(commit.as_str()));
        Ok(Recap::new(
            on_github,
            base,
            branch,
            commit,
            changes.as_ref(),
        ))
    }

    pub(crate) fn task_publication(&self, orchestrator: &str, id: &str) -> Option<Progress> {
        let key = (orchestrator.to_string(), id.to_string());
        lock(&self.publications).get(&key).cloned()
    }

    /// Answers once it is over, with the number of the pull request.
    pub(crate) fn task_publish(
        &self,
        orchestrator: &str,
        id: &str,
        title: &str,
        commit: &str,
    ) -> Result<u64, CommandError> {
        let on = self.orchestrator(orchestrator)?;
        let choice = Choice {
            title: Some(title),
            clone: None,
            commit: Some(commit),
            // The summary said it before.
            told: None,
        };
        let key = (orchestrator.to_string(), id.to_string());
        self.publishing(&key, |report| {
            publish::publish(&on, id, &choice, &Actor::Operator, report).map(|done| match done {
                Published::Opened { number, .. } | Published::Already { number } => number,
            })
        })
    }

    /// Run a publication, one at a time for `key`, while the view reads where it is.
    fn publishing(
        &self,
        key: &(String, String),
        run: impl FnOnce(&mut dyn FnMut(Step)) -> Result<u64, Failure>,
    ) -> Result<u64, CommandError> {
        {
            let mut all = lock(&self.publications);
            if all.get(key).is_some_and(|p| p.failure.is_none()) {
                return Err(CommandError::new(
                    "already_running",
                    "this work is already being published",
                ));
            }
            let step = Step::Fetch;
            all.insert(
                key.clone(),
                Progress {
                    step,
                    failure: None,
                },
            );
        }
        // Whatever ends it early, the work can be published again.
        let running = Running(&self.publications, key);
        let done = run(&mut |step| {
            if let Some(progress) = lock(&self.publications).get_mut(key) {
                progress.step = step;
            }
        });
        self.changed();
        done.map_err(|failure| {
            running.stopped(&failure);
            failure.into()
        })
    }

    /// What a pull request of the branch of a workspace would hold.
    pub(crate) fn workspace_branch(
        &self,
        environment: &str,
        slug: &str,
    ) -> Result<WorkspaceBranch, CommandError> {
        self.usable(environment)?;
        let key = Some("workspaces");
        let listed: Vec<Workspace> =
            ask(&self.fleet, environment, "workspace.list", Map::new(), key)?;
        let workspace = listed
            .into_iter()
            .find(|w| w.slug == slug)
            .ok_or_else(|| CommandError::new("unknown_workspace", "it is not in the list"))?;
        let listed: RepositoryList = ask(&self.fleet, environment, "repo.list", Map::new(), None)?;
        let repository = listed
            .repositories
            .into_iter()
            .find(|r| r.project == workspace.project)
            .ok_or_else(|| {
                CommandError::new(
                    "invalid_state",
                    "nothing says where this project comes from",
                )
            })?;
        let on_github = on_github(&repository)?;
        let base = repository.default_branch.as_deref().unwrap_or("main");
        let changes = self.fleet.call(
            environment,
            Program::Env,
            "workspace.changes",
            changes_args(&json!(slug), base),
        )?;
        let commit = word(&changes["commit"]).ok_or_else(CommandError::answer)?;
        let there = deploy::token()
            .ok()
            .and_then(|t| github::branch_commit(&t, on_github, &workspace.branch).ok());
        Ok(WorkspaceBranch {
            subject: word(&changes["subject"]).unwrap_or_default(),
            uncommitted: match changes["clean"].as_bool() {
                Some(true) => Some(0),
                // Absent from the answers of an older `spillway-env`.
                _ => changes["dirty_files"].as_u64(),
            },
            workflows: changes["files"].as_array().map(|files| {
                let mut paths = files.iter().filter_map(|f| f["path"].as_str());
                paths.any(|path| path.starts_with(".github/workflows"))
            }),
            pushed: there.map(|there| there.as_deref() == Some(commit.as_str())),
            recap: Recap::new(
                on_github,
                base,
                plain(&workspace.branch),
                commit,
                Some(&changes),
            ),
        })
    }

    /// Answers once it is over, with the number of the pull request.
    pub(crate) fn workspace_publish(
        &self,
        environment: &str,
        slug: &str,
        title: &str,
        commit: &str,
    ) -> Result<u64, CommandError> {
        self.usable(environment)?;
        let on = self.listed(environment)?;
        self.publishing(&of_workspace(environment, slug), |report| {
            publish::publish_workspace(&on, slug, title, commit, &Actor::Operator, report)
        })
    }

    pub(crate) fn workspace_publication(&self, environment: &str, slug: &str) -> Option<Progress> {
        let key = of_workspace(environment, slug);
        lock(&self.publications).get(&key).cloned()
    }

    /// What became of the pull request, asked now.
    pub(crate) fn task_sync(
        &self,
        orchestrator: &str,
        id: &str,
    ) -> Result<PullRequest, CommandError> {
        let on = self.orchestrator(orchestrator)?;
        let asked = publish::sync(&on, id, &Actor::Operator);
        self.changed();
        let (number, state) = asked?;
        Ok(PullRequest { number, state })
    }

    /// What became of the open pull requests of the tasks, asked every ten minutes while nobody
    /// looks at them: a merged one ends its task, a closed one waits for the operator. It may be
    /// called more often. A GitHub that does not answer says nothing: the next look tries again.
    pub fn follow_pull_requests(&self) -> Result<(), CommandError> {
        {
            let mut last = lock(&self.followed);
            if last.is_some_and(|at| at.elapsed() < FOLLOW_EVERY) {
                return Ok(());
            }
            *last = Some(Instant::now());
        }
        let tasks = self.tracked()?;
        let open = tasks.items.iter().filter(|t| {
            t.task.state == State::Review
                && t.task
                    .pull_request
                    .as_ref()
                    .is_some_and(|p| p.state == "open")
        });
        let mut changed = false;
        for tracked in open {
            let Ok(on) = self.orchestrator(&tracked.orchestrator) else {
                continue;
            };
            match publish::sync(&on, &tracked.task.id, &Actor::Operator) {
                Ok((_, state)) => changed |= state != "open",
                // The others would get the same answer.
                Err(failure) if github_fails(&failure) => break,
                // This one only: its environment is silent, or its repository is gone.
                Err(_) => {}
            }
        }
        if changed {
            self.changed();
        }
        Ok(())
    }

    /// What GitHub has of the branch of each workspace, by `<environment>/<slug>`: read here only.
    /// A repository of another forge, or one GitHub refuses, has no entry. `None`: GitHub is not
    /// linked or does not answer, which the view asks about often and is no failure.
    /// Kept for a minute, unless `fresh`: the view reads often, and GitHub counts.
    pub(crate) fn workspaces_on_github(
        &self,
        fresh: bool,
    ) -> Result<Option<OnGithubBySlug>, CommandError> {
        if fresh {
            self.on_github.clear();
        }
        Ok((*self.on_github.get(|| self.ask_github())?).clone())
    }

    fn ask_github(&self) -> Result<Option<OnGithubBySlug>, CommandError> {
        let snapshots = self.environments()?;
        let mut asked = Vec::new();
        for snapshot in snapshots.iter() {
            let (Some(name), Some(workspaces)) = (&snapshot.name, &snapshot.workspaces) else {
                continue;
            };
            for workspace in workspaces {
                let repository = snapshot
                    .repositories
                    .iter()
                    .flatten()
                    .find(|r| r.project == workspace.project)
                    .and_then(|r| publish::on_github(&r.remote));
                if let Some(repository) = repository {
                    let key = format!("{name}/{}", workspace.slug);
                    asked.push((key, repository, workspace.branch.as_str()));
                }
            }
        }
        if asked.is_empty() {
            return Ok(Some(BTreeMap::new()));
        }
        let Ok(token) = deploy::token() else {
            return Ok(None);
        };
        let mut found = BTreeMap::new();
        for group in asked.chunks(AT_ONCE) {
            let answers: Vec<_> = thread::scope(|scope| {
                let running: Vec<_> = group
                    .iter()
                    .map(|(_, repository, branch)| {
                        scope.spawn(|| github::branch_on_github(&token, repository, branch))
                    })
                    .collect();
                running.into_iter().map(|r| r.join()).collect()
            });
            for ((key, ..), answer) in group.iter().zip(answers) {
                match answer {
                    Ok(Ok(on_github)) => {
                        found.insert(key.clone(), on_github);
                    }
                    Ok(Err(why)) => {
                        // The others would get the same answer.
                        if github_fails(&publish::github_failure("failed", why)) {
                            return Ok(None);
                        }
                    }
                    Err(_) => {}
                }
            }
        }
        Ok(Some(found))
    }

    /// Remove a workspace whose work is merged: `workspace.down`, never with `force`. What the view
    /// shows may be old, so GitHub and the environment are asked again. Without a proof that
    /// everything in the workspace is in the merged pull request, it stays.
    pub(crate) fn workspace_down_merged(
        &self,
        environment: &str,
        slug: &str,
    ) -> Result<(), CommandError> {
        self.usable(environment)?;
        let of_workspace = Map::from_iter([("slug".to_string(), json!(slug))]);
        let workspace: Workspace = ask(
            &self.fleet,
            environment,
            "workspace.show",
            of_workspace.clone(),
            None,
        )?;
        let repositories: Vec<Repository> = ask(
            &self.fleet,
            environment,
            "repo.list",
            Map::new(),
            Some("repositories"),
        )?;
        let repository = repositories
            .iter()
            .find(|r| r.project == workspace.project)
            .ok_or_else(|| CommandError::new("unknown_repo", "the project has no clone there"))?;
        let on_github = publish::on_github(&repository.remote)
            .ok_or_else(|| CommandError::new("not_on_github", "only GitHub says what is merged"))?;
        let pull_request = github::branch_on_github(&linked()?, on_github, &workspace.branch)
            .map_err(|why| publish::github_failure("failed", why))?
            .pull_request
            .filter(|p| p.state == PullRequestState::Merged)
            .ok_or_else(|| {
                CommandError::new("not_merged", "its last pull request is not merged")
            })?;
        let base = repository.default_branch.as_deref().unwrap_or("main");
        let mut args = of_workspace;
        args.insert("base".into(), json!(base));
        let changes = self
            .fleet
            .call(environment, Program::Env, "workspace.changes", args)?;
        if changes["commit"].as_str() != Some(pull_request.commit.as_str()) {
            return Err(CommandError::new(
                "not_all_merged",
                "its commit is not the one that was merged",
            ));
        }
        if changes["clean"] != true {
            return Err(CommandError::new(
                "worktree_dirty",
                "the worktree has uncommitted changes",
            ));
        }
        self.workspace_down(environment, slug)
    }

    /// The pull request was closed without merge, and the operator says that the work is done.
    pub(crate) fn task_done(&self, orchestrator: &str, id: &str) -> Result<(), CommandError> {
        let on = self.orchestrator(orchestrator)?;
        let done = publish::done(&on, id, &Actor::Operator);
        self.changed();
        done?;
        Ok(())
    }

    pub(crate) fn task_review(&self, orchestrator: &str, id: &str) -> Result<(), CommandError> {
        self.usable_orchestrator(orchestrator)?;
        let asked = self.task_command(orchestrator, "task.review", json!({ "task": id }));
        self.changed();
        asked?;
        // What stopped the last try was about work that is reviewed again.
        lock(&self.publications).remove(&(orchestrator.to_string(), id.to_string()));
        Ok(())
    }
}

/// A publication at work: forgotten at the end, unless it says what stopped it.
struct Running<'a>(&'a Publications, &'a (String, String));

impl Running<'_> {
    fn stopped(self, failure: &Failure) {
        if let Some(progress) = lock(self.0).get_mut(self.1) {
            progress.failure = Some(Stopped {
                code: plain(&failure.code),
                subject: failure.subject.as_deref().map(plain),
                output: failure.message.lines().map(plain).collect(),
            });
        }
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let mut all = lock(self.0);
        if all.get(self.1).is_some_and(|p| p.failure.is_none()) {
            all.remove(self.1);
        }
    }
}
