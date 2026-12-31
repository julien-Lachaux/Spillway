//! What happened: the lines of the journal, gathered from who records each, and the notifications
//! about what has ended (`specs/spec-ui-data.md`, "Who records what").

use std::collections::{BTreeMap, BTreeSet};
use std::thread;

use serde::Serialize;
use serde_json::{Map, Value};
use spillway::transport::Program;
use spillway_common::environment::Role;
use spillway_orchestrator::rules::{Ended as PassEnd, PassOf, PassState};
use spillway_ui_data::{
    notices, observe_orchestrator, reading, set_notices_read, EndedRun, EndedTask, Event, Kind,
    Notice, Seen, SeenOrchestrator, Snapshot, Status,
};

use crate::app::{lock, now, App};
use crate::reads::{list, ActivityKind, Collected, Orchestrator, Run};
use crate::snapshots::time;
use crate::{CommandError, Fleet};

/// Lines given at once, the last ones.
const MAX_LINES: usize = 2000;

/// A pass of a rule, without what its agent or its run said.
#[derive(Debug, Serialize)]
pub(crate) struct Pass {
    rule: String,
    project: String,
    state: PassState,
    result: Option<PassEnd>,
    /// A stable word for how it ended.
    reason: Option<String>,
    duration_seconds: Option<i64>,
    task: Option<String>,
    /// Whose task it is.
    orchestrator: String,
}

/// One line of the journal: exactly one of `entry`, `event` and `pass`.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum Line {
    /// Of the journal of attempts of the environment.
    Attempt {
        environment: String,
        at: String,
        entry: Box<spillway_log::event::Event>,
    },
    /// Observed by this workstation.
    Observed {
        environment: String,
        at: String,
        event: spillway_ui_data::Fact,
    },
    /// Kept by an orchestrator.
    Pass {
        environment: String,
        at: String,
        pass: Pass,
    },
}

impl Line {
    fn at(&self) -> &str {
        match self {
            Self::Attempt { at, .. } | Self::Observed { at, .. } | Self::Pass { at, .. } => at,
        }
    }
}

/// The lines of an environment's journal of attempts that could not be read.
#[derive(Debug, Serialize)]
pub(crate) struct Unreadable {
    environment: String,
    lines: u64,
}

#[derive(Debug, Serialize)]
pub(crate) struct Journal {
    #[serde(flatten)]
    collected: Collected<Line>,
    /// Never left out in silence: the journal is not what it seems.
    unreadable: Vec<Unreadable>,
}

/// What runners and orchestrators say has ended.
pub(crate) struct Ended {
    runs: Vec<EndedRun>,
    tasks: Vec<EndedTask>,
    missing: Vec<String>,
}

/// `f` of each item at the same time, in the order of the items.
fn together<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<Option<R>> {
    thread::scope(|scope| {
        let calls: Vec<_> = items
            .iter()
            .map(|item| scope.spawn(|| f(item)))
            .collect::<Vec<_>>();
        calls.into_iter().map(|call| call.join().ok()).collect()
    })
}

impl<F: Fleet> App<F> {
    /// The attempts of an environment, and how many of its lines could not be read. `None`: it did
    /// not answer.
    fn attempts(&self, name: &str) -> Option<(Vec<Line>, u64)> {
        let data = self
            .fleet
            .call(name, Program::Env, "journal.export", Map::new())
            .ok()?;
        // Those the environment could not read itself.
        let mut unreadable = data.get("skipped").and_then(Value::as_u64).unwrap_or(0);
        // Read as a journal line is: same format, same rules.
        let read = |value: &Value| {
            let entry = spillway_log::event::Event::from_line(value.to_string().as_bytes()).ok()?;
            Some(Line::Attempt {
                environment: name.into(),
                at: value.get("at")?.as_str()?.to_string(),
                entry: Box::new(entry),
            })
        };
        let mut lines = Vec::new();
        for value in list(data, "events")? {
            match read(&value) {
                Some(line) => lines.push(line),
                None => unreadable = unreadable.saturating_add(1),
            }
        }
        Some((lines, unreadable))
    }

