//! The project's tests, after a session that says done: `workspace.tests-start` then
//! `tests-show`, until the runner has answered. The attempt stays open meanwhile.
//!
//! Only `passed`, and `none` for a project that declares no test, let the work go on. A red run
//! is a failure of the attempt. Anything else waits.

use serde_json::{json, Value};
use spillway_common::envelope::ErrorCode;

use super::{after, ahead, clean, note, Ending, Scheduler, OPERATOR_SECONDS, RETRY_SECONDS};
use crate::environments::CallError;
use crate::error::Failure;
use crate::store::Project;
use crate::task::{Change, State, Task, WaitingReason};

const LOG_TAIL: u32 = 50;

pub(super) fn step(
    scheduler: &Scheduler<'_>,
    task: Task,
    project: &Project,
) -> Result<(), Failure> {
    let now = (scheduler.now)();
    if task.not_before.as_deref().is_some_and(|t| ahead(t, now)) {
        return Ok(());
    }
    let (Some(slug), Some(active)) = (task.workspace.clone(), task.active.clone()) else {
        return Ok(());
    };
    let Some(testing) = active.testing.clone() else {
        return Ok(());
    };
    let (command, args) = if testing.started {
        (
            "workspace.tests-show",
            json!({"slug": slug, "tail": LOG_TAIL}),
        )
    } else {
        (
            "workspace.tests-start",
            json!({"slug": slug, "base": active.base}),
        )
    };
    let status = match scheduler.call(&task.environment, command, args) {
        Ok(status) => status,
        Err(CallError::Unreachable(_)) if task.state == State::Running => {
            return scheduler.unreachable(&task)
        }
        Err(CallError::Unreachable(_)) => {
            let reason = Some(WaitingReason::NoEnvironment);
            let why = "tests: the environment does not answer";
            return keep(
                scheduler,
                &task,
                testing.started,
                reason,
                RETRY_SECONDS,
                why,
            );
        }
        Err(CallError::Refused(e)) if e.code == ErrorCode::UnknownWorkspace => {
            let ending = Ending::error("interrupted: the workspace is gone");
            return scheduler.finish(&task, project, ending);
        }
        // Started by a call whose answer was lost.
        Err(CallError::Refused(e)) if e.code == ErrorCode::Busy => {
            return keep(scheduler, &task, true, None, RETRY_SECONDS, "");
        }
        Err(CallError::Refused(e)) => {
            // Unapproved commands and uncommitted changes need someone; the rest, a runner.
            let (reason, seconds) = match e.code {
                ErrorCode::CommandNotApproved | ErrorCode::WorktreeDirty => {
                    (WaitingReason::Operator, OPERATOR_SECONDS)
                }
                _ => (WaitingReason::Runner, RETRY_SECONDS),
            };
            let why = format!("tests not run: {}: {}", e.code, e.message);
            return keep(scheduler, &task, false, Some(reason), seconds, &why);
        }
    };
    if status["state"] == "running" {
        return keep(scheduler, &task, true, None, 0, "");
    }
    let outcome = status["outcome"].as_str().unwrap_or("error");
    let tests = match outcome {
        "passed" => Some("green"),
        "none" => None,
        "red" => Some("red"),
        other => {
            let why = format!("tests not finished: {}", clean(other));
            let reason = Some(WaitingReason::Runner);
            return keep(scheduler, &task, false, reason, RETRY_SECONDS, &why);
        }
    };
    let log = status["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(clean)
        .collect();
    let commit = status["commit"].as_str().map(clean);
    let ending = Ending {
        outcome: "done",
        exited: true,
        tokens: (testing.tokens_in, testing.tokens_out),
        result: testing.result.map(|mut r| {
            r.tests = tests.map(String::from);
            r
        }),
        why: match tests {
            Some(tests) => format!("tests: {tests}"),
            None => "the project declares no test".into(),
        },
        hold: false,
        tests,
        log,
        commit: commit.filter(|_| tests.is_some()),
    };
    scheduler.finish(&task, project, ending)
}

/// Stay with the tests: remember whether they run, and what the task waits for. A task that
/// waits for them is `waiting`, with its attempt still open.
fn keep(
    scheduler: &Scheduler<'_>,
    task: &Task,
    started: bool,
    reason: Option<WaitingReason>,
    seconds: i64,
    why: &str,
) -> Result<(), Failure> {
    let now = (scheduler.now)();
    scheduler.commit(task, |t| {
        if let Some(testing) = t.active.as_mut().and_then(|a| a.testing.as_mut()) {
            testing.started = started;
        }
        t.not_before = (seconds > 0).then(|| after(now, seconds));
        let Some(reason) = reason else {
            return match t.state {
                State::Waiting => t.apply(Change::Start),
                _ if t.waiting_reason.is_some() => t.apply(Change::Proceed),
                _ => Ok(()),
            };
        };
        if t.waiting_reason != Some(reason) {
            note(t, &now.to_string(), why);
        }
        if t.state == State::Running {
            t.apply(Change::Requeue)?;
        }
        t.apply(Change::Wait(reason))
    })?;
    Ok(())
}
