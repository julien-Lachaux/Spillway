//! `task.publication`, `task.pull-request` and `task.link`: what the client reports about the
//! pull request (only the workstation pushes) and the card of a task.

use serde_json::{json, Value};
use spillway_common::request::{Actor, Request};
use spillway_log::fields;

use crate::api::card;
use crate::error::Failure;
use crate::scheduler::{note, progress};
use crate::store::Store;
use crate::task::{Change, PullRequest, State, Task, WaitingReason};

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
