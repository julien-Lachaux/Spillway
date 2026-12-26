//! After the merge: remove the workspace, without `force`. A worktree with changes stays, and
//! the operator is told.

use std::sync::PoisonError;

use jiff::{SignedDuration, Timestamp};
use serde_json::json;
use spillway_common::envelope::ErrorCode;

use super::{after, ahead, note, Scheduler, OPERATOR_SECONDS};
use crate::environments::CallError;
use crate::error::Failure;
use crate::task::State;
use crate::task::Task;

/// How long a finished task is kept after its last log entry.
const KEPT_HOURS: i64 = 90 * 24;

/// Remove a task that finished long ago. A `done` one whose workspace is still to be removed
/// stays. `false`: the task is kept.
pub(super) fn purge(scheduler: &Scheduler<'_>, task: &Task) -> Result<bool, Failure> {
    if task.state == State::Done && task.workspace.is_some() && task.removal.is_none() {
        return Ok(false);
    }
    let last = task.log.last().map_or(&task.created_at, |e| &e.at);
    let old = last.parse::<Timestamp>().is_ok_and(|at| {
        (scheduler.now)().duration_since(at) > SignedDuration::from_hours(KEPT_HOURS)
    });
    if !old {
        return Ok(false);
    }
    let _writing = scheduler
        .writer
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    // Retried meanwhile: it stays.
    if scheduler.store.task(&task.id)?.revision != task.revision {
        return Ok(false);
    }
    scheduler.store.remove_task(&task.id)?;
    Ok(true)
}

pub(super) fn step(scheduler: &Scheduler<'_>, task: Task) -> Result<(), Failure> {
    let now = (scheduler.now)();
    let Some(slug) = task.workspace.clone() else {
        return Ok(());
    };
    if task.removal.is_some() || task.not_before.as_deref().is_some_and(|t| ahead(t, now)) {
        return Ok(());
    }
    let args = json!({ "slug": slug });
    let (removal, message) = match scheduler.call(&task.environment, "workspace.down", args) {
        Ok(_) => (Some("removed"), format!("workspace {slug} removed")),
        Err(CallError::Refused(e)) if e.code == ErrorCode::UnknownWorkspace => (
            Some("removed"),
            format!("workspace {slug} was already gone"),
        ),
        Err(CallError::Refused(e)) if e.code == ErrorCode::WorktreeDirty => (
            Some("kept"),
            format!(
                "workspace {slug} kept, its worktree has changes: {}",
                e.message
            ),
        ),
        // Unreachable, busy, or a failing `down` command: again later.
        Err(e) => {
            let why = match e {
                CallError::Unreachable(why) => why,
                CallError::Refused(e) => format!("{}: {}", e.code, e.message),
            };
            (None, format!("workspace {slug} not removed yet: {why}"))
        }
    };
    scheduler.commit(&task, |t| {
        t.not_before = removal.is_none().then(|| after(now, OPERATOR_SECONDS));
        // Said once while it goes on failing.
        if removal.is_some() || t.log.last().is_none_or(|e| e.message != message) {
            note(t, &now.to_string(), &message);
        }
        t.removal = removal.map(String::from);
        Ok(())
    })?;
    Ok(())
}
