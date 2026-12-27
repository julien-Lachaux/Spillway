//! `task.publication`, `task.pull-request` and `task.link`: what the client reports about the
//! pull request (only the workstation pushes) and the card of a task. `task.review`: what could
//! not be published is reviewed again.

use serde_json::{json, Value};
use spillway_common::repository::RepositoryList;
use spillway_common::request::{Actor, Request};
use spillway_log::fields;

use crate::api::{card, Context};
use crate::environments::CallError;
use crate::error::Failure;
use crate::scheduler::{note, progress, result_of};
use crate::store::Store;
use crate::task::{Active, Change, PullRequest, State, Task, Testing, WaitingReason};

const MAX_TITLE_CHARS: usize = 200;

fn task_of(store: &Store, request: &Request) -> Result<Task, Failure> {
    if request.actor != Actor::Operator {
        return Err(Failure::new(
            "not_permitted",
            format!("{} is for the operator", request.command),
        ));
    }
    let id = request
        .args
        .get("task")
        .and_then(Value::as_str)
        .ok_or_else(|| Failure::invalid("`task` is required"))?;
    store.task(id)
}

fn save(store: &Store, mut task: Task) -> Result<Value, Failure> {
    task.revision += 1;
    store.save_task(&task)?;
    Ok(json!({ "task": task }))
}

pub fn publication(store: &Store, now: &str, request: &Request) -> Result<Value, Failure> {
    request.allow_args(&["task", "number", "title"])?;
    let mut task = task_of(store, request)?;
    if task.state != State::Review || task.waiting_reason != Some(WaitingReason::Publication) {
        return Err(Failure::new(
            "invalid_state",
            "the task does not wait for publication",
        ));
    }
    let number = request
        .args
        .get("number")
        .and_then(Value::as_u64)
        .filter(|n| *n > 0)
        .ok_or_else(|| Failure::invalid("`number` must be a positive number"))?;
    let title: String = request
        .args
        .get("title")
        .and_then(Value::as_str)
        .ok_or_else(|| Failure::invalid("`title` is required"))?
        .chars()
        .filter(|c| !fields::is_unsafe_char(*c))
        .take(MAX_TITLE_CHARS)
        .collect();
    fields::secret_free("`title`", &title).map_err(Failure::invalid)?;
    task.pull_request = Some(PullRequest {
        number,
        title,
        state: "open".into(),
    });
    note(
        &mut task,
        now,
        format!("published as pull request {number}"),
    );
    save(store, task)
}

/// `task.review`: the branch is no longer what was accepted, or cannot be sent as it is. What it
/// holds now goes through the project's tests, then through both reviewers, in the same attempt.
pub fn review_again(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    request.allow_args(&["task"])?;
    let mut task = task_of(store, request)?;
    if task.state != State::Review
        || task.waiting_reason != Some(WaitingReason::Publication)
        || task.pull_request.is_some()
    {
        return Err(Failure::new(
            "invalid_state",
            "only a task that waits for publication, without a pull request, is reviewed again",
        ));
    }
    let silent = |error| match error {
        CallError::Unreachable(_) => {
            Failure::runtime("the environment of the task does not answer")
        }
        CallError::Refused(e) => {
            Failure::new("runtime_error", format!("{}: {}", e.code, e.message))
        }
    };
    let ask = |command, args| cx.environments.call(&task.environment, command, args);
    let repositories = ask("repo.list", json!({})).map_err(silent)?;
    let repositories: RepositoryList = serde_json::from_value(repositories)
        .map_err(|_| Failure::runtime("the environment gives no list of repositories"))?;
    let base = repositories
        .called(&task.project)
        .map_err(Failure::runtime)?
        .map(|r| r.default_branch.unwrap_or_else(|| "main".into()))
        .ok_or_else(|| Failure::runtime("the environment no longer holds the repository"))?;
    let args = json!({"slug": task.workspace, "base": base});
    let changes = ask("workspace.changes", args).map_err(silent)?;

    task.apply(Change::Requeue)?;
    task.apply(Change::Start)?;
    task.accepted = None;
    task.reviewing = None;
    task.review = None;
    task.not_before = None;
    task.progress = progress(2);
    task.active = Some(Active {
        started_at: cx.now.into(),
        base,
        testing: Some(Testing {
            started: false,
            tokens_in: None,
            tokens_out: None,
            result: Some(result_of(&changes)),
        }),
    });
    note(&mut task, cx.now, "another review asked by the operator");
    save(store, task)
}

/// `task.link`: the card of a task, as the client reads it on the board.
pub fn link(store: &Store, now: &str, request: &Request) -> Result<Value, Failure> {
    request.allow_args(&["task", "card"])?;
    let mut task = task_of(store, request)?;
    let linked =
        card(request.args.get("card"))?.ok_or_else(|| Failure::invalid("`card` is required"))?;
    if task.card.as_ref() == Some(&linked) {
        return Ok(json!({ "task": task }));
    }
    note(&mut task, now, format!("linked to the card {}", linked.id));
    task.card = Some(linked);
    save(store, task)
}

pub fn pull_request(store: &Store, now: &str, request: &Request) -> Result<Value, Failure> {
    request.allow_args(&["task", "state", "done"])?;
    let mut task = task_of(store, request)?;
    let state = request
        .args
        .get("state")
        .and_then(Value::as_str)
        .filter(|s| ["open", "merged", "closed"].contains(s))
        .ok_or_else(|| Failure::invalid("`state` must be open, merged or closed"))?;
    let done = match request.args.get("done") {
        None | Some(Value::Null) => false,
        Some(value) => value
            .as_bool()
            .ok_or_else(|| Failure::invalid("`done` must be true or false"))?,
    };
    if done && state != "closed" {
        return Err(Failure::invalid("`done` goes with the state `closed`"));
    }
    if task.state != State::Review {
        return Err(Failure::new("invalid_state", "the task is not in review"));
    }
    let Some(pull_request) = &mut task.pull_request else {
        return Err(Failure::new(
            "invalid_state",
            "the task has no pull request: `task.publication` first",
        ));
    };
    if pull_request.state == state && !done {
        return Ok(json!({ "task": task }));
    }
    pull_request.state = state.into();
    let how = if done { ", done for the operator" } else { "" };
    note(&mut task, now, format!("pull request {state}{how}"));
    if state == "merged" || done {
        task.apply(Change::Finish)?;
        task.progress = progress(5);
    }
    save(store, task)
}
