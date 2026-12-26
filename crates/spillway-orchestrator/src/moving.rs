//! `project.stop` and `start`: the work on one project, the others going on.
//!
//! `project.export`, `import` and `release`: moving a project to another orchestrator. The client
//! drives it: export here, import and assign there, release here. Until the release, assigning the
//! project here again takes it back.

use serde_json::{json, Value};
use spillway_common::envelope::ErrorCode;
use spillway_common::request::{Actor, Request};

use crate::api::Context;
use crate::environments::CallError;
use crate::error::Failure;
use crate::journal;
use crate::rules::ProjectRules;
use crate::scheduler::note;
use crate::store::{is_file_id, Project, Store};
use crate::task::{Change, State, Task, FORMAT};

fn project_of<'a>(request: &'a Request, more: &[&str]) -> Result<&'a str, Failure> {
    let mut allowed = vec!["project"];
    allowed.extend_from_slice(more);
    request.allow_args(&allowed)?;
    if request.actor != Actor::Operator {
        return Err(Failure::new(
            "not_permitted",
            format!("{} is for the operator", request.command),
        ));
    }
    request
        .args
        .get("project")
        .and_then(Value::as_str)
        .ok_or_else(|| Failure::invalid("`project` is required"))
}

pub(crate) fn not_assigned() -> Failure {
    Failure::new(
        "project_not_assigned",
        "this orchestrator does not manage the project",
    )
}

/// Stop whatever is at work on a task, and close its open attempt in the journal. A task that
/// was running waits again. Refused if a session cannot be stopped.
pub fn halt(cx: &Context, mut task: Task) -> Result<Task, Failure> {
    // A reviewer may be at work too.
    let at_work =
        task.state == State::Running || task.reviewing.as_ref().is_some_and(|r| r.model.is_some());
    if at_work {
        if let Some(slug) = &task.workspace {
            let args = json!({ "slug": slug });
            match cx.environments.call(&task.environment, "agent.stop", args) {
                Ok(_) => {}
                // Nothing is left to stop.
                Err(CallError::Refused(e)) if e.code == ErrorCode::UnknownWorkspace => {}
                Err(_) => {
                    return Err(Failure::runtime(
                        "a session could not be stopped: the task is left as it was",
                    ))
                }
            }
        }
    }
    if task.state == State::Running {
        task.apply(Change::Requeue)?;
    }
    task.active = None;
    // A reviewer that is stopped gives no verdict.
    if task.reviewing.take().is_some_and(|r| r.model.is_some()) {
        if let Some(review) = &mut task.review {
            review.state = "no_verdict".into();
        }
    }
    let attempts = task.attempts.len() as u64;
    let open = task.attempts.last_mut().filter(|a| a.outcome.is_none());
    if let Some(attempt) = open {
        attempt.outcome = Some("error".into());
        if let Some(id) = attempt.journal_id.clone() {
            let ended = journal::Ended {
                id: &id,
                outcome: "error",
                tests_first_pass: false,
                attempts,
                escalated: false,
                tokens: (None, None),
            };
            journal::finish(cx.journal, cx.time, ended)
                .map_err(|why| Failure::new("journal_unavailable", why))?;
        }
    }
    Ok(task)
}

/// Whether something runs for the task: a session, its tests or a reviewer.
fn is_at_work(task: &Task) -> bool {
    task.state == State::Running
        || task.active.as_ref().is_some_and(|a| a.testing.is_some())
        || task.reviewing.as_ref().is_some_and(|r| r.model.is_some())
}

/// Give out no more task of the project and start none of its rules, until `project.start`. What
/// is at work is only stopped with `stop_tasks`: those tasks then wait.
pub fn stop(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    let project = project_of(request, &["stop_tasks"])?;
    let stop_tasks = match request.args.get("stop_tasks") {
        None | Some(Value::Null) => false,
        Some(value) => value
            .as_bool()
            .ok_or_else(|| Failure::invalid("`stop_tasks` must be true or false"))?,
    };
    let mut projects = store.projects()?;
    let settings = projects
        .get_mut(project)
        .filter(|p| !p.exported)
        .ok_or_else(not_assigned)?;
    if let Some(since) = &settings.stopped_at {
        return Ok(json!({ "project": project, "stopped_at": since, "tasks": [] }));
    }
    let at_work: Vec<Task> = store
        .tasks()?
        .into_iter()
        .filter(|t| t.project == project && is_at_work(t))
        .collect();
    let ids: Vec<String> = at_work.iter().map(|t| t.id.clone()).collect();
    if !ids.is_empty() && !stop_tasks {
        let mut failure = Failure::new(
            "tasks_running",
            format!("{} task(s) of the project are at work", ids.len()),
        );
        failure.details.insert("tasks".into(), json!(ids));
        return Err(failure);
    }
    for task in at_work {
        let mut task = halt(cx, task)?;
        note(&mut task, cx.now, "stopped with the project");
        task.revision += 1;
        store.save_task(&task)?;
    }
    // Last: if a session could not be stopped, the project goes on. The writer's lock is held.
    settings.stopped_at = Some(cx.now.into());
    store.save_projects(&projects)?;
    Ok(json!({ "project": project, "stopped_at": cx.now, "tasks": ids }))
}

