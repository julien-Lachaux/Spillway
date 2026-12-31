//! The reading commands.

use std::collections::BTreeSet;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use spillway::client::Problem;
use spillway::environments::LOCAL;
use spillway::programs;
use spillway::transport::Program;
use spillway_common::environment::{History, Role};
use spillway_common::workspace::{ContainerUsage, LogEntry, Route, Workspace, Worktree};
use spillway_orchestrator::task::Task;
use spillway_routing::{plain, Lane, LoadError};
use spillway_ui_data::{
    attention_github, attention_with, projects, reading, set_read, Issue, Kind, Project, Range,
    Reading, Severity, Snapshot, Status, Tracked,
};

use crate::app::{lock, now, App};
use crate::snapshots::ask;
use crate::{settings, CommandError, Fleet};

/// Tasks of one orchestrator read one by one; beyond, it is named as not fully read.
const MAX_TASKS: usize = 500;
/// An answer of `event.list`, and how many are read.
const EVENT_PAGE: usize = 1000;
const MAX_EVENT_PAGES: usize = 20;

#[derive(Debug, Clone, Serialize)]
pub(crate) struct TrackedTask {
    pub orchestrator: String,
    pub task: Task,
}

/// What was gathered from several environments, and those that did not answer.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Collected<T> {
    pub items: Vec<T>,
    pub missing: Vec<String>,
}

pub(crate) type Tasks = Collected<TrackedTask>;

#[derive(Debug, Serialize)]
pub(crate) struct Orchestrator {
    pub environment: String,
    /// `running`, `stopped`, or `unknown` when it does not answer.
    pub state: String,
    pub since: Option<String>,
    version: Option<String>,
    pub projects: Vec<String>,
    /// Those of `projects` the operator stopped, alone.
    stopped: Vec<String>,
    /// This application started it: it stops it, and ends with it.
    own: bool,
}

/// What moves by itself on this workstation. `None`: it did not say.
#[derive(Debug, Serialize)]
pub(crate) struct LocalNow {
    workspaces: Option<Vec<Workspace>>,
    orchestrator: Option<Orchestrator>,
    tasks: Option<Vec<TrackedTask>>,
}

/// An entry of `event.list`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Activity {
    #[serde(rename = "type")]
    pub kind: ActivityKind,
    pub at: String,
    environment: String,
    pub project: Option<String>,
    pub task: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ActivityKind {
    #[serde(rename = "task.done")]
    Done,
    #[serde(rename = "task.failed")]
    Failed,
    #[serde(rename = "task.review_waiting")]
    Review,
    #[serde(rename = "environment.unreachable")]
    Unreachable,
}

