//! Moving a project to another orchestrator, for the command line and the desktop application:
//! export on the old one, import and assign on the new one, release on the old one. Until the
//! release, a failure gives the project back to the old one, and leaves nothing on the new one.

use serde_json::{json, Value};

use crate::environments::LOCAL;

/// Where a move stopped.
#[derive(Debug)]
pub enum Stopped<E> {
    /// The old orchestrator does not manage the project.
    NotManaged,
    /// The new one already does.
    AlreadyManaged,
    /// Its tasks run on `local`, which is another machine for the new orchestrator.
    Local,
    /// An orchestrator did not answer: nothing was touched.
    Before(E),
    /// It failed before the release. `back`: the old orchestrator has the project again.
    Undone { error: E, back: bool },
    /// The project runs on the new one, but the old one kept it exported.
    Unreleased(E),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Moved {
    /// How many.
    pub tasks: usize,
    /// The rules that were enabled. They are off on the new orchestrator: what the old one says
    /// does not decide what runs there.
    pub rules: Vec<String>,
}

/// Move `project` through `call(orchestrator, command, args)`.
pub fn project<E>(
    mut call: impl FnMut(&str, &str, Value) -> Result<Value, E>,
    from: &str,
    to: &str,
    project: &str,
) -> Result<Moved, Stopped<E>> {
    let mut managed = |on: &str| -> Result<Option<Value>, Stopped<E>> {
        let status = call(on, "status", json!({})).map_err(Stopped::Before)?;
        let projects = status["projects"].as_array();
        Ok(projects.and_then(|p| p.iter().find(|p| p["project"] == project).cloned()))
    };
    let Some(settings) = managed(from)? else {
        return Err(Stopped::NotManaged);
    };
    let environments = settings["environments"].as_array();
    if environments.is_some_and(|e| e.iter().any(|name| name == LOCAL)) {
        return Err(Stopped::Local);
    }
    // It must answer, and not have the project already.
    if managed(to)?.is_some() {
        return Err(Stopped::AlreadyManaged);
    }
    let exported = match call(from, "project.export", json!({ "project": project })) {
        Ok(exported) => exported,
        Err(error) => {
            let back = give_back(&mut call, from, project, None);
            return Err(Stopped::Undone { error, back });
        }
    };
    let settings = json!({
        "project": project,
        "environments": exported["environments"],
        "max_attempts": exported["max_attempts"],
        "session_timeout_seconds": exported["session_timeout_seconds"],
    });
    let tasks = exported["tasks"].as_array().cloned().unwrap_or_default();
    let moved = tasks
        .iter()
        // One at a time: a request is bounded.
        .try_for_each(|task| {
            let args = json!({"project": project, "tasks": [task]});
            call(to, "project.import", args).map(drop)
        })
        .and_then(|()| call(to, "project.assign", settings.clone()).map(drop));
    if let Err(error) = moved {
        // Nothing stays on the new one, which did not have the project: neither the tasks it took,
        // nor the project if only its answer was lost. Refused when there is nothing to remove.
        for command in ["project.export", "project.release"] {
            let _ = call(to, command, json!({ "project": project }));
        }
        let back = give_back(&mut call, from, project, Some(settings));
        return Err(Stopped::Undone { error, back });
    }
    call(from, "project.release", json!({ "project": project })).map_err(Stopped::Unreleased)?;
    Ok(Moved {
        tasks: tasks.len(),
        rules: exported["rules"]
            .as_object()
            .map(|rules| rules.keys().cloned().collect())
            .unwrap_or_default(),
    })
}

/// Assign the project to the old orchestrator again. Without the exported settings, those its
/// status gives are used.
fn give_back<E>(
    call: &mut impl FnMut(&str, &str, Value) -> Result<Value, E>,
    from: &str,
    project: &str,
    settings: Option<Value>,
) -> bool {
    let settings = settings.or_else(|| {
        let status = call(from, "status", json!({})).ok()?;
        let found = status["projects"]
            .as_array()?
            .iter()
            .find(|p| p["project"] == project)?;
        Some(json!({"project": project, "environments": found["environments"]}))
    });
    settings.is_some_and(|s| call(from, "project.assign", s).is_ok())
}