pub fn start(store: &Store, request: &Request) -> Result<Value, Failure> {
    let project = project_of(request, &[])?;
    let mut projects = store.projects()?;
    let settings = projects
        .get_mut(project)
        .filter(|p| !p.exported)
        .ok_or_else(not_assigned)?;
    if settings.stopped_at.take().is_some() {
        store.save_projects(&projects)?;
    }
    Ok(json!({ "project": project, "stopped_at": null }))
}

pub fn export(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    let project = project_of(request, &[])?;
    let mut projects = store.projects()?;
    let settings = projects.get_mut(project).ok_or_else(not_assigned)?;
    // From now on the scheduler leaves the project alone.
    settings.exported = true;
    let settings: Project = settings.clone();
    store.save_projects(&projects)?;
    let mut tasks = Vec::new();
    for task in store.tasks()?.into_iter().filter(|t| t.project == project) {
        let before = task.clone();
        let mut task = halt(cx, task)?;
        if task != before {
            note(&mut task, cx.now, "stopped to move the project");
            task.revision += 1;
            store.save_task(&task)?;
        }
        tasks.push(task);
    }
    Ok(json!({
        "project": project,
        "environments": settings.environments,
        "max_attempts": settings.max_attempts,
        "session_timeout_seconds": settings.session_timeout_seconds,
        "tasks": tasks,
        // What the operator enabled; the passes stay behind.
        "rules": store.rules(project)?.enabled,
    }))
}

pub fn import(store: &Store, request: &Request) -> Result<Value, Failure> {
    let project = project_of(request, &["tasks", "rules"])?;
    if store.projects()?.get(project).is_some_and(|p| !p.exported) {
        return Err(Failure::new(
            "project_already_assigned",
            "this orchestrator already manages the project",
        ));
    }
    let given = request
        .args
        .get("tasks")
        .and_then(Value::as_array)
        .ok_or_else(|| Failure::invalid("`tasks` must be a list"))?;
    let mut tasks = Vec::new();
    for value in given {
        let mut task: Task = serde_json::from_value(value.clone())
            .map_err(|_| Failure::invalid("a task is not in the expected format"))?;
        // The id is a file name here.
        if task.format != FORMAT || !is_file_id(&task.id) || task.project != project {
            return Err(Failure::invalid("a task is not one of this project"));
        }
        if task.state == State::Running {
            return Err(Failure::new(
                "invalid_state",
                "a running task cannot move: `project.export` stops it first",
            ));
        }
        if store.task(&task.id).is_ok_and(|t| t.project != project) {
            return Err(Failure::invalid("a task id is already taken"));
        }
        // An approval is in the journal of the machine where it was given.
        task.approval = None;
        task.active = None;
        task.reviewing = None;
        task.not_before = None;
        tasks.push(task);
    }
    if let Some(rules) = request.args.get("rules").filter(|r| !r.is_null()) {
        let enabled = serde_json::from_value(rules.clone())
            .map_err(|_| Failure::invalid("`rules` is not in the expected format"))?;
        // A new start: neither the passes nor the heads of an earlier stay count.
        let state = ProjectRules {
            enabled,
            ..ProjectRules::default()
        };
        store.save_rules(project, &state)?;
    }
    for task in &tasks {
        store.save_task(task)?;
    }
    Ok(json!({ "project": project, "imported": tasks.len() }))
}

pub fn release(store: &Store, request: &Request) -> Result<Value, Failure> {
    let project = project_of(request, &[])?;
    let mut projects = store.projects()?;
    let settings = projects.get(project).ok_or_else(not_assigned)?;
    if !settings.exported {
        return Err(Failure::new(
            "invalid_state",
            "`project.export` comes before `project.release`",
        ));
    }
    let mut released = 0;
    for task in store.tasks()?.iter().filter(|t| t.project == project) {
        store.remove_task(&task.id)?;
        released += 1;
    }
    store.remove_rules(project)?;
    projects.remove(project);
    store.save_projects(&projects)?;
    Ok(json!({ "project": project, "released": released }))
}
