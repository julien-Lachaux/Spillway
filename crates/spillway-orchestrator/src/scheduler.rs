//! What `serve` does with the tasks between two requests: give the waiting ones a workspace, a
//! model and a session, and read the running ones back.
//!
//! Environments are called without the writer's lock, since `workspace.up` takes minutes. Each
//! change is then made only if the task is still the one that was looked at.
//!
//! What an environment answers, and what its sessions report, is untrusted.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};
use serde_json::{json, Value};
use spillway::environments::LOCAL;
use spillway_common::envelope::ErrorCode;
use spillway_common::environment::{EnvironmentInfo, Role};
use spillway_common::repository::{Repository, RepositoryList};
use spillway_log::event::{Approval, Start};
use spillway_log::fields;
use spillway_routing::{Lane, Level5, Matrix, PickRequest, Refusal};

mod definition;
mod removal;
mod review;
mod rules;
mod tests_run;

use crate::approval;
use crate::environments::{CallError, Environments};
use crate::error::Failure;
use crate::journal;
use crate::store::{Project, Store, DEFAULT_MAX_ATTEMPTS, DEFAULT_SESSION_TIMEOUT_SECONDS};
use crate::task::{
    Active, Attempt, Change, Entry, File, Outcome, Progress, State, Task, Testing, WaitingReason,
};

/// Before a waiting task asks the environments again.
const RETRY_SECONDS: i64 = 30;
/// Before a task the operator has to unblock is tried again.
const OPERATOR_SECONDS: i64 = 300;
const COOLDOWN_SECONDS: i64 = 3600;
/// The environment stops a session at its limit; past this, the orchestrator does.
const STOP_GRACE_SECONDS: i64 = 60;
const MAX_LOG_ENTRIES: usize = 500;
const MAX_MESSAGE_CHARS: usize = 500;
const MAX_FILES: usize = 1000;
/// Lines kept of what an agent that only reports said.
const REPORT_TAIL: u32 = 200;
/// Steps of a task, a fifth of the progress each.
const STEPS: [&str; 5] = ["prepare", "work", "tests", "review", "publish"];

/// The repository, `owner/repo`, of a project of the orchestrator, as the first of its
/// environments that answers names it.
pub fn repository_of(
    environments: &dyn Environments,
    on: &[String],
    project: &str,
) -> Option<String> {
    on.iter().find_map(|environment| {
        let answer = environments
            .call(environment, "repo.list", json!({}))
            .ok()?;
        let list: RepositoryList = serde_json::from_value(answer).ok()?;
        let clone = list.called(project).ok()??;
        Some(owner_repo(&clone.remote).to_string())
    })
}

/// How the journal names a repository: its remote, `<forge>/<owner>/<repo>`, without the forge.
fn owner_repo(remote: &str) -> &str {
    remote.split_once('/').map_or(remote, |(_, repo)| repo)
}

/// Add one line to the log of a task. The message may quote an environment: cleaned and cut.
pub fn note(task: &mut Task, at: &str, message: impl AsRef<str>) {
    let message = message
        .as_ref()
        .chars()
        .filter(|c| !fields::is_unsafe_char(*c))
        .take(MAX_MESSAGE_CHARS)
        .collect();
    task.log.push(Entry {
        at: at.into(),
        message,
    });
    let excess = task.log.len().saturating_sub(MAX_LOG_ENTRIES);
    task.log.drain(..excess);
}

pub(crate) fn progress(done: usize) -> Progress {
    Progress {
        percent: (done * 100 / STEPS.len()) as u8,
        done: STEPS[..done].iter().map(|s| (*s).to_string()).collect(),
        current: STEPS.get(done).map(|s| (*s).to_string()),
    }
}

fn after(now: Timestamp, seconds: i64) -> String {
    (now + SignedDuration::from_secs(seconds)).to_string()
}

/// Whether the time written in `until` is still ahead.
fn ahead(until: &str, now: Timestamp) -> bool {
    until.parse::<Timestamp>().is_ok_and(|t| t > now)
}

fn max_attempts(project: &Project) -> usize {
    project.max_attempts.unwrap_or(DEFAULT_MAX_ATTEMPTS) as usize
}

fn session_timeout(project: &Project) -> u64 {
    project
        .session_timeout_seconds
        .unwrap_or(DEFAULT_SESSION_TIMEOUT_SECONDS)
}

