//! What `serve` does with the reaction rules: read them at the base branch, notice the events of
//! the forge and of the clock, and follow each pass to its end.
//!
//! The forge is asked by an environment, with the project's deploy key: nothing calls the
//! orchestrator, and it holds no token. What an environment answers is untrusted, branch names
//! included.

use std::collections::BTreeMap;
use std::sync::PoisonError;

use jiff::{SignedDuration, Timestamp};
use serde_json::{json, Value};
use spillway_common::envelope::ErrorCode;
use spillway_common::environment::{EnvironmentInfo, Role as EnvironmentRole};
use spillway_common::repository::RepositoryList;
use spillway_project::catalog::{Item, Kind};
use spillway_project::definition::{read_rules, Action, Severity, Trigger};

use super::{after, ahead, clean, definition, Scheduler, RETRY_SECONDS};
use crate::environments::CallError;
use crate::error::Failure;
use crate::rules::{self, Ended, Event, Heads, Known, Pass, Place, ProjectRules, Role};
use crate::store::Project;
use crate::task::{Entry, Progress, RuleOrigin, State, Task, WaitingReason, FORMAT};

/// Between two looks at the forge, with and without an enabled rule.
const WATCH_SECONDS: i64 = 60;
const IDLE_SECONDS: i64 = 300;
/// A scheduled time seen later than this is missed, not caught up.
const GRACE_SECONDS: i64 = 600;
/// How long a pass waits for an environment that does not answer.
const PATIENCE_SECONDS: i64 = 3600;
/// Between two looks at a run.
const POLL_SECONDS: i64 = 10;
/// Passes of one rule on one environment that are not over.
const MAX_OPEN: usize = 10;
const MAX_PROBLEMS: usize = 20;

pub(super) fn step(
    scheduler: &Scheduler<'_>,
    project: &str,
    settings: &Project,
) -> Result<(), Failure> {
    let state = scheduler.store.rules(project)?;
    let now = (scheduler.now)();
    // Enabled by the operator account since the last look, which planned a long wait.
    let soon = now + SignedDuration::from_secs(WATCH_SECONDS);
    let idle = |next: &str| !state.enabled.is_empty() && ahead(next, soon);
    if state
        .next_look
        .as_deref()
        .is_none_or(|t| !ahead(t, now) || idle(t))
    {
        look(scheduler, project, settings, &state)?;
    }
    follow(scheduler, project)
}

/// Change the state file, which the requests of the operator change too.
fn change(
    scheduler: &Scheduler<'_>,
    project: &str,
    change: impl FnOnce(&mut ProjectRules) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let _writing = scheduler
        .writer
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    // Moved meanwhile, its state is not ours any more; stopped, nothing starts.
    if scheduler
        .store
        .projects()?
        .get(project)
        .is_none_or(|p| !p.is_scheduled())
    {
        return Ok(());
    }
    let before = scheduler.store.rules(project)?;
    let mut state = before.clone();
    change(&mut state)?;
    if state != before {
        state.trim();
        scheduler.store.save_rules(project, &state)?;
    }
    Ok(())
}