/// An entry of `provider.list`.
#[derive(Debug, Serialize, Deserialize)]
struct Provider {
    provider: String,
    environment: String,
    configured: bool,
    /// `null`: not tested.
    responds: Option<bool>,
    /// What the operator wrote of it; absent from an older environment or orchestrator.
    #[serde(default)]
    quota: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

/// The matrix of `routing.toml` on this workstation, read only.
#[derive(Debug, Serialize)]
pub(crate) struct ModelMatrix {
    levels: Vec<MatrixLevel>,
    /// By level, then lane, each in the order of the pick: free first, then subscription.
    models: Vec<MatrixModel>,
    /// Every other project is private: only models with `private_code` get it.
    public_projects: Vec<String>,
    level_5_projects: Vec<String>,
    level_5_agents: Vec<String>,
    /// Why the file cannot be used. With no level and no problem, there is no file.
    problem: Option<String>,
}

#[derive(Debug, Serialize)]
struct MatrixLevel {
    number: u32,
    meaning: String,
}

#[derive(Debug, Serialize)]
struct MatrixModel {
    level: u32,
    lane: &'static str,
    id: String,
    provider: String,
    access: &'static str,
    validation: bool,
    private_code: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct Configuration {
    thresholds: spillway_ui_data::Thresholds,
    environment_thresholds: spillway_ui_data::Overrides,
    shortcuts_enabled: bool,
    shortcuts: std::collections::BTreeMap<String, String>,
    providers: Vec<Provider>,
    /// The environments an orchestrator asked and got no providers from: a silent one, or one
    /// whose `spillway-env` refuses its `providers.toml`.
    unanswered: Vec<String>,
    welcome: settings::Welcome,
    defaults: settings::Defaults,
    notifications: spillway_ui_data::Notifications,
    /// The operator key comes from `ssh-agent`: no passphrase is asked.
    ssh_agent: bool,
    /// The client's: every Spillway binary of a release shares it.
    version: &'static str,
}

/// An entry of `run.list`, which the contract crate does not type.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Run {
    pub id: String,
    pub project: String,
    /// `null`: the queue did not record it.
    commit: Option<String>,
    pub task: String,
    pub state: String,
    exit_code: Option<i64>,
    started_at: Option<String>,
    pub finished_at: Option<String>,
    source: String,
}

/// The list under `key` of an orchestrator's answer.
pub(crate) fn list(mut data: Value, key: &str) -> Option<Vec<Value>> {
    match data.get_mut(key).map(Value::take) {
        Some(Value::Array(list)) => Some(list),
        _ => None,
    }
}

/// The summaries to read, in the order listed (the oldest first): past the bound, the finished
/// tasks are left out before the others, and the old ones before the new.
fn within_bound(listed: &[Value]) -> Vec<&Value> {
    let done = |summary: &Value| summary.get("state").and_then(Value::as_str) == Some("done");
    let mut chosen: Vec<usize> = (0..listed.len()).rev().collect();
    chosen.sort_by_key(|i| done(&listed[*i]));
    chosen.truncate(MAX_TASKS);
    chosen.sort_unstable();
    chosen.into_iter().map(|i| &listed[i]).collect()
}

pub(crate) fn argument(name: &str, value: impl Into<Value>) -> Map<String, Value> {
    Map::from_iter([(name.to_string(), value.into())])
}

impl<F: Fleet> App<F> {
    /// The named environments that host an orchestrator, as last known. The workstation runs its
    /// own whatever its roles say, as the command line has it: it only needs the program.
    pub(crate) fn hosts<'a>(&self, all: &'a [Snapshot]) -> Vec<(&'a str, &'a Snapshot)> {
        all.iter()
            .filter_map(|s| Some((s.name.as_deref()?, s)))
            .filter(|(name, s)| {
                s.has_role(Role::Orchestrator)
                    || (*name == LOCAL && s.status == Status::Ok && self.has_orchestrator())
            })
            .collect()
    }

    /// Whether the program is on this workstation, at any version.
    pub(crate) fn has_orchestrator(&self) -> bool {
        let program = Program::Orchestrator;
        !matches!(self.fleet.version(LOCAL, program),
            Err(Problem::Unreachable(silence)) if programs::is_missing(&silence.why, program.name()))
    }

    pub(crate) fn list_environments(&self) -> Result<Vec<Snapshot>, CommandError> {
        Ok(self.environments()?.to_vec())
    }

    pub(crate) fn projects(&self) -> Result<Vec<Project>, CommandError> {
        Ok(projects(&self.environments()?))
    }

