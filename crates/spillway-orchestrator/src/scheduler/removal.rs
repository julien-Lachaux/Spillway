//! After the merge: remove the workspace, without `force`. A worktree with changes stays, and
//! the operator is told.

use serde_json::json;
use spillway_common::envelope::ErrorCode;

use super::{after, ahead, note, Scheduler, OPERATOR_SECONDS};
use crate::environments::CallError;
use crate::error::Failure;
use crate::task::Task;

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