/// Where the next attempt runs, and with what.
struct Chosen {
    environment: String,
    repository: Repository,
    model: String,
    provider: String,
    level: u32,
    picked_by: &'static str,
    approval: Option<Approval>,
    /// The agent is one the project turns off.
    inactive: bool,
    language: Option<String>,
    /// The task is at the level the operator validates.
    top_level: bool,
}

/// Why a waiting task gets no environment.
enum Unchosen {
    /// With more to say about it, if anything.
    Missing(Missing, Option<String>),
    /// The project pins a version this orchestrator cannot serve.
    Version(String),
    /// Wherever there is room, the operator has something to change: agents of the project must be
    /// in a sandbox or a container, or two projects have its name.
    Refused(String),
}

/// What is missing to choose; the later of two says more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Missing {
    Environment,
    Limit,
    Model,
    Approval,
}

impl Missing {
    fn reason(self) -> WaitingReason {
        match self {
            Self::Environment => WaitingReason::NoEnvironment,
            Self::Limit => WaitingReason::Limit,
            Self::Model => WaitingReason::NoModel,
            Self::Approval => WaitingReason::Approval,
        }
    }
}

/// How a session ended.
struct Ending {
    /// One of the outcomes of the journal.
    outcome: &'static str,
    /// The session said so itself: not a time limit, a stop or an interruption.
    exited: bool,
    tokens: (Option<u64>, Option<u64>),
    result: Option<Outcome>,
    why: String,
    /// The same would happen at once: the operator has to look first.
    hold: bool,
    /// `green` or `red`; `None` when nothing was run.
    tests: Option<&'static str>,
    /// What a red run printed, and the commit a run was of.
    log: Vec<String>,
    commit: Option<String>,
}

impl Ending {
    fn error(why: impl Into<String>) -> Self {
        Self {
            outcome: "error",
            exited: false,
            tokens: (None, None),
            result: None,
            why: why.into(),
            hold: false,
            tests: None,
            log: Vec::new(),
            commit: None,
        }
    }
}

pub struct Scheduler<'a> {
    pub store: &'a Store,
    /// Held while the state is written.
    pub writer: &'a Mutex<()>,
    pub environments: &'a dyn Environments,
    pub matrix: &'a dyn Fn() -> Result<Matrix, Failure>,
    pub journal: &'a Path,
    pub now: &'a dyn Fn() -> Timestamp,
}