/// The environments of the project, and the runners they use.
fn places(
    scheduler: &Scheduler<'_>,
    project: &str,
    settings: &Project,
    before: &[Place],
) -> (Vec<Place>, Option<Source>) {
    let mut found: Vec<Place> = Vec::new();
    let mut source = None;
    for name in &settings.environments {
        let read = |command: &str| scheduler.call(name, command, json!({})).ok();
        let info = read("environment.info")
            .and_then(|v| serde_json::from_value::<EnvironmentInfo>(v).ok());
        let Some(info) = info else {
            // What it was, or a dev environment that never answered.
            let mut gone: Vec<Place> = before.iter().filter(|p| p.via == *name).cloned().collect();
            if gone.is_empty() {
                gone.push(place(name, Role::Dev, name));
            }
            for place in &mut gone {
                place.reason = Some("unreachable".into());
            }
            found.extend(gone);
            continue;
        };
        let has = |role| info.roles.as_ref().is_none_or(|r| r.contains(&role));
        if !has(EnvironmentRole::Dev) {
            continue;
        }
        let clone = read("repo.list")
            .and_then(|v| serde_json::from_value::<RepositoryList>(v).ok())
            .and_then(|list| {
                list.repositories
                    .into_iter()
                    .find(|r| r.project.rsplit('/').next() == Some(project))
            });
        let mut dev = place(name, Role::Dev, name);
        match clone {
            None => dev.reason = Some("not_cloned".into()),
            Some(clone) => {
                dev.repository = Some(clone.project.clone());
                source.get_or_insert(Source {
                    environment: name.clone(),
                    repository: clone.project,
                    base: clone.default_branch.unwrap_or_else(|| "main".into()),
                });
            }
        }
        if let Some(runner) = &info.runner {
            found.push(Place {
                name: clean(runner),
                role: Role::Runner,
                ..dev.clone()
            });
        }
        found.push(dev);
    }
    // One runner may serve several environments: the first that can use it.
    found.sort_by_key(|p| p.reason.is_some());
    let mut kept: Vec<Place> = Vec::new();
    for place in found {
        if !kept
            .iter()
            .any(|k| k.name == place.name && k.role == place.role)
        {
            kept.push(place);
        }
    }
    kept.sort_by(|a, b| a.name.cmp(&b.name));
    (kept, source)
}

fn place(name: &str, role: Role, via: &str) -> Place {
    Place {
        name: name.into(),
        role,
        via: via.into(),
        repository: None,
        reason: None,
    }
}

/// Where the project is read from.
struct Source {
    environment: String,
    repository: String,
    base: String,
}

/// What a look brings back.
struct Seen {
    rules: Vec<Known>,
    problems: Vec<String>,
    base: String,
    branches: BTreeMap<String, String>,
    /// Number and head, in order.
    pull_requests: Vec<(u64, String)>,
}

/// Why it brings nothing back; `incompatible`: the environment is too old to answer.
struct Blind {
    why: String,
    incompatible: bool,
}

impl From<String> for Blind {
    fn from(why: String) -> Self {
        Self {
            why,
            incompatible: false,
        }
    }
}

fn see(scheduler: &Scheduler<'_>, source: &Source) -> Result<Seen, Blind> {
    let name = &source.environment;
    let asked = json!({"project": source.repository});
    let refs = scheduler
        .call(name, "project.refs", asked)
        .map_err(|e| match e {
            CallError::Unreachable(why) => format!("{name} does not answer: {why}").into(),
            CallError::Refused(e) => Blind {
                incompatible: e.code == ErrorCode::UnknownCommand,
                why: format!("{name}: {}: {}", e.code, e.message),
            },
        })?;
    let (branches, pull_requests) = heads_of(&refs);
    let mut read = definition::read(scheduler, name, &source.repository, &source.base, false)?;
    // The clone is behind the forge: a rule changed there would not be seen.
    let head = branches.get(&source.base);
    if head.is_some() && head != read.commit.as_ref() {
        read = definition::read(scheduler, name, &source.repository, &source.base, true)?;
    }
    if let Some(why) = read.hold {
        return Err(why.into());
    }
    if !read.knows_rules {
        return Err(Blind {
            why: format!("{name} does not give the rules of a project: update spillway-env there"),
            incompatible: true,
        });
    }
    let (known, problems) = match &read.rules {
        None if read.rules_omitted => (
            Vec::new(),
            vec!["the rules file is not a text file of at most 64 KiB".into()],
        ),
        None => (Vec::new(), Vec::new()),
        Some(text) => understand(text, read.items.as_deref()),
    };
    Ok(Seen {
        rules: known,
        problems,
        base: source.base.clone(),
        branches,
        pull_requests,
    })
}