    pub(crate) fn attention(&self) -> Result<Vec<Issue>, CommandError> {
        let environments = self.environments()?;
        let tasks = self.tracked()?;
        let judged = tasks
            .items
            .iter()
            .map(|t| {
                let value = serde_json::to_value(t).map_err(|_| CommandError::answer())?;
                serde_json::from_value(value).map_err(|_| CommandError::answer())
            })
            .collect::<Result<Vec<Tracked>, _>>()?;
        let kept = settings::load(&self.config)?;
        let at = jiff::Timestamp::from_second(now()).map_err(|_| CommandError::answer())?;

        let to_fix = self.rules_to_fix()?;

        let mut store = lock(&self.store);
        let mut onsets = store.onsets()?;
        let before = onsets.clone();
        // An orchestrator that did not answer keeps what it had raised, like a silent
        // environment: it is not a new notification when it comes back.
        let held: Vec<_> = onsets
            .iter()
            .filter(|(key, _)| {
                tasks.missing.iter().any(|m| {
                    key.strip_prefix(m.as_str())
                        .is_some_and(|rest| rest.starts_with("/task-"))
                })
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut issues = attention_with(
            &environments,
            &judged,
            kept.thresholds,
            &kept.environment_thresholds,
            &mut onsets,
            &at.to_string(),
        );
        onsets.extend(held);
        issues.extend(attention_github(
            &to_fix,
            &before,
            &mut onsets,
            &at.to_string(),
        ));
        issues.sort_by_key(|issue| issue.severity != Severity::Danger);
        store.save_onsets(&onsets)?;
        set_read(&mut issues, &store)?;
        Ok(issues)
    }

    pub(crate) fn tracked(&self) -> Result<std::sync::Arc<Tasks>, CommandError> {
        let environments = self.environments()?;
        self.tasks.get(|| {
            let mut all = Tasks {
                items: Vec::new(),
                missing: Vec::new(),
            };
            for (name, snapshot) in self.hosts(&environments) {
                match (snapshot.status == Status::Ok)
                    .then(|| self.tasks_of(name))
                    .flatten()
                {
                    Some((tasks, complete)) => {
                        all.items.extend(tasks);
                        if !complete {
                            all.missing.push(name.into());
                        }
                    }
                    None => all.missing.push(name.into()),
                }
            }
            Ok(all)
        })
    }

    /// One `task.list` with the whole tasks. An entry that is only a summary (an orchestrator
    /// without `full`) is read with `task.show`. `None`: the orchestrator did not answer. A task
    /// that cannot be read is left out, and the list is said to be incomplete.
    pub(crate) fn tasks_of(&self, name: &str) -> Option<(Vec<TrackedTask>, bool)> {
        self.fleet.version(name, Program::Orchestrator).ok()?;
        let ask = |command: &str, args| self.fleet.call(name, Program::Orchestrator, command, args);
        // An older orchestrator refuses the argument.
        let full = Map::from_iter([("full".to_string(), Value::Bool(true))]);
        let answer = match ask("task.list", full) {
            Err(Problem::Refused(_)) => ask("task.list", Map::new()),
            answer => answer,
        };
        let listed = list(answer.ok()?, "tasks")?;
        let mut complete = listed.len() <= MAX_TASKS;
        let mut tasks = Vec::new();
        for summary in within_bound(&listed) {
            let mut task = serde_json::from_value(summary.clone()).ok();
            if task.is_none() {
                if let Some(id) = summary.get("id").and_then(Value::as_str) {
                    task = match ask("task.show", argument("task", id)) {
                        Ok(mut shown) => shown
                            .get_mut("task")
                            .and_then(|t| serde_json::from_value(t.take()).ok()),
                        Err(Problem::Refused(_)) => None,
                        // It stopped answering: asking for the rest would only wait.
                        Err(_) => return None,
                    };
                }
            }
            match task {
                Some(task) => tasks.push(TrackedTask {
                    orchestrator: name.into(),
                    task,
                }),
                None => complete = false,
            }
        }
        Some((tasks, complete))
    }

    pub(crate) fn tasks(&self) -> Result<Tasks, CommandError> {
        Ok(self.tracked()?.as_ref().clone())
    }

    pub(crate) fn orchestrators(&self) -> Result<Vec<Orchestrator>, CommandError> {
        let environments = self.environments()?;
        let all: Vec<Orchestrator> = self
            .hosts(&environments)
            .into_iter()
            .map(|(name, snapshot)| self.orchestrator_of(name, snapshot.status == Status::Ok))
            .collect();
        self.record_orchestrators(&all)?;
        Ok(all)
    }

    /// The process of one environment; one that does not answer (`answers`) is not asked.
    fn orchestrator_of(&self, name: &str, answers: bool) -> Orchestrator {
        let answer = answers
            .then(|| {
                let version = self.fleet.version(name, Program::Orchestrator).ok()?;
                let status = self
                    .fleet
                    .call(name, Program::Orchestrator, "status", Map::new())
                    .ok()?;
                Some((version.version, status))
            })
            .flatten();
        let mut found = Orchestrator {
            environment: name.into(),
            state: "unknown".into(),
            since: None,
            version: None,
            projects: Vec::new(),
            stopped: Vec::new(),
            own: name == LOCAL && self.serves(),
        };
        if let Some((version, status)) = answer {
            let text = |key: &str| status.get(key).and_then(Value::as_str).map(String::from);
            found.version = Some(version);
            found.since = text("since");
            if let Some(state @ ("running" | "stopped")) = text("state").as_deref() {
                found.state = state.into();
            }
            for project in list(status.clone(), "projects").unwrap_or_default() {
                let Some(name) = project.get("project").and_then(Value::as_str) else {
                    continue;
                };
                found.projects.push(name.into());
                if project.get("stopped_at").is_some_and(Value::is_string) {
                    found.stopped.push(name.into());
                }
            }
        }
        found
    }

    /// What moves by itself on this workstation, read alone: no connection is opened. `None` when
    /// it did not answer the last collection, or before the first one: the next one says why.
    /// What differs from that collection makes it old.
    pub(crate) fn local_now(&self) -> Result<Option<LocalNow>, CommandError> {
        let environments = self.snapshots.last();
        let Some(before) = environments
            .iter()
            .flat_map(|all| all.iter())
            .find(|s| s.name.as_deref() == Some(LOCAL) && s.status == Status::Ok)
        else {
            return Ok(None);
        };
        let workspaces: Option<Vec<Workspace>> = ask(
            &self.fleet,
            LOCAL,
            "workspace.list",
            Map::new(),
            Some("workspaces"),
        )
        .ok();
        let hosted = before.has_role(Role::Orchestrator) || self.has_orchestrator();
        let orchestrator = hosted.then(|| self.orchestrator_of(LOCAL, true));
        let tasks = hosted
            .then(|| self.tasks_of(LOCAL))
            .flatten()
            .map(|(tasks, _)| tasks);

        let states = |tasks: &[TrackedTask]| -> Vec<_> {
            let local = tasks.iter().filter(|t| t.orchestrator == LOCAL);
            local
                .map(|t| (t.task.id.clone(), t.task.state, t.task.waiting_reason))
                .collect()
        };
        // Not the warnings nor the containers: they may differ at each reading.
        let starts = |all: &[Workspace]| -> Vec<_> {
            let one = |w: &Workspace| (w.slug.clone(), w.state, w.step);
            all.iter().map(one).collect()
        };
        let known = self.tasks.last();
        let moved = matches!((&workspaces, &before.workspaces), (Some(now), Some(then))
                if starts(now) != starts(then))
            || matches!((&tasks, &known), (Some(now), Some(then))
                if states(now) != states(&then.items));
        if moved {
            self.changed();
        }
        Ok(Some(LocalNow {
            workspaces,
            orchestrator,
            tasks,
        }))
    }

    /// Every event of an orchestrator. It gives the oldest first, a bounded number at a time.
    pub(crate) fn events_of(&self, name: &str) -> Option<Vec<Activity>> {
        self.fleet.version(name, Program::Orchestrator).ok()?;
        let mut all = Vec::new();
        let mut after = 0;
        for _ in 0..MAX_EVENT_PAGES {
            let args = argument("after", after);
            let data = self
                .fleet
                .call(name, Program::Orchestrator, "event.list", args)
                .ok()?;
            let page = list(data, "events")?;
            let full = page.len() >= EVENT_PAGE;
            let last = page.last().and_then(|e| e.get("seq")?.as_u64());
            // A kind added by a newer orchestrator is left out.
            all.extend(
                page.into_iter()
                    .filter_map(|e| serde_json::from_value::<Activity>(e).ok()),
            );
            match last {
                Some(last) if full && last > after => after = last,
                _ => break,
            }
        }
        Some(all)
    }

    pub(crate) fn activity(&self) -> Result<Collected<Activity>, CommandError> {
        let environments = self.environments()?;
        let mut all = Collected {
            items: Vec::new(),
            missing: Vec::new(),
        };
        for (name, snapshot) in self.hosts(&environments) {
            let events = (snapshot.status == Status::Ok)
                .then(|| self.events_of(name))
                .flatten();
            match events {
                Some(events) => all.items.extend(events),
                None => all.missing.push(name.into()),
            }
        }
        all.items.sort_by(|a, b| b.at.cmp(&a.at));
        Ok(all)
    }

    /// The `routing.toml` of this workstation, read at each call. The orchestrators apply their
    /// copy of it.
    pub(crate) fn load_matrix(&self) -> Result<spillway_routing::Matrix, CommandError> {
        spillway_routing::load(&self.config.join("routing.toml")).map_err(|_| {
            CommandError::new(
                "matrix_unavailable",
                "no usable matrix on this workstation: run 'spillway routing check'",
            )
        })
    }

    pub(crate) fn configuration(&self) -> Result<Configuration, CommandError> {
        self.configured(None)
    }

    /// The configuration, after the providers' own test commands ran: all of them, or the one
    /// of `provider`.
    pub(crate) fn provider_test(
        &self,
        provider: Option<&str>,
    ) -> Result<Configuration, CommandError> {
        self.configured(Some(provider))
    }

    pub(crate) fn model_matrix(&self) -> Result<ModelMatrix, CommandError> {
        let mut answer = ModelMatrix {
            levels: Vec::new(),
            models: Vec::new(),
            public_projects: Vec::new(),
            level_5_projects: Vec::new(),
            level_5_agents: Vec::new(),
            problem: None,
        };
        let path = self.config.join("routing.toml");
        if !path.exists() {
            return Ok(answer);
        }
        let matrix = match spillway_routing::load(&path) {
            Ok(matrix) => matrix,
            Err(LoadError::Unusable(why) | LoadError::Io(why)) => {
                answer.problem = Some(plain(&why));
                return Ok(answer);
            }
            Err(LoadError::Invalid(_)) => {
                answer.problem = Some("the file is refused: see 'spillway routing check'".into());
                return Ok(answer);
            }
        };
        for level in &matrix.levels {
            answer.levels.push(MatrixLevel {
                number: level.number,
                meaning: plain(&level.meaning),
            });
            for lane in [Lane::Agent, Lane::Single] {
                let models = matrix.models_at(level.number, lane);
                answer
                    .models
                    .extend(models.into_iter().map(|m| MatrixModel {
                        level: m.level,
                        lane: lane.word(),
                        id: m.id.clone(),
                        provider: m.provider.clone(),
                        access: m.access.word(),
                        validation: m.validation,
                        private_code: m.private_code,
                    }));
            }
        }
        let owned = |names: Vec<&str>| names.into_iter().map(String::from).collect();
        answer.public_projects = owned(matrix.public_projects());
        answer.level_5_projects = owned(matrix.level_5_projects());
        answer.level_5_agents = owned(matrix.level_5_agents());
        Ok(answer)
    }

    fn configured(&self, test: Option<Option<&str>>) -> Result<Configuration, CommandError> {
        let settings = settings::load(&self.config)?;
        let environments = self.environments()?;
        let mut unanswered = BTreeSet::new();
        let providers: Vec<Provider> = self
            .hosts(&environments)
            .into_iter()
            .filter(|(_, s)| s.status == Status::Ok)
            .filter_map(|(name, _)| {
                self.fleet.version(name, Program::Orchestrator).ok()?;
                let mut args = Map::new();
                if let Some(only) = test {
                    args.insert("test".into(), Value::Bool(true));
                    if let Some(only) = only {
                        args.insert("provider".into(), only.into());
                    }
                }
                let data = self
                    .fleet
                    .call(name, Program::Orchestrator, "provider.list", args)
                    .ok()?;
                let missing = list(data.clone(), "unreachable").unwrap_or_default();
                unanswered.extend(missing.iter().filter_map(Value::as_str).map(plain));
                list(data, "providers")
            })
            .flatten()
            .filter_map(|p| serde_json::from_value(p).ok())
            .map(|mut p: Provider| {
                p.quota = p.quota.map(|q| plain(&q));
                p.note = p.note.map(|n| plain(&n));
                p
            })
            .collect();
        Ok(Configuration {
            thresholds: settings.thresholds,
            environment_thresholds: settings.environment_thresholds,
            shortcuts_enabled: settings.shortcuts_enabled,
            shortcuts: settings.shortcuts,
            providers,
            unanswered: unanswered.into_iter().collect(),
            welcome: settings.welcome,
            defaults: settings.defaults,
            notifications: settings.notifications,
            ssh_agent: settings.approvals.ssh_agent,
            version: env!("CARGO_PKG_VERSION"),
        })
    }

    pub(crate) fn history(
        &self,
        environment: &str,
        from: &str,
        to: &str,
        step: u64,
    ) -> Result<History, CommandError> {
        let second = |text: &str| {
            text.parse::<jiff::Timestamp>()
                .map(|t| t.as_second())
                .map_err(|_| CommandError::new("invalid_request", "unreadable time"))
        };
        let period = Range {
            from: second(from)?,
            to: second(to)?,
        };
        let missing = lock(&self.curves).missing(environment, period, step)?;
        if !missing.is_empty() {
            self.usable(environment)?;
        }
        for range in missing {
            let time = |s| crate::snapshots::time(s).ok_or_else(CommandError::answer);
            let args = Map::from_iter([
                ("from".to_string(), json!(time(range.from)?)),
                ("to".to_string(), json!(time(range.to)?)),
                ("step".to_string(), json!(step)),
            ]);
            let answer: History = ask(&self.fleet, environment, "environment.history", args, None)?;
            lock(&self.curves).insert(environment, range, step, &answer, now())?;
        }
        let points = lock(&self.curves).points(environment, period, step)?;
        Ok(History {
            from: from.into(),
            to: to.into(),
            step,
            points,
        })
    }

    /// The current list, else the one read last when the environment does not answer. A refusal
    /// of an environment that answers is an error, not an old reading.
    fn remembered<T: Serialize + DeserializeOwned>(
        &self,
        environment: &str,
        kind: Kind,
        command: &str,
        key: &str,
    ) -> Result<Reading<T>, CommandError> {
        let answer = self.usable(environment).and_then(|()| {
            ask::<Vec<T>>(&self.fleet, environment, command, Map::new(), Some(key))
                .map_err(CommandError::from)
        });
        let (answer, why) = match answer {
            Ok(items) => (Some(items), None),
            Err(e)
                if ["unreachable", "not_installed", "incompatible_contract"]
                    .contains(&e.code.as_str()) =>
            {
                (None, Some(e))
            }
            Err(refused) => return Err(refused),
        };
        reading(&lock(&self.store), environment, kind, answer, now())?
            .ok_or_else(|| why.unwrap_or_else(CommandError::answer))
    }

    pub(crate) fn list_runs(&self, environment: &str) -> Result<Reading<Run>, CommandError> {
        self.remembered(environment, Kind::Runs, "run.list", "runs")
    }

    pub(crate) fn list_worktrees(
        &self,
        environment: &str,
    ) -> Result<Reading<Worktree>, CommandError> {
        self.remembered(environment, Kind::Worktrees, "worktree.list", "worktrees")
    }

    /// A list of one environment that answers now.
    fn current<T: DeserializeOwned>(
        &self,
        environment: &str,
        command: &str,
        args: Map<String, Value>,
        key: &str,
    ) -> Result<Vec<T>, CommandError> {
        self.usable(environment)?;
        let list: Result<Vec<T>, Problem> = ask(&self.fleet, environment, command, args, Some(key));
        Ok(list?)
    }

    pub(crate) fn list_routes(&self, environment: &str) -> Result<Vec<Route>, CommandError> {
        self.current(environment, "route.list", Map::new(), "routes")
    }

    pub(crate) fn containers(
        &self,
        environment: &str,
        slug: &str,
    ) -> Result<Vec<ContainerUsage>, CommandError> {
        let args = argument("slug", slug);
        self.current(environment, "workspace.stats", args, "containers")
    }

    pub(crate) fn logs(
        &self,
        environment: &str,
        slug: &str,
    ) -> Result<Vec<LogEntry>, CommandError> {
        let args = argument("slug", slug);
        self.current(environment, "workspace.logs", args, "lines")
    }
}