impl Scheduler<'_> {
    /// Look once at every task, oldest first. A task that cannot be handled does not keep the
    /// others.
    pub fn tick(&self) -> Result<(), Failure> {
        let (tasks, mut first) = self.store.tasks_and_failure()?;
        let projects = self.store.projects()?;
        for task in tasks {
            // Not assigned here, being moved or stopped: hands off.
            if projects
                .get(&task.project)
                .is_none_or(|p| !p.is_scheduled())
            {
                continue;
            }
            let done = match task.state {
                // Waiting for its tests: the attempt is still open.
                State::Waiting if task.active.as_ref().is_some_and(|a| a.testing.is_some()) => {
                    match self.scheduled(&task.project)? {
                        Some(project) => tests_run::step(self, task, &project),
                        None => Ok(()),
                    }
                }
                State::Waiting => self.start(task),
                State::Running => self.poll(task),
                State::Review => review::step(self, task),
                State::Done => match removal::purge(self, &task) {
                    Ok(false) => removal::step(self, task),
                    other => other.map(drop),
                },
                State::Failed => removal::purge(self, &task).map(drop),
            };
            if let Err(e) = done {
                first.get_or_insert(e);
            }
        }
        for (name, project) in projects.iter().filter(|(_, p)| p.is_scheduled()) {
            if let Err(e) = rules::step(self, name, project) {
                first.get_or_insert(e);
            }
        }
        first.map_or(Ok(()), Err)
    }

    fn call(&self, environment: &str, command: &str, args: Value) -> Result<Value, CallError> {
        self.environments.call(environment, command, args)
    }

    /// The providers the environment can start an agent of.
    fn configured(&self, environment: &str) -> Vec<String> {
        self.call(environment, "provider.check", json!({}))
            .ok()
            .and_then(|v| v.get("providers")?.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter(|p| p.get("configured") == Some(&Value::Bool(true)))
            .filter_map(|p| Some(p.get("provider")?.as_str()?.to_string()))
            .collect()
    }

    /// The project as it is now, unless it is being moved, stopped or no longer here.
    fn scheduled(&self, project: &str) -> Result<Option<Project>, Failure> {
        let found = self.store.projects()?.remove(project);
        Ok(found.filter(Project::is_scheduled))
    }

    /// Change the task if it is still as `seen` and its project still scheduled. `None`: someone
    /// else changed one of them meanwhile.
    fn commit(
        &self,
        seen: &Task,
        change: impl FnOnce(&mut Task) -> Result<(), Failure>,
    ) -> Result<Option<Task>, Failure> {
        let _writing = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        if self.scheduled(&seen.project)?.is_none() {
            return Ok(None);
        }
        self.write(seen, change)
    }

    /// `commit` with the writer's lock held, whatever became of the project.
    fn write(
        &self,
        seen: &Task,
        change: impl FnOnce(&mut Task) -> Result<(), Failure>,
    ) -> Result<Option<Task>, Failure> {
        let mut task = self.store.task(&seen.id)?;
        if task.revision != seen.revision {
            return Ok(None);
        }
        change(&mut task)?;
        // Nothing to write: no new revision.
        if task != *seen {
            task.revision += 1;
            self.store.save_task(&task)?;
        }
        Ok(Some(task))
    }

    /// Leave the task waiting. `pin`: its work is on this environment from now on.
    fn wait(
        &self,
        seen: &Task,
        reason: WaitingReason,
        seconds: i64,
        pin: Option<(&str, &str)>,
        message: Option<String>,
    ) -> Result<(), Failure> {
        let now = (self.now)();
        self.commit(seen, |task| {
            let new = task.waiting_reason != Some(reason);
            task.apply(Change::Wait(reason))?;
            task.not_before = Some(after(now, seconds));
            if let Some((environment, branch)) = pin {
                task.environment = environment.into();
                task.branch = Some(branch.into());
            }
            if let Some(message) = message.filter(|_| new) {
                note(task, &now.to_string(), message);
            }
            Ok(())
        })?;
        Ok(())
    }

    fn fail(&self, seen: &Task, error: &str, message: String) -> Result<(), Failure> {
        let now = (self.now)().to_string();
        self.commit(seen, |task| {
            task.apply(Change::Fail(error.into()))?;
            task.active = None;
            note(task, &now, message);
            Ok(())
        })?;
        Ok(())
    }

    fn start(&self, task: Task) -> Result<(), Failure> {
        let now = (self.now)();
        if task.not_before.as_deref().is_some_and(|t| ahead(t, now)) {
            return Ok(());
        }
        let Some(project) = self.scheduled(&task.project)? else {
            return Ok(());
        };
        if task.attempts.len() - task.retried_from >= max_attempts(&project) {
            return self.fail(&task, "too_many_attempts", "no attempt left".into());
        }
        let matrix = match (self.matrix)() {
            Ok(matrix) => matrix,
            Err(e) => {
                return self.wait(
                    &task,
                    WaitingReason::Operator,
                    RETRY_SECONDS,
                    None,
                    Some(e.message),
                )
            }
        };
        let chosen = match self.choose(&task, &project, &matrix)? {
            Ok(chosen) => chosen,
            Err(Unchosen::Missing(missing, why)) => {
                return self.wait(&task, missing.reason(), RETRY_SECONDS, None, why);
            }
            Err(Unchosen::Version(why) | Unchosen::Refused(why)) => {
                return self.wait(
                    &task,
                    WaitingReason::Operator,
                    OPERATOR_SECONDS,
                    None,
                    Some(why),
                );
            }
        };
        if chosen.inactive {
            let message = format!("the project turns the agent {} off", task.agent);
            return self.fail(&task, "agent_inactive", message);
        }
        let environment = chosen.environment.as_str();
        let branch = task.branch.clone().unwrap_or_else(|| branch_of(&task.id));

        let mut args = json!({"repo": chosen.repository.project, "branch": branch});
        if let Some(rule) = &task.rule {
            args["base"] = json!(rule.commit);
        }
        let up = self.call(environment, "workspace.up", args);
        let pin = Some((environment, branch.as_str()));
        let slug = match up {
            Ok(workspace) => workspace
                .get("slug")
                .and_then(Value::as_str)
                .filter(|s| spillway_common::contract::is_dns_label(s))
                .map(String::from),
            Err(CallError::Unreachable(why)) => {
                // The workspace may exist by now: the task stays with this environment.
                return self.wait(
                    &task,
                    WaitingReason::NoEnvironment,
                    RETRY_SECONDS,
                    pin,
                    Some(format!("{environment} did not answer: {why}")),
                );
            }
            Err(CallError::Refused(e)) => {
                let message = format!("{environment}: {}: {}", e.code, e.message);
                return match e.code {
                    ErrorCode::LimitReached | ErrorCode::Busy => self.wait(
                        &task,
                        WaitingReason::Limit,
                        RETRY_SECONDS,
                        None,
                        Some(message),
                    ),
                    _ => self.wait(
                        &task,
                        WaitingReason::Operator,
                        OPERATOR_SECONDS,
                        pin,
                        Some(message),
                    ),
                };
            }
        };
        let Some(slug) = slug else {
            return self.wait(
                &task,
                WaitingReason::Operator,
                OPERATOR_SECONDS,
                pin,
                Some(format!("{environment}: no workspace in the answer")),
            );
        };
        self.begin(task, &project, chosen, branch, slug)
    }

    /// The first environment that can take the task, with the model it would use.
    fn choose(
        &self,
        task: &Task,
        project: &Project,
        matrix: &Matrix,
    ) -> Result<Result<Chosen, Unchosen>, Failure> {
        let now = (self.now)();
        let mut excluded: Vec<String> = task
            .attempts
            .iter()
            .filter(|a| a.outcome.as_deref() == Some("quota"))
            .map(|a| a.model.clone())
            .collect();
        excluded.extend(
            self.store
                .cooldowns()?
                .into_iter()
                .filter(|(_, until)| ahead(until, now))
                .map(|(model, _)| model),
        );
        let candidates = if task.environment == "automatic" {
            project.environments.clone()
        } else {
            vec![task.environment.clone()]
        };
        let mut missing = Missing::Environment;
        // Why an environment that answers may not have the task.
        let mut refused = None;
        // Why the approval cannot be told.
        let mut unknown = None;
        for environment in candidates {
            let read = |command: &str| self.call(&environment, command, json!({})).ok();
            let Some(info) = read("environment.info")
                .and_then(|v| serde_json::from_value::<EnvironmentInfo>(v).ok())
            else {
                continue;
            };
            let has = |role| info.roles.as_ref().is_none_or(|r| r.contains(&role));
            if !has(Role::Dev) {
                continue;
            }
            let Some(list) =
                read("repo.list").and_then(|v| serde_json::from_value::<RepositoryList>(v).ok())
            else {
                continue;
            };
            let repository = match list.called(&task.project) {
                Ok(Some(repository)) => repository,
                Ok(None) => continue,
                Err(why) => {
                    refused.get_or_insert(format!("{environment}: {why}"));
                    continue;
                }
            };
            let base = repository.default_branch.as_deref().unwrap_or("main");
            let Ok(definition) =
                definition::read(self, &environment, &repository.project, base, false)
            else {
                continue;
            };
            // Of the project, not of this environment: no other one is tried.
            if let Some(why) = definition.hold {
                return Ok(Err(Unchosen::Version(why)));
            }
            // An approval is of a task of one repository.
            let repo = owner_repo(&repository.remote);
            let approval =
                approval::of_task(self.store, self.journal, task, repo)?.unwrap_or_else(|why| {
                    unknown = Some(why);
                    None
                });
            let approved_level = approval.as_ref().map(|a| a.level);
            // A task that has its workspace there takes no new place.
            let full = info
                .usage
                .workspaces
                .is_none_or(|n| n >= info.limits.max_workspaces);
            if full && task.workspace.is_none() && !self.holds(&environment, task, &repository) {
                missing = missing.max(Missing::Limit);
                continue;
            }
            let configured = self.configured(&environment);
            let failures = failures(task);
            let mut exclude = excluded.clone();
            let pick = loop {
                let pick = matrix.pick(&PickRequest {
                    level: task.level,
                    lane: if task.lane == "single" {
                        Lane::Single
                    } else {
                        Lane::Agent
                    },
                    project: &task.project,
                    agent: Some(&task.agent),
                    approved_level,
                    failures,
                    exclude: &exclude,
                });
                match pick {
                    Ok(p) if !configured.contains(&p.model.provider) => {
                        exclude.push(p.model.id.clone());
                    }
                    other => break other,
                }
            };
            let pick = match pick {
                Ok(pick) => pick,
                Err(Refusal::ApprovalRequired { .. }) => {
                    missing = missing.max(Missing::Approval);
                    continue;
                }
                Err(Refusal::NoModel { .. } | Refusal::UnknownLevel { .. }) => {
                    missing = missing.max(Missing::Model);
                    continue;
                }
            };
            let top_level = task.level.max(pick.model.level) >= matrix.top_level();
            let required = repository.isolation_required;
            if let Some(why) = definition.exposed(&task.project, required, top_level) {
                refused.get_or_insert(format!("{environment}: {why}"));
                continue;
            }
            // Where agents can read the orchestrator's key and state, no top level runs
            // without the operator having said so for this task.
            // This one runs on `local`, whatever its roles say.
            let shared = info.roles.as_ref().is_some_and(|r| {
                r.contains(&Role::Dev) && (environment == LOCAL || r.contains(&Role::Orchestrator))
            });
            let by_default = matches!(
                pick.level_5,
                Some(Level5::ProjectDefault | Level5::RoleDefault)
            );
            if shared && by_default && approved_level.is_none_or(|l| l < matrix.top_level()) {
                missing = missing.max(Missing::Approval);
                continue;
            }
            return Ok(Ok(Chosen {
                model: pick.model.id.clone(),
                provider: pick.model.provider.clone(),
                level: pick.model.level,
                picked_by: pick.picked_by.word(),
                approval: approval.filter(|_| pick.level_5 == Some(Level5::Approval)),
                inactive: !definition.active(&task.agent),
                language: definition.language,
                top_level,
                environment,
                repository,
            }));
        }
        Ok(Err(match (missing, refused) {
            (Missing::Environment, Some(why)) => Unchosen::Refused(why),
            _ => Unchosen::Missing(missing, unknown.filter(|_| missing == Missing::Approval)),
        }))
    }

    /// Whether the environment already has the workspace of the task: one that did not come up
    /// takes a place, and the task has not recorded it.
    fn holds(&self, environment: &str, task: &Task, repository: &Repository) -> bool {
        let Some(branch) = &task.branch else {
            return false;
        };
        task.environment == environment
            && self
                .call(environment, "workspace.list", json!({}))
                .ok()
                .and_then(|v| v.get("workspaces")?.as_array().cloned())
                .is_some_and(|all| {
                    all.iter().any(|w| {
                        w.get("branch").and_then(Value::as_str) == Some(branch)
                            && w.get("project").and_then(Value::as_str) == Some(&repository.project)
                    })
                })
    }

    /// Record the attempt, then start its session.
    fn begin(
        &self,
        task: Task,
        project: &Project,
        chosen: Chosen,
        branch: String,
        slug: String,
    ) -> Result<(), Failure> {
        let now = (self.now)();
        let number = u32::try_from(task.attempts.len() + 1).unwrap_or(u32::MAX);
        let agent = agent_of(&task);
        // `<forge>/<owner>/<repo>`: the journal names the last two, or more with subgroups.
        let repo = owner_repo(&chosen.repository.remote);
        let start = Start {
            id: String::new(),
            at: String::new(),
            task: task.id.clone(),
            repo: repo.into(),
            project: Some(task.project.clone()),
            kind: task.kind.clone(),
            level: task.level,
            model: chosen.model.clone(),
            agent: agent.clone(),
            language: task
                .language
                .clone()
                .or_else(|| chosen.language.clone())
                .unwrap_or_else(|| "none".into()),
            lane: task.lane.clone(),
            picked_by: chosen.picked_by.into(),
            escalated_from: task
                .attempts
                .last()
                .filter(|_| chosen.picked_by == "escalation")
                .and_then(|a| a.journal_id.clone()),
            approval: chosen.approval.as_ref().map(|a| a.id.clone()),
        };
        let recorded = chosen
            .approval
            .as_ref()
            .map_or(Ok(()), |a| journal::keep_approval(self.journal, a))
            .and_then(|()| journal::start(self.journal, now, start));
        let id = match recorded {
            Ok(id) => id,
            Err(why) => return self.fail(&task, "journal_unavailable", why),
        };
        let base = chosen
            .repository
            .default_branch
            .clone()
            .unwrap_or_else(|| "main".into());
        let committed = self.commit(&task, |t| {
            t.apply(Change::Start)?;
            t.environment.clone_from(&chosen.environment);
            t.branch = Some(branch.clone());
            t.workspace = Some(slug.clone());
            t.model = Some(chosen.model.clone());
            t.not_before = None;
            t.progress = progress(1);
            t.started_at.get_or_insert_with(|| now.to_string());
            t.active = Some(Active {
                started_at: now.to_string(),
                base,
                testing: None,
            });
            t.tested = None;
            t.accepted = None;
            t.pull_request = None;
            t.attempts.push(Attempt {
                number,
                agent: agent.clone(),
                model: chosen.model.clone(),
                level: chosen.level,
                tests: None,
                outcome: None,
                journal_id: Some(id.clone()),
                refused: false,
            });
            note(
                t,
                &now.to_string(),
                format!(
                    "attempt {number}: {agent} with {} on {}",
                    chosen.model, chosen.environment
                ),
            );
            Ok(())
        });
        let Some(running) = committed? else {
            // Stopped meanwhile: the recorded attempt never ran. If only its project was, the
            // task keeps the workspace that just came up.
            {
                let _writing = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
                if self.store.projects()?.contains_key(&task.project) {
                    self.write(&task, |t| {
                        t.environment.clone_from(&chosen.environment);
                        t.branch = Some(branch);
                        t.workspace = Some(slug);
                        Ok(())
                    })?;
                }
            }
            let ended = journal::Ended {
                id: &id,
                outcome: "error",
                tests_first_pass: false,
                attempts: u64::from(number),
                escalated: false,
                tokens: (None, None),
            };
            return journal::finish(self.journal, (self.now)(), ended)
                .map_err(|why| Failure::new("journal_unavailable", why));
        };
        let mut args = json!({
            "slug": slug, "role": agent, "provider": chosen.provider,
            "model": chosen.model, "brief": brief(&running, &branch),
            "attempt": number, "timeout_seconds": session_timeout(project),
        });
        // One that does not tell the rule does not know the argument, and refuses it.
        if chosen.top_level && chosen.repository.isolation_required.is_some() {
            args["top_level"] = true.into();
        }
        let answer = self.call(&chosen.environment, "agent.start", args);
        match answer {
            Ok(_) => {
                // Stopped while it was starting: do not leave it at work.
                if self.store.task(&running.id)?.state != State::Running {
                    let _ = self.call(&chosen.environment, "agent.stop", json!({"slug": slug}));
                }
                Ok(())
            }
            // It may run: the next look says.
            Err(CallError::Unreachable(_)) => self.unreachable(&running),
            Err(CallError::Refused(e)) => {
                let why = format!("{}: {}", e.code, e.message);
                let ending = Ending {
                    hold: true,
                    ..Ending::error(why)
                };
                self.finish(&running, project, ending)
            }
        }
    }

    fn unreachable(&self, seen: &Task) -> Result<(), Failure> {
        let now = (self.now)().to_string();
        self.commit(seen, |task| {
            if task.waiting_reason != Some(WaitingReason::EnvironmentUnreachable) {
                task.apply(Change::Wait(WaitingReason::EnvironmentUnreachable))?;
                let message = format!("{} does not answer", task.environment);
                note(task, &now, message);
            }
            Ok(())
        })?;
        Ok(())
    }

    fn poll(&self, task: Task) -> Result<(), Failure> {
        let (Some(slug), Some(active), Some(attempt)) =
            (&task.workspace, &task.active, task.attempts.last())
        else {
            return self.fail(
                &task,
                "inconsistent",
                "a running task without session".into(),
            );
        };
        let Some(project) = self.scheduled(&task.project)? else {
            return Ok(());
        };
        if active.testing.is_some() {
            return tests_run::step(self, task, &project);
        }
        let session = match self.call(&task.environment, "agent.show", json!({ "slug": slug })) {
            Ok(session) => session,
            Err(CallError::Refused(e)) if e.code == ErrorCode::UnknownWorkspace => {
                let ending = Ending::error("interrupted: the workspace is gone");
                return self.finish(&task, &project, ending);
            }
            Err(_) => return self.unreachable(&task),
        };
        let number = session.get("attempt").and_then(Value::as_u64);
        if number != Some(u64::from(attempt.number)) {
            let ending = Ending::error("interrupted: the session is gone");
            return self.finish(&task, &project, ending);
        }
        if session.get("state").and_then(Value::as_str) == Some("running") {
            let seen = self.commit(&task, |t| {
                if t.waiting_reason.is_some() {
                    t.apply(Change::Proceed)?;
                }
                Ok(())
            })?;
            let limit = i64::try_from(session_timeout(&project)).unwrap_or(i64::MAX);
            let over = active.started_at.parse::<Timestamp>().is_ok_and(|at| {
                (self.now)().duration_since(at).as_secs() > limit.saturating_add(STOP_GRACE_SECONDS)
            });
            if seen.is_some() && over {
                let _ = self.call(&task.environment, "agent.stop", json!({ "slug": slug }));
            }
            return Ok(());
        }
        let outcome = match session.get("outcome").and_then(Value::as_str) {
            Some("done") => "done",
            Some("gave-up") => "gave-up",
            Some("quota") => "quota",
            _ => "error",
        };
        let result = if outcome == "done" {
            let changes = json!({"slug": slug, "base": active.base});
            match self.call(&task.environment, "workspace.changes", changes) {
                Ok(changes) => Some(result_of(&changes)),
                Err(CallError::Unreachable(_)) => return self.unreachable(&task),
                Err(CallError::Refused(_)) => None,
            }
        } else {
            None
        };
        let count = |name: &str| session.get(name).and_then(Value::as_u64);
        if outcome == "done" && task.only_reports() {
            let tail = json!({"slug": slug, "tail": REPORT_TAIL});
            let report = match self.call(&task.environment, "agent.logs", tail) {
                Ok(logs) => lines_of(&logs),
                Err(CallError::Unreachable(_)) => return self.unreachable(&task),
                Err(CallError::Refused(_)) => Vec::new(),
            };
            let ending = Ending {
                outcome,
                exited: true,
                tokens: (count("tokens_in"), count("tokens_out")),
                result,
                why: "the session is done: its report is the result".into(),
                hold: false,
                tests: None,
                log: report,
                commit: None,
            };
            return self.finish(&task, &project, ending);
        }
        if outcome == "done" {
            let now = (self.now)().to_string();
            let testing = Testing {
                started: false,
                tokens_in: count("tokens_in"),
                tokens_out: count("tokens_out"),
                result,
            };
            let committed = self.commit(&task, |t| {
                if t.waiting_reason.is_some() {
                    t.apply(Change::Proceed)?;
                }
                t.progress = progress(2);
                if let Some(active) = &mut t.active {
                    active.testing = Some(testing);
                }
                note(t, &now, "the session is done: running the tests");
                Ok(())
            })?;
            return match committed {
                Some(task) => tests_run::step(self, task, &project),
                None => Ok(()),
            };
        }
        let ending = Ending {
            outcome,
            exited: session.get("exit_code").is_some_and(Value::is_i64),
            tokens: (count("tokens_in"), count("tokens_out")),
            result,
            why: format!("the session ended: {outcome}"),
            hold: false,
            tests: None,
            log: Vec::new(),
            commit: None,
        };
        self.finish(&task, &project, ending)
    }

    /// Close the attempt: the task goes to review, waits for another one, or fails.
    fn finish(&self, seen: &Task, project: &Project, ending: Ending) -> Result<(), Failure> {
        let now = (self.now)();
        let attempts = seen.attempts.len();
        let left = attempts - seen.retried_from < max_attempts(project);
        let Some(attempt) = seen.attempts.last() else {
            return Ok(());
        };
        // Tested again for another review: the journal already has the end of this attempt.
        let recorded = attempt.outcome.is_some();
        let id = attempt.journal_id.clone().filter(|_| !recorded);
        let model = attempt.model.clone();
        let outcome = ending.outcome;
        let tests = ending.tests;
        let green = outcome == "done" && tests != Some("red");
        // A higher level than the task asked for.
        let escalated = attempt.level > seen.level;
        let committed = self.commit(seen, |task| {
            // It may have been waiting for its tests.
            if task.state == State::Waiting {
                task.apply(Change::Start)?;
            }
            if let Some(attempt) = task.attempts.last_mut() {
                attempt.outcome = Some(outcome.into());
                attempt.tests = tests.map(String::from);
            }
            task.tested.clone_from(&ending.commit);
            if tests.is_some() {
                task.test_log = match tests {
                    Some("red") => ending.log.clone(),
                    _ => Vec::new(),
                };
            }
            task.active = None;
            note(task, &now.to_string(), &ending.why);
            if green && task.only_reports() {
                task.result.clone_from(&ending.result);
                task.report.clone_from(&ending.log);
                task.progress = progress(STEPS.len());
                task.apply(Change::Submit)?;
                task.apply(Change::Finish)
            } else if green {
                task.result.clone_from(&ending.result);
                task.progress = progress(3);
                task.review = None;
                task.reviewing = None;
                task.apply(Change::Submit)?;
                task.apply(Change::Wait(WaitingReason::Reviewer))
            } else if left {
                task.apply(Change::Requeue)?;
                if ending.hold {
                    task.not_before = Some(after(now, OPERATOR_SECONDS));
                    task.apply(Change::Wait(WaitingReason::Operator))?;
                }
                Ok(())
            } else {
                task.apply(Change::Fail("too_many_attempts".into()))
            }
        })?;
        let Some(task) = committed else {
            return Ok(());
        };
        // The model or its provider is in trouble: leave it aside for a while.
        if outcome == "quota" || (outcome == "error" && ending.exited) {
            let _writing = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
            let mut cooldowns = self.store.cooldowns()?;
            cooldowns.retain(|_, until| ahead(until, now));
            cooldowns.insert(model, after(now, COOLDOWN_SECONDS));
            self.store.save_cooldowns(&cooldowns)?;
        }
        let Some(id) = id else {
            return Ok(());
        };
        let ended = journal::Ended {
            id: &id,
            outcome,
            tests_first_pass: green && attempts == 1,
            attempts: attempts as u64,
            escalated,
            tokens: ending.tokens,
        };
        match journal::finish(self.journal, now, ended) {
            Ok(()) => Ok(()),
            Err(why) if task.state != State::Failed => self.fail(&task, "journal_unavailable", why),
            Err(why) => Err(Failure::new("journal_unavailable", why)),
        }
    }
}

