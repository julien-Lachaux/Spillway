//! The notifications about what has ended: a failed run, a finished task, a merged pull request,
//! an update. What still waits for the operator is an [`crate::Issue`].

use std::collections::BTreeMap;

use jiff::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};

use crate::events::{clean, Event, Fact};
use crate::{Error, Store};

/// Shorter than the life of a read mark, so that a read notification never comes back unread.
const KEPT_DAYS: i64 = 30;
const MAX_NOTICES: usize = 200;

/// A run of a runner, reduced to what is judged of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedRun {
    pub environment: String,
    pub id: String,
    pub project: String,
    /// The label its client gave.
    pub label: String,
    pub state: String,
    pub finished_at: Option<String>,
}

/// A task an orchestrator closed as done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedTask {
    pub orchestrator: String,
    pub task: String,
    pub project: String,
    pub at: String,
    /// `None`: the orchestrator does not list the task any more.
    pub title: Option<String>,
    /// The number of its pull request, once merged.
    pub merged: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Danger,
    Info,
    Ok,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Ended {
    RunFailed {
        run: String,
        project: String,
        label: String,
        /// `failed`, `timeout` or `disconnected`.
        state: String,
    },
    TaskDone {
        task: String,
        project: String,
        title: Option<String>,
    },
    PullRequestMerged {
        task: String,
        project: String,
        title: Option<String>,
        number: u64,
    },
    EnvironmentUpdated {
        from: String,
        to: String,
    },
    UpdateAvailable {
        version: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    /// `<environment>/<kind>/<object>/<time>`, as the identifier of an issue.
    pub id: String,
    pub at: String,
    pub severity: Tone,
    pub environment: String,
    pub read: bool,
    #[serde(flatten)]
    pub what: Ended,
}

fn notice(environment: &str, object: &str, at: &str, severity: Tone, what: Ended) -> Notice {
    let kind = match &what {
        Ended::RunFailed { .. } => "run",
        Ended::TaskDone { .. } | Ended::PullRequestMerged { .. } => "task-done",
        Ended::EnvironmentUpdated { .. } => "updated",
        Ended::UpdateAvailable { .. } => "behind",
    };
    let object = crate::attention::part(object);
    Notice {
        id: format!("{environment}/{kind}/{object}/{at}"),
        at: at.into(),
        severity,
        environment: environment.into(),
        read: false,
        what,
    }
}

/// The notifications of what ended, the newest first. `since` is when each environment was first
/// read: what ended before is not news, nor what ended more than 30 days ago.
pub fn notices(
    runs: &[EndedRun],
    tasks: &[EndedTask],
    events: &[Event],
    since: &BTreeMap<String, String>,
    now: Timestamp,
) -> Vec<Notice> {
    let mut all: Vec<(Timestamp, Notice)> = Vec::new();
    let oldest = now
        .checked_sub((KEPT_DAYS * 24).hours())
        .unwrap_or(Timestamp::MIN);
    // The time as read, when it is news.
    let news = |environment: &str, at: &str| {
        let first: Timestamp = since.get(environment)?.parse().ok()?;
        let at: Timestamp = at.parse().ok()?;
        (at >= first && at >= oldest).then_some(at)
    };
    for run in runs {
        // A cancelled run was stopped by someone.
        if !["failed", "timeout", "disconnected"].contains(&run.state.as_str()) {
            continue;
        }
        let Some(at) = run
            .finished_at
            .as_deref()
            .and_then(|at| news(&run.environment, at))
        else {
            continue;
        };
        let what = Ended::RunFailed {
            run: clean(&run.id),
            project: clean(&run.project),
            label: clean(&run.label),
            state: run.state.clone(),
        };
        let time = at.to_string();
        let one = notice(&run.environment, &run.id, &time, Tone::Danger, what);
        all.push((at, one));
    }
    for ended in tasks {
        let Some(at) = news(&ended.orchestrator, &ended.at) else {
            continue;
        };
        let (task, project) = (clean(&ended.task), clean(&ended.project));
        let title = ended.title.as_deref().map(clean);
        let what = match ended.merged {
            Some(number) => Ended::PullRequestMerged {
                task,
                project,
                title,
                number,
            },
            None => Ended::TaskDone {
                task,
                project,
                title,
            },
        };
        let time = at.to_string();
        let one = notice(&ended.orchestrator, &ended.task, &time, Tone::Ok, what);
        all.push((at, one));
    }
    for event in events {
        let (object, what) = match &event.fact {
            Fact::EnvironmentUpdated { from, to } => (
                to,
                Ended::EnvironmentUpdated {
                    from: from.clone(),
                    to: to.clone(),
                },
            ),
            Fact::UpdateAvailable { version } => (
                version,
                Ended::UpdateAvailable {
                    version: version.clone(),
                },
            ),
            _ => continue,
        };
        if let Some(at) = news(&event.environment, &event.at) {
            let time = at.to_string();
            let one = notice(&event.environment, object, &time, Tone::Info, what);
            all.push((at, one));
        }
    }
    all.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    all.truncate(MAX_NOTICES);
    all.into_iter().map(|(_, notice)| notice).collect()
}

/// Say which ones the operator has already read.
pub fn set_notices_read(notices: &mut [Notice], store: &Store) -> Result<(), Error> {
    for notice in notices {
        notice.read = store.is_read(&notice.id)?;
    }
    Ok(())
}