    /// The passes of every rule of an orchestrator. `None`: it did not answer, or is too old to
    /// give them together.
    fn passes(&self, orchestrator: &str) -> Option<Vec<Line>> {
        self.fleet
            .version(orchestrator, Program::Orchestrator)
            .ok()?;
        let data = self
            .fleet
            .call(orchestrator, Program::Orchestrator, "rule.runs", Map::new())
            .ok()?;
        let lines = list(data, "runs")?.into_iter().filter_map(|value| {
            let PassOf {
                project,
                rule,
                pass,
            } = serde_json::from_value(value).ok()?;
            Some(Line::Pass {
                // For an orchestrator, `local` is its own environment.
                environment: match pass.environment.as_str() {
                    "local" => orchestrator.into(),
                    _ => pass.environment,
                },
                at: pass.finished_at.unwrap_or(pass.at),
                pass: Pass {
                    rule,
                    project,
                    state: pass.state,
                    result: pass.result,
                    reason: pass.reason,
                    duration_seconds: pass.duration_seconds,
                    task: pass.task,
                    orchestrator: orchestrator.into(),
                },
            })
        });
        Some(lines.collect())
    }

    pub(crate) fn journal(&self) -> Result<Journal, CommandError> {
        let environments = self.environments()?;
        let named: Vec<(&str, bool)> = environments
            .iter()
            .filter(|s| s.status != Status::Absent)
            .filter_map(|s| Some((s.name.as_deref()?, s.status == Status::Ok)))
            .collect();
        let orchestrators: Vec<(&str, bool)> = self
            .hosts(&environments)
            .into_iter()
            .map(|(name, s)| (name, s.status == Status::Ok))
            .collect();
        let (attempts, passes) = thread::scope(|scope| {
            let passes = scope.spawn(|| {
                together(&orchestrators, |(name, answers)| {
                    answers.then(|| self.passes(name)).flatten()
                })
            });
            let attempts = together(&named, |(name, answers)| {
                answers.then(|| self.attempts(name)).flatten()
            });
            (attempts, passes.join().unwrap_or_default())
        });
        let mut missing = BTreeSet::new();
        let mut items = Vec::new();
        let mut unreadable = Vec::new();
        for ((name, _), answer) in named.iter().zip(attempts) {
            match answer.flatten() {
                Some((read, lines)) => {
                    items.extend(read);
                    if lines > 0 {
                        unreadable.push(Unreadable {
                            environment: (*name).into(),
                            lines,
                        });
                    }
                }
                None => drop(missing.insert((*name).to_string())),
            }
        }
        for ((name, _), lines) in orchestrators.iter().zip(passes) {
            match lines.flatten() {
                Some(lines) => items.extend(lines),
                None => drop(missing.insert((*name).to_string())),
            }
        }
        let recorded = lock(&self.store).events()?;
        items.extend(recorded.into_iter().map(|e| Line::Observed {
            environment: e.environment,
            at: e.at,
            event: e.fact,
        }));
        // By time, not by text: the sources do not write the same number of decimals.
        items.sort_by_cached_key(|line| {
            std::cmp::Reverse(line.at().parse::<jiff::Timestamp>().unwrap_or_default())
        });
        items.truncate(MAX_LINES);
        Ok(Journal {
            collected: Collected {
                items,
                missing: missing.into_iter().collect(),
            },
            unreadable,
        })
    }

    /// Record what changed of the orchestrators that answered.
    pub(crate) fn record_orchestrators(&self, all: &[Orchestrator]) -> Result<(), CommandError> {
        let at = now();
        let text = time(at).ok_or_else(CommandError::answer)?;
        let mut store = lock(&self.store);
        for one in all.iter().filter(|o| o.state != "unknown") {
            let after = SeenOrchestrator {
                running: one.state == "running",
                since: one.since.clone(),
                projects: one.projects.iter().cloned().collect(),
            };
            let name = one.environment.as_str();
            let kind = Kind::SeenOrchestrator;
            let before = store.state::<SeenOrchestrator>(name, kind)?;
            let before = before.map(|s| s.value);
            if before.as_ref() == Some(&after) {
                continue;
            }
            let events: Vec<Event> = observe_orchestrator(before.as_ref(), &after, name, &text);
            store.record(name, kind, &after, &events, at)?;
        }
        Ok(())
    }