fn failed(attempt: &Attempt) -> bool {
    attempt.refused
        || attempt.tests.as_deref() == Some("red")
        || attempt.outcome.as_deref() == Some("gave-up")
}

/// Red tests, refused reviews and gave-up sessions so far; quota and errors are not failures.
pub(crate) fn failures(task: &Task) -> u32 {
    let red = |a: &&Attempt| failed(a);
    u32::try_from(task.attempts.iter().filter(red).count()).unwrap_or(u32::MAX)
}

/// The agent of the next attempt: after a failure, the fixer.
fn agent_of(task: &Task) -> String {
    match task.attempts.last() {
        // A fixer has nothing to fix in a report.
        Some(last) if failed(last) && !task.only_reports() => "fixer".into(),
        _ => task.agent.clone(),
    }
}

/// One branch per task: `task/<day>-<random part of the id>`.
fn branch_of(id: &str) -> String {
    let lower = id.to_ascii_lowercase();
    let day = lower.get(..8).unwrap_or(&lower);
    let random = lower.rsplit('-').next().unwrap_or(&lower);
    format!("task/{day}-{random}")
}

/// What the session is asked to do.
fn brief(task: &Task, branch: &str) -> String {
    let attempt = task.attempts.len();
    let mut brief = format!(
        "# Task: {}\n\n\
         Project: {}. Type: {}. Level: {}. Attempt {attempt}.\n\
         Work in the current folder, on the branch {branch}. Commit your work; do not push.\n\n\
         ## Instructions\n\n{}\n",
        task.title, task.project, task.kind, task.level, task.instructions
    );
    if let Some(review) = task.review.as_ref().filter(|r| r.state != "accepted") {
        brief.push_str("\n## A reviewer refused the previous attempt\n\n");
        for remark in &review.remarks {
            brief.push_str(remark);
            brief.push('\n');
        }
    }
    if !task.test_log.is_empty() {
        brief.push_str("\n## The tests were red\n\nThe end of their output:\n\n");
        for line in &task.test_log {
            brief.push_str(line);
            brief.push('\n');
        }
    }
    brief
}

/// The `lines` of an answer, safe to keep and show.
fn lines_of(answer: &Value) -> Vec<String> {
    answer["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(clean)
        .collect()
}

/// A line an environment printed, safe to keep and show.
fn clean(line: impl AsRef<str>) -> String {
    line.as_ref()
        .chars()
        .filter(|c| !fields::is_unsafe_char(*c))
        .take(MAX_MESSAGE_CHARS)
        .collect()
}

/// `workspace.changes`, bounded.
pub(crate) fn result_of(changes: &Value) -> Outcome {
    let files = changes
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_FILES)
        .filter_map(|f| {
            let count = |name| f.get(name).and_then(Value::as_u64).unwrap_or(0);
            let path = f.get("path")?.as_str()?;
            Some(File {
                path: path
                    .chars()
                    .filter(|c| !fields::is_unsafe_char(*c))
                    .collect(),
                added: count("added"),
                removed: count("removed"),
            })
        })
        .collect();
    Outcome { files, tests: None }
}

#[cfg(test)]
mod tests;