fn understand(text: &str, items: Option<&[Item]>) -> (Vec<Known>, Vec<String>) {
    let (found, problems) = read_rules(text, items);
    let mut problems: Vec<String> = problems
        .into_iter()
        // An inactive agent is said by the rule itself.
        .filter(|p| p.severity == Severity::Error)
        .take(MAX_PROBLEMS)
        .map(|p| clean(format!("{}: {}: {}", p.pointer, p.code, p.message)))
        .collect();
    let known = found
        .into_iter()
        .map(|rule| {
            if rules::unknown_time_zone(&rule.trigger) {
                problems.push(format!(
                    "/rules/{}/timezone: this machine does not know the time zone: the rule will \
                     not start",
                    rule.name
                ));
            }
            // Without a definition, nothing is turned off.
            let agent_active = rule.agent().map(|agent| {
                items.is_none_or(|items| {
                    items
                        .iter()
                        .any(|i| i.kind == Kind::Agent && i.key == agent && i.active)
                })
            });
            Known { rule, agent_active }
        })
        .collect();
    (known, problems)
}

/// The branches with their head, and the pull requests in order.
fn heads_of(refs: &Value) -> (BTreeMap<String, String>, Vec<(u64, String)>) {
    let entries = |name: &str| refs[name].as_array().cloned().unwrap_or_default();
    let commit = |entry: &Value| {
        entry["commit"]
            .as_str()
            .filter(|c| c.len() <= 64 && c.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(String::from)
    };
    let branches = entries("branches")
        .iter()
        .filter_map(|b| Some((clean(b["name"].as_str()?), commit(b)?)))
        .collect();
    let mut pull_requests: Vec<_> = entries("pull_requests")
        .iter()
        .filter_map(|p| Some((p["number"].as_u64()?, commit(p)?)))
        .collect();
    pull_requests.sort();
    (branches, pull_requests)
}

/// Read the environments, the forge and the rules, then start what the events ask for.
fn look(
    scheduler: &Scheduler<'_>,
    project: &str,
    settings: &Project,
    before: &ProjectRules,
) -> Result<(), Failure> {
    let (mut found, source) = places(scheduler, project, settings, &before.places);
    let seen = match &source {
        Some(source) => see(scheduler, source).map_err(|blind| {
            if blind.incompatible {
                for place in found.iter_mut().filter(|p| p.via == source.environment) {
                    place.reason = Some("incompatible".into());
                }
            }
            blind.why
        }),
        None => Err("no environment of the project answers and has its clone".to_string()),
    };
    // The calls took a while.
    let now = (scheduler.now)();
    change(scheduler, project, |state| {
        state.places = found;
        match seen {
            // The events are for the next look that works.
            Err(why) => state.error = Some(clean(why)),
            Ok(seen) => {
                state.error = None;
                state.checked_at = Some(now.to_string());
                state.base = Some(seen.base.clone());
                state.rules.clone_from(&seen.rules);
                state.problems.clone_from(&seen.problems);
                start(state, &seen, now)?;
                state.heads = Some(Heads {
                    pull_request: seen.pull_requests.last().map_or(0, |(number, _)| *number),
                    branches: seen.branches,
                });
                state.looked_at = Some(now.to_string());
            }
        }
        let wait = if state.enabled.is_empty() {
            IDLE_SECONDS
        } else {
            WATCH_SECONDS
        };
        state.next_look = Some(after(now, wait));
        Ok(())
    })
}

/// An event, and the commit it is about.
struct Happened {
    event: Event,
    commit: Option<String>,
    /// Why it starts nothing: a stable word, and the same for people.
    refused: Option<(&'static str, String)>,
}

/// The events of one enabled rule since the last look.
fn events(
    trigger: &Trigger,
    since: &str,
    state: &ProjectRules,
    seen: &Seen,
    now: Timestamp,
) -> Vec<Happened> {
    let head = seen.branches.get(&seen.base).cloned();
    let time = |text: &str| text.parse::<Timestamp>().ok();
    let looked_at = state.looked_at.as_deref().and_then(time);
    // The heads of a look older than the rule would start it on what happened before it was
    // enabled: this look is then its first one, and only takes note.
    let heads = state.heads.as_ref().filter(|_| time(since) <= looked_at);
    match trigger {
        Trigger::Push { .. } => {
            let Some(heads) = heads else {
                return Vec::new();
            };
            seen.branches
                .iter()
                .filter(|(name, _)| trigger.watches(name, &seen.base))
                .filter(|(name, commit)| heads.branches.get(*name) != Some(*commit))
                .map(|(name, commit)| Happened {
                    event: Event::Push {
                        branch: name.clone(),
                        before: heads.branches.get(name).cloned(),
                    },
                    commit: Some(commit.clone()),
                    refused: None,
                })
                .collect()
        }
        Trigger::PullRequest => {
            let Some(heads) = heads else {
                return Vec::new();
            };
            seen.pull_requests
                .iter()
                .filter(|(number, _)| *number > heads.pull_request)
                .map(|(number, commit)| Happened {
                    event: Event::PullRequest { number: *number },
                    commit: Some(commit.clone()),
                    // Nobody with a right on the repository wrote it, and the clone has not it.
                    refused: (!seen.branches.values().any(|c| c == commit)).then(|| {
                        let why = "its head is no branch of the repository: it comes from a fork";
                        ("fork", why.into())
                    }),
                })
                .collect()
        }
        Trigger::Schedule { .. } => {
            let from = [time(since), looked_at]
                .into_iter()
                .flatten()
                .max()
                .unwrap_or(now);
            let mut due = rules::due(trigger, from, now);
            let on_time = due
                .pop_if(|t| now.duration_since(*t) <= SignedDuration::from_secs(GRACE_SECONDS))
                .map(|t| Happened {
                    event: Event::Schedule { at: t.to_string() },
                    commit: head.clone(),
                    refused: match &head {
                        Some(_) => None,
                        None => Some(("no_commit", "the base branch is not on the forge".into())),
                    },
                });
            let missed = due.last().map(|last| Happened {
                event: Event::Schedule {
                    at: last.to_string(),
                },
                commit: None,
                refused: Some((
                    "missed",
                    format!("{} not started: nothing was watching then", due.len()),
                )),
            });
            missed.into_iter().chain(on_time).collect()
        }
    }
}

/// Add the passes the events ask for.
fn start(state: &mut ProjectRules, seen: &Seen, now: Timestamp) -> Result<(), Failure> {
    let mut added = Vec::new();
    for (known, place, since) in state.active() {
        for happened in events(&known.rule.trigger, since, state, seen, now) {
            added.push((known.clone(), place.clone(), happened));
        }
    }
    for (known, place, happened) in added {
        let rule = &known.rule.name;
        let same = |p: &Pass| p.rule == *rule && p.environment == place.name && p.result.is_none();
        // A later push on a branch that still waits: only the last one counts.
        if let Event::Push { branch, .. } = &happened.event {
            let waiting = state.passes.iter_mut().find(|p| {
                same(p)
                    && p.started_at.is_none()
                    && matches!(&p.event, Event::Push { branch: b, .. } if b == branch)
            });
            if let Some(pass) = waiting {
                pass.commit = happened.commit;
                continue;
            }
        }
        let mut pass = Pass {
            id: spillway_log::journal::new_id(now).map_err(Failure::runtime)?,
            rule: rule.clone(),
            environment: place.name.clone(),
            event: happened.event,
            commit: happened.commit,
            at: now.to_string(),
            started_at: None,
            finished_at: None,
            result: None,
            reason: None,
            note: None,
            task: None,
            via: None,
            not_before: None,
        };
        let refused = happened.refused.or_else(|| {
            let agent = known
                .rule
                .agent()
                .filter(|_| known.agent_active == Some(false))?;
            Some((
                "agent_inactive",
                format!("the project turns the agent {agent} off"),
            ))
        });
        if let Some((reason, why)) = refused {
            pass.end(now, Ended::Skipped, reason, why);
        } else if state.passes.iter().filter(|p| same(p)).count() >= MAX_OPEN {
            let why = format!("{MAX_OPEN} passes of the rule are not over");
            pass.end(now, Ended::Skipped, "too_many", why);
        }
        state.passes.push(pass);
    }
    Ok(())
}

/// Bring each open pass one step further. One at a time runs for a rule on an environment.
fn follow(scheduler: &Scheduler<'_>, project: &str) -> Result<(), Failure> {
    let state = scheduler.store.rules(project)?;
    let now = (scheduler.now)();
    let mut busy: Vec<(&str, &str)> = state
        .passes
        .iter()
        .filter(|p| p.result.is_none() && p.started_at.is_some())
        .map(|p| (p.rule.as_str(), p.environment.as_str()))
        .collect();
    for pass in state.passes.iter().filter(|p| p.result.is_none()) {
        if pass.not_before.as_deref().is_some_and(|t| ahead(t, now)) {
            continue;
        }
        let key = (pass.rule.as_str(), pass.environment.as_str());
        if pass.started_at.is_some() {
            match (&pass.task, &pass.via) {
                (Some(task), _) => follow_task(scheduler, project, pass, task)?,
                (None, Some(via)) => follow_run(scheduler, project, pass, via)?,
                (None, None) => end(scheduler, project, pass, Ended::Failed, "error", "")?,
            }
        } else if !state.is_enabled(&pass.rule, &pass.environment) {
            let why = "the rule was turned off";
            end(scheduler, project, pass, Ended::Skipped, "disabled", why)?;
        } else if !busy.contains(&key) {
            busy.push(key);
            begin(scheduler, project, &state, pass)?;
        }
    }
    Ok(())
}

/// Change one pass that is still open.
fn update(
    scheduler: &Scheduler<'_>,
    project: &str,
    pass: &Pass,
    update: impl FnOnce(&mut Pass),
) -> Result<(), Failure> {
    change(scheduler, project, |state| {
        let open = state
            .passes
            .iter_mut()
            .find(|p| p.id == pass.id && p.result.is_none());
        if let Some(pass) = open {
            update(pass);
        }
        Ok(())
    })
}

fn end(
    scheduler: &Scheduler<'_>,
    project: &str,
    pass: &Pass,
    result: Ended,
    reason: &str,
    note: &str,
) -> Result<(), Failure> {
    let now = (scheduler.now)();
    update(scheduler, project, pass, |p| {
        p.end(now, result, reason, clean(note));
    })
}

/// Try again later, or give up on an environment that has not answered for long.
fn later(scheduler: &Scheduler<'_>, project: &str, pass: &Pass, why: &str) -> Result<(), Failure> {
    let now = (scheduler.now)();
    let since = pass.started_at.as_ref().unwrap_or(&pass.at);
    let patient = since
        .parse::<Timestamp>()
        .is_ok_and(|at| now.duration_since(at).as_secs() < PATIENCE_SECONDS);
    // A run that has started goes on without us: it is only given up when it cannot be started.
    if patient || pass.started_at.is_some() {
        return update(scheduler, project, pass, |p| {
            p.not_before = Some(after(now, RETRY_SECONDS));
            p.note = Some(clean(why));
        });
    }
    end(scheduler, project, pass, Ended::Failed, "unreachable", why)
}

fn begin(
    scheduler: &Scheduler<'_>,
    project: &str,
    state: &ProjectRules,
    pass: &Pass,
) -> Result<(), Failure> {
    // Changed or removed since the event.
    let Some(known) = state.known(&pass.rule) else {
        let why = "the project has no such rule any more";
        return end(scheduler, project, pass, Ended::Skipped, "rule_gone", why);
    };
    let place = state.place(&pass.environment, rules::role_of(&known.rule));
    let (Some(place), Some(commit)) = (place, &pass.commit) else {
        let why = "the environment cannot take this rule any more";
        return end(scheduler, project, pass, Ended::Failed, "environment", why);
    };
    match &known.rule.action {
        Action::Agent {
            agent,
            level,
            instructions,
        } => {
            if known.agent_active == Some(false) {
                let why = format!("the project turns the agent {agent} off");
                return end(
                    scheduler,
                    project,
                    pass,
                    Ended::Skipped,
                    "agent_inactive",
                    &why,
                );
            }
            let top = match (scheduler.matrix)() {
                Ok(matrix) => matrix.top_level(),
                Err(e) => return later(scheduler, project, pass, &e.message),
            };
            if *level > top {
                let why = format!("the matrix has levels 1 to {top}");
                return end(
                    scheduler,
                    project,
                    pass,
                    Ended::Failed,
                    "unknown_level",
                    &why,
                );
            }
            let now = (scheduler.now)();
            let task = Task {
                format: FORMAT,
                id: spillway_log::journal::new_id(now).map_err(Failure::runtime)?,
                title: clean(&known.rule.title),
                project: project.into(),
                kind: kind_of(agent).into(),
                instructions: format!("{instructions}\n\n{}", why_now(pass, commit)),
                level: *level,
                agent: agent.clone(),
                language: None,
                lane: "agent".into(),
                state: State::Waiting,
                waiting_reason: None,
                error: None,
                model: None,
                environment: place.name.clone(),
                branch: None,
                workspace: None,
                created_at: now.to_string(),
                started_at: None,
                progress: Progress::default(),
                log: vec![Entry {
                    at: now.to_string(),
                    message: format!("created by the rule {}", pass.rule),
                }],
                result: None,
                attempts: Vec::new(),
                pull_request: None,
                card: None,
                review: None,
                revision: 0,
                approval: None,
                active: None,
                retried_from: 0,
                not_before: None,
                reviewing: None,
                tested: None,
                accepted: None,
                removal: None,
                test_log: Vec::new(),
                rule: Some(RuleOrigin {
                    name: pass.rule.clone(),
                    pass: pass.id.clone(),
                    commit: commit.clone(),
                }),
                report: Vec::new(),
            };
            // Under one lock: a pass never has a task it does not name.
            change(scheduler, project, |state| {
                let open = state
                    .passes
                    .iter_mut()
                    .find(|p| p.id == pass.id && p.result.is_none() && p.commit == pass.commit);
                if let Some(open) = open {
                    scheduler.store.save_task(&task)?;
                    open.task = Some(task.id.clone());
                    open.started_at = Some(now.to_string());
                    open.note = None;
                }
                Ok(())
            })
        }
        Action::Run { .. } => {
            let Some(repository) = &place.repository else {
                return later(scheduler, project, pass, "the project is not cloned there");
            };
            let args = json!({
                "project": repository, "rule": pass.rule, "commit": commit, "id": pass.id,
                "base": state.base.as_deref().unwrap_or("main"),
            });
            let now = (scheduler.now)();
            match scheduler.call(&place.via, "rule.start", args) {
                Ok(_) => update(scheduler, project, pass, |p| {
                    p.started_at = Some(now.to_string());
                    p.via = Some(place.via.clone());
                    p.not_before = Some(after(now, POLL_SECONDS));
                    // What runs is what was asked, whatever was pushed since.
                    p.commit = Some(commit.clone());
                    p.note = None;
                }),
                // It may have started: asked again with the same id, it is the same run.
                Err(CallError::Unreachable(why)) => later(scheduler, project, pass, &why),
                Err(CallError::Refused(e)) if e.code == ErrorCode::Busy => {
                    later(scheduler, project, pass, &e.message)
                }
                Err(CallError::Refused(e)) => {
                    let reason = match e.code {
                        ErrorCode::CommandNotApproved => "not_approved",
                        _ => "refused",
                    };
                    end(scheduler, project, pass, Ended::Failed, reason, &e.message)
                }
            }
        }
    }
}

/// The type of the task, for the journal.
fn kind_of(agent: &str) -> &'static str {
    match agent {
        "project-lead" | "lead-architect" => "planning",
        "dev-back" | "dev-front" => "code",
        "qa-back" | "qa-front" => "tests",
        "fixer" => "debug",
        _ => "misc",
    }
}

/// What the agent is told of the event. The names come from the forge: cleaned, and quoted as
/// data.
fn why_now(pass: &Pass, commit: &str) -> String {
    let event = match &pass.event {
        Event::Push {
            branch,
            before: Some(before),
        } => format!("new commits on the branch `{branch}`, after {before} and up to {commit}"),
        Event::Push {
            branch,
            before: None,
        } => format!("the new branch `{branch}`, at {commit}"),
        Event::PullRequest { number } => {
            format!("the pull request {number} was opened, its head is {commit}")
        }
        Event::Schedule { at } => format!("scheduled at {at}, on the base branch at {commit}"),
    };
    format!(
        "## Why this task exists\n\nThe rule `{}` of the project started it: {event}. The current \
         folder is at that commit.",
        pass.rule
    )
}

fn follow_task(
    scheduler: &Scheduler<'_>,
    project: &str,
    pass: &Pass,
    task: &str,
) -> Result<(), Failure> {
    let (result, reason, note) = match scheduler.store.task(task) {
        Err(e) if e.code == "unknown_task" => (Ended::Failed, "task_gone", String::new()),
        Err(e) => return Err(e),
        Ok(task) => match task.state {
            State::Failed => {
                let why = task.error.unwrap_or_default();
                (Ended::Failed, "task_failed", why)
            }
            State::Done => (Ended::Done, "done", String::new()),
            // The agent and the reviewers are done with it: the rest is the operator's.
            State::Review if task.waiting_reason == Some(WaitingReason::Publication) => {
                (Ended::Done, "to_publish", String::new())
            }
            _ => return Ok(()),
        },
    };
    end(scheduler, project, pass, result, reason, &note)
}

fn follow_run(
    scheduler: &Scheduler<'_>,
    project: &str,
    pass: &Pass,
    via: &str,
) -> Result<(), Failure> {
    let args = json!({"id": pass.id, "tail": 1});
    let status = match scheduler.call(via, "rule.show", args) {
        Ok(status) => status,
        Err(CallError::Unreachable(why)) => return later(scheduler, project, pass, &why),
        Err(CallError::Refused(e)) => {
            return end(
                scheduler,
                project,
                pass,
                Ended::Failed,
                "refused",
                &e.message,
            )
        }
    };
    if status["state"] == "running" {
        let now = (scheduler.now)();
        return update(scheduler, project, pass, |p| {
            p.not_before = Some(after(now, POLL_SECONDS));
            p.note = None;
        });
    }
    let (result, reason, note) = match status["outcome"].as_str() {
        Some("passed") => (Ended::Done, "done", String::new()),
        Some("red") => {
            let code = status["exit_code"].as_i64().unwrap_or(1);
            (Ended::Failed, "exit_status", format!("exit status {code}"))
        }
        Some("runner_unreachable") => (Ended::Failed, "runner_unreachable", String::new()),
        Some("timeout") => (Ended::Failed, "timeout", String::new()),
        Some("cancelled") => (Ended::Failed, "cancelled", String::new()),
        _ => (Ended::Failed, "error", String::new()),
    };
    end(scheduler, project, pass, result, reason, &note)
}