    /// The tasks an orchestrator closed as done. `None`: it did not answer.
    fn ended_tasks(&self, name: &str) -> Option<Vec<EndedTask>> {
        let tracked = self.tracked().ok()?;
        let ended = self.events_of(name)?.into_iter().filter_map(|event| {
            if event.kind != ActivityKind::Done {
                return None;
            }
            let id = event.task?;
            let known = tracked
                .items
                .iter()
                .find(|t| t.orchestrator == name && t.task.id == id)
                .map(|t| &t.task);
            Some(EndedTask {
                orchestrator: name.into(),
                task: id,
                project: event.project.unwrap_or_default(),
                at: event.at,
                title: known.map(|t| t.title.clone()),
                merged: known
                    .and_then(|t| t.pull_request.as_ref())
                    .filter(|p| p.state == "merged")
                    .map(|p| p.number),
            })
        });
        Some(ended.collect())
    }

    /// What has ended, as the runners and the orchestrators say. A silent runner still gives the
    /// runs it said last.
    fn collect_ended(&self, environments: &[Snapshot]) -> Ended {
        let runners: Vec<(&str, bool)> = environments
            .iter()
            .filter(|s| s.has_role(Role::Runner))
            .filter_map(|s| Some((s.name.as_deref()?, s.status == Status::Ok)))
            .collect();
        let orchestrators: Vec<(&str, bool)> = self
            .hosts(environments)
            .into_iter()
            .map(|(name, s): (&str, &Snapshot)| (name, s.status == Status::Ok))
            .collect();
        let (runs, tasks) = thread::scope(|scope| {
            let runs = scope.spawn(|| {
                together(&runners, |(name, answers)| {
                    // One known to be silent is not waited for again.
                    if *answers {
                        return self.list_runs(name).ok();
                    }
                    reading::<Run>(&lock(&self.store), name, Kind::Runs, None, now()).ok()?
                })
            });
            let tasks = together(&orchestrators, |(name, answers)| {
                answers.then(|| self.ended_tasks(name)).flatten()
            });
            (runs.join().unwrap_or_default(), tasks)
        });
        let mut missing = BTreeSet::new();
        let mut ended_runs = Vec::new();
        for ((name, _), reading) in runners.iter().zip(runs) {
            let Some(reading) = reading.flatten() else {
                missing.insert((*name).to_string());
                continue;
            };
            if reading.observed_at.is_some() {
                missing.insert((*name).to_string());
            }
            ended_runs.extend(reading.items.into_iter().map(|run| EndedRun {
                environment: (*name).into(),
                id: run.id,
                project: run.project,
                label: run.task,
                state: run.state,
                finished_at: run.finished_at,
            }));
        }
        let mut ended_tasks = Vec::new();
        for ((name, _), found) in orchestrators.iter().zip(tasks) {
            match found.flatten() {
                Some(found) => ended_tasks.extend(found),
                None => drop(missing.insert((*name).to_string())),
            }
        }
        Ended {
            runs: ended_runs,
            tasks: ended_tasks,
            missing: missing.into_iter().collect(),
        }
    }

    /// The notifications about it, since each environment was first read. The read marks are
    /// always the current ones.
    pub(crate) fn notices(&self) -> Result<Collected<Notice>, CommandError> {
        let environments = self.environments()?;
        let ended = self.ended.get(|| Ok(self.collect_ended(&environments)))?;
        let store = lock(&self.store);
        let mut since = BTreeMap::new();
        for name in environments.iter().filter_map(|s| s.name.as_deref()) {
            if let Some(seen) = store.state::<Seen>(name, Kind::Seen)? {
                since.insert(name.to_string(), seen.value.since);
            }
        }
        let at = jiff::Timestamp::from_second(now()).map_err(|_| CommandError::answer())?;
        let mut items = notices(&ended.runs, &ended.tasks, &store.events()?, &since, at);
        set_notices_read(&mut items, &store)?;
        Ok(Collected {
            items,
            missing: ended.missing.clone(),
        })
    }
}
