//! The `rpc` commands. Reads answer from the state files; mutations are for `serve`, the only
//! writer. Every value of a request is untrusted and checked here.

use std::path::Path;

use serde::Serialize;
use serde_json::{json, Map, Value};
use spillway_common::contract::is_dns_label;
use spillway_common::envelope::{CONTRACT_MAX, CONTRACT_MIN};
use spillway_common::request::{Actor, Request};
use spillway_log::fields;
use spillway_routing::{is_project_id, Matrix};

use crate::approval::Asked;
use crate::configuration;
use crate::environments::Environments;
use crate::error::Failure;
use crate::events;
use crate::journal;
use crate::moving;
use crate::publication;
use crate::rules;
use crate::scheduler::{self, note};
use crate::store::{Project, Store};
use crate::task::{Card, Change, Progress, State, Task, WaitingReason, FORMAT};

const READS: [&str; 9] = [
    "rule.list",
    "rule.runs",
    "provider.list",
    "event.list",
    "version",
    "status",
    "task.list",
    "task.show",
    "task.log",
];
const MUTATIONS: [&str; 17] = [
    "configuration.import",
    "rule.enable",
    "project.stop",
    "project.start",
    "project.export",
    "project.import",
    "project.release",
    "project.assign",
    "task.create",
    "task.approve",
    "task.lower-level",
    "task.stop",
    "task.retry",
    "task.review",
    "task.publication",
    "task.pull-request",
    "task.link",
];

const MAX_TITLE_CHARS: usize = 200;
const MAX_INSTRUCTIONS_BYTES: usize = 48 * 1024;
const MAX_ENVIRONMENTS: usize = 32;
const AUTOMATIC: &str = "automatic";
const MAX_LISTED_LOG: usize = 50;

/// Whether `serve` has to run this command. Refuses the commands that do not exist.
pub fn is_mutation(command: &str) -> Result<bool, Failure> {
    if MUTATIONS.contains(&command) {
        Ok(true)
    } else if READS.contains(&command) {
        Ok(false)
    } else {
        let name: String = command.chars().take(64).collect();
        Err(Failure::new(
            "unknown_command",
            format!("{name:?} is not a command of this version"),
        ))
    }
}

/// What `spillway-orchestrator version` answers. These four fields are frozen for ever, and the
/// struct keeps their order in the line.
#[derive(Serialize)]
pub struct Version {
    name: &'static str,
    version: &'static str,
    contract_min: i64,
    contract_max: i64,
}

pub fn version() -> Version {
    Version {
        name: "spillway-orchestrator",
        version: spillway_common::version(),
        contract_min: CONTRACT_MIN,
        contract_max: CONTRACT_MAX,
    }
}

pub(crate) fn optional<'a>(
    args: &'a Map<String, Value>,
    name: &str,
) -> Result<Option<&'a str>, Failure> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(Failure::invalid(format!("`{name}` must be a string"))),
    }
}

pub(crate) fn required<'a>(args: &'a Map<String, Value>, name: &str) -> Result<&'a str, Failure> {
    optional(args, name)?.ok_or_else(|| Failure::invalid(format!("`{name}` is required")))
}

pub(crate) fn flag(args: &Map<String, Value>, name: &str) -> Result<bool, Failure> {
    args.get(name)
        .and_then(Value::as_bool)
        .ok_or_else(|| Failure::invalid(format!("`{name}` must be true or false")))
}

/// One line of text that can be shown as it is.
fn line(value: &str, name: &str) -> Result<String, Failure> {
    let chars = value.chars().count();
    if value.trim().is_empty()
        || chars > MAX_TITLE_CHARS
        || value.chars().any(fields::is_unsafe_char)
    {
        return Err(Failure::invalid(format!(
            "`{name}` must be one line of 1 to {MAX_TITLE_CHARS} characters, without control characters"
        )));
    }
    Ok(value.into())
}

fn summary(t: &Task) -> Value {
    json!({
        "id": t.id, "title": t.title, "project": t.project, "type": t.kind, "level": t.level,
        "agent": t.agent, "state": t.state, "waiting_reason": t.waiting_reason,
        "error": t.error, "environment": t.environment, "created_at": t.created_at,
        "started_at": t.started_at,
    })
}

/// A task as `task.show` gives it, its log cut to the last entries.
fn whole(task: &Task) -> Value {
    let mut task = task.clone();
    let excess = task.log.len().saturating_sub(MAX_LISTED_LOG);
    task.log.drain(..excess);
    json!(task)
}

pub fn read(
    store: &Store,
    environments: &dyn Environments,
    request: &Request,
) -> Result<Value, Failure> {
    let args = &request.args;
    match request.command.as_str() {
        "version" => {
            request.allow_args(&[])?;
            Ok(json!(version()))
        }
        "status" => {
            request.allow_args(&[])?;
            status(store, environments)
        }
        "task.list" => {
            request.allow_args(&["project", "state", "full"])?;
            let full = match args.get("full") {
                None | Some(Value::Null) => false,
                Some(value) => value
                    .as_bool()
                    .ok_or_else(|| Failure::invalid("`full` must be true or false"))?,
            };
            let project = optional(args, "project")?;
            let state = optional(args, "state")?
                .map(|word| {
                    State::ALL
                        .into_iter()
                        .find(|s| s.word() == word)
                        .ok_or_else(|| Failure::invalid("`state` is not a state of a task"))
                })
                .transpose()?;
            let tasks: Vec<_> = store
                .tasks_and_failure()?
                .0
                .iter()
                .filter(|t| project.is_none_or(|p| t.project == p))
                .filter(|t| state.is_none_or(|s| t.state == s))
                .map(|t| if full { whole(t) } else { summary(t) })
                .collect();
            Ok(json!({ "tasks": tasks }))
        }
        "task.show" => {
            request.allow_args(&["task"])?;
            Ok(json!({ "task": store.task(required(args, "task")?)? }))
        }
        "task.log" => {
            request.allow_args(&["task"])?;
            let task = store.task(required(args, "task")?)?;
            Ok(json!({ "task": task.id, "entries": task.log }))
        }
        "event.list" => {
            request.allow_args(&["after"])?;
            let after = match args.get("after") {
                None | Some(Value::Null) => 0,
                Some(value) => value
                    .as_u64()
                    .ok_or_else(|| Failure::invalid("`after` must be a whole number"))?,
            };
            let events = events::list(&store.root, after)
                .map_err(|e| Failure::runtime(format!("cannot read the events: {e}")))?;
            Ok(json!({ "events": events }))
        }
        "rule.list" => {
            request.allow_args(&["project"])?;
            let project = optional(args, "project")?;
            let projects = store.projects()?;
            if project.is_some_and(|p| !projects.contains_key(p)) {
                return Err(moving::not_assigned());
            }
            rules::list(store, &projects, project, jiff::Timestamp::now())
        }
        "rule.runs" => {
            request.allow_args(&["project", "rule"])?;
            let projects = store.projects()?;
            let Some(project) = optional(args, "project")? else {
                if optional(args, "rule")?.is_some() {
                    return Err(Failure::invalid("`rule` goes with `project`"));
                }
                return rules::all_runs(store, projects.keys());
            };
            if !projects.contains_key(project) {
                return Err(moving::not_assigned());
            }
            rules::runs(store, project, required(args, "rule")?)
        }
        "provider.list" => {
            request.allow_args(&["test", "provider"])?;
            let test = match args.get("test") {
                None | Some(Value::Null) => false,
                Some(value) => value
                    .as_bool()
                    .ok_or_else(|| Failure::invalid("`test` must be true or false"))?,
            };
            let only = match args.get("provider") {
                None | Some(Value::Null) => None,
                Some(value) => Some(
                    value
                        .as_str()
                        .ok_or_else(|| Failure::invalid("`provider` must be a name"))?,
                ),
            };
            providers(store, environments, test, only)
        }
        _ => Err(Failure::new("internal", "this command is not a read")),
    }
}

/// What each development environment of the managed projects says about its providers. They are
/// asked at the same time: the client waits for the whole answer as long as this for each of them.
fn providers(
    store: &Store,
    environments: &dyn Environments,
    test: bool,
    only: Option<&str>,
) -> Result<Value, Failure> {
    let mut names: Vec<String> = store
        .projects()?
        .into_values()
        .flat_map(|p| p.environments)
        .collect();
    names.sort();
    names.dedup();
    let answers: Vec<_> = std::thread::scope(|scope| {
        let calls: Vec<_> = names
            .iter()
            .map(|name| scope.spawn(|| providers_of(environments, name, test, only)))
            .collect();
        calls.into_iter().map(|call| call.join().ok()).collect()
    });
    let (mut providers, mut unreachable) = (Vec::new(), Vec::new());
    for (name, answer) in names.into_iter().zip(answers) {
        match answer.flatten() {
            Some(found) => providers.extend(found),
            None => unreachable.push(name),
        }
    }
    Ok(json!({ "providers": providers, "unreachable": unreachable }))
}

/// `None`: it does not answer. One that is not for development has none.
fn providers_of(
    environments: &dyn Environments,
    name: &str,
    test: bool,
    only: Option<&str>,
) -> Option<Vec<Value>> {
    let info = environments
        .call(name, "environment.info", json!({}))
        .ok()?;
    let dev = info["roles"]
        .as_array()
        .is_none_or(|r| r.iter().any(|r| r == "dev"));
    if !dev {
        return Some(Vec::new());
    }
    let mut args = json!({"test": test});
    // Only when asked: an older environment refuses the argument.
    if let Some(only) = only {
        args["provider"] = only.into();
    }
    let answer = environments.call(name, "provider.check", args).ok()?;
    let entry = |p: &Value| {
        let mut entry = json!({
            "environment": name, "provider": p["provider"],
            "configured": p["configured"], "responds": p["responds"],
        });
        for key in ["quota", "note"] {
            if p[key].is_string() {
                entry[key] = p[key].clone();
            }
        }
        entry
    };
    let listed = answer["providers"].as_array().into_iter().flatten();
    Some(listed.map(entry).collect())
}

/// Said where this machine also runs agents: they can read what the orchestrator holds.
pub const SHARED_WARNING: &str = "this environment has both the roles orchestrator and dev: its \
    agents can read the orchestrator's SSH key, state, matrix and journal";

/// The warning, if `spillway-env` on this machine names both roles.
pub fn shared_environment(environments: &dyn Environments) -> Option<&'static str> {
    let info = environments
        .call("local", "environment.info", json!({}))
        .ok()?;
    let roles = info.get("roles")?.as_array()?;
    let has = |name: &str| roles.iter().any(|r| r == name);
    (has("orchestrator") && has("dev")).then_some(SHARED_WARNING)
}

fn status(store: &Store, environments: &dyn Environments) -> Result<Value, Failure> {
    let since = store.running_since()?;
    let projects: Vec<_> = store
        .projects()?
        .into_iter()
        .map(|(name, p)| {
            json!({"project": name, "environments": p.environments, "assigned_at": p.assigned_at,
                   "stopped_at": p.stopped_at})
        })
        .collect();
    let (tasks, _) = store.tasks_and_failure()?;
    let counts: Map<String, Value> = State::ALL
        .into_iter()
        .map(|state| {
            let count = tasks.iter().filter(|t| t.state == state).count();
            (state.word().to_string(), json!(count))
        })
        .collect();
    Ok(json!({
        "state": if since.is_some() { "running" } else { "stopped" },
        "since": since,
        "projects": projects,
        "tasks": counts,
        "warnings": shared_environment(environments).into_iter().collect::<Vec<_>>(),
    }))
}

/// What a mutation takes from the machine.
pub struct Context<'a> {
    pub now: &'a str,
    /// The same instant.
    pub time: jiff::Timestamp,
    pub new_id: &'a dyn Fn() -> Result<String, String>,
    /// The operator's matrix, as it is now.
    pub matrix: &'a dyn Fn() -> Result<Matrix, Failure>,
    pub environments: &'a dyn Environments,
    /// The attempt journal of this machine.
    pub journal: &'a Path,
}

/// Run a mutation. Only `serve` calls this: there is one writer.
pub fn mutate(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    match request.command.as_str() {
        "project.assign" => assign(store, cx, request),
        "configuration.import" => {
            let folder = spillway::environments::folder()
                .map_err(|why| Failure::new("not_configured", why))?;
            configuration::import(store, &folder, cx.environments, request)
        }
        "rule.enable" => enable(store, cx, request),
        "task.create" => create(store, cx, request),
        "task.approve" => approve(store, cx, request),
        "task.lower-level" => lower_level(store, cx, request),
        "task.stop" => stop(store, cx, request),
        "task.retry" => retry(store, cx, request),
        "project.stop" => moving::stop(store, cx, request),
        "project.start" => moving::start(store, request),
        "project.export" => moving::export(store, cx, request),
        "project.import" => moving::import(store, request),
        "project.release" => moving::release(store, request),
        "task.review" => publication::review_again(store, cx, request),
        "task.publication" => publication::publication(store, cx.now, request),
        "task.pull-request" => publication::pull_request(store, cx.now, request),
        "task.link" => publication::link(store, cx.now, request),
        _ => Err(Failure::new("internal", "this command is not a mutation")),
    }
}

fn assign(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    request.allow_args(&[
        "project",
        "environments",
        "max_attempts",
        "session_timeout_seconds",
    ])?;
    if request.actor != Actor::Operator {
        return Err(Failure::new(
            "not_permitted",
            "project.assign is for the operator",
        ));
    }
    let project = required(&request.args, "project")?;
    if !is_project_id(project) {
        return Err(Failure::invalid("`project` is not a project identifier"));
    }
    let wrong = || {
        Failure::invalid(format!(
            "`environments` must be 1 to {MAX_ENVIRONMENTS} different environment names"
        ))
    };
    let mut environments: Vec<String> = Vec::new();
    for value in request
        .args
        .get("environments")
        .and_then(Value::as_array)
        .ok_or_else(wrong)?
    {
        let name = value
            .as_str()
            .filter(|n| is_dns_label(n) && *n != AUTOMATIC)
            .ok_or_else(wrong)?;
        if environments.iter().any(|e| e == name) {
            return Err(wrong());
        }
        environments.push(name.into());
    }
    if environments.is_empty() || environments.len() > MAX_ENVIRONMENTS {
        return Err(wrong());
    }
    let bounded = |name: &str, low: u64, high: u64| match request.args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .filter(|n| (low..=high).contains(n))
            .map(Some)
            .ok_or_else(|| Failure::invalid(format!("`{name}` must be from {low} to {high}"))),
    };
    let max_attempts = bounded("max_attempts", 1, 100)?.and_then(|n| u32::try_from(n).ok());
    let session_timeout_seconds = bounded("session_timeout_seconds", 60, 86_400)?;
    let mut projects = store.projects()?;
    // Assigning an exported project again takes it back.
    if projects.get(project).is_some_and(|p| !p.exported) {
        return Err(Failure::new(
            "project_already_assigned",
            "this orchestrator already manages the project",
        ));
    }
    // A project taken back returns to the environments it had.
    if !projects.contains_key(project) {
        if let Some(name) = environments.iter().find(|n| !cx.environments.knows(n)) {
            return Err(Failure::new(
                "not_configured",
                format!("this orchestrator does not know the environment {name}"),
            ));
        }
    }
    // Taken back, it is what it was: the rules the operator enabled still count.
    let before = projects.get(project).cloned();
    let taken_back = before.as_ref();
    let assigned = Project {
        environments,
        assigned_at: taken_back.map_or_else(|| cx.now.into(), |p| p.assigned_at.clone()),
        // The client that gives it back does not know them when the export itself failed.
        max_attempts: max_attempts.or(taken_back.and_then(|p| p.max_attempts)),
        session_timeout_seconds: session_timeout_seconds
            .or(taken_back.and_then(|p| p.session_timeout_seconds)),
        exported: false,
        // A move that failed does not start a stopped project.
        stopped_at: taken_back.and_then(|p| p.stopped_at.clone()),
    };
    projects.insert(project.into(), assigned.clone());
    store.save_projects(&projects)?;
    Ok(
        json!({"project": project, "environments": assigned.environments,
              "assigned_at": assigned.assigned_at}),
    )
}

fn enable(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    request.allow_args(&["project", "rule", "environment", "enabled"])?;
    if request.actor != Actor::Operator {
        return Err(Failure::new(
            "not_permitted",
            "rule.enable is for the operator",
        ));
    }
    let args = &request.args;
    let project = required(args, "project")?;
    if store.projects()?.get(project).is_none_or(|p| p.exported) {
        return Err(moving::not_assigned());
    }
    let enabled = flag(args, "enabled")?;
    let (rule, environment) = (required(args, "rule")?, required(args, "environment")?);
    rules::enable(store, project, rule, environment, enabled, cx.time)
}

pub(crate) fn card(value: Option<&Value>) -> Result<Option<Card>, Failure> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let fields = value
        .as_object()
        .filter(|o| o.len() == 3)
        .ok_or_else(|| Failure::invalid("`card` must have `id`, `title` and `list`"))?;
    let text = |name: &str| line(required(fields, name)?, name);
    Ok(Some(Card {
        id: text("id")?,
        title: text("title")?,
        list: text("list")?,
    }))
}

fn create(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    request.allow_args(&[
        "project",
        "title",
        "type",
        "instructions",
        "level",
        "agent",
        "language",
        "environment",
        "card",
    ])?;
    let args = &request.args;
    let project = required(args, "project")?;
    let title = line(required(args, "title")?, "title")?;
    let kind = required(args, "type")?;
    fields::one_of("`type`", kind, &fields::TYPES).map_err(Failure::invalid)?;
    let instructions = required(args, "instructions")?;
    if instructions.trim().is_empty() || instructions.len() > MAX_INSTRUCTIONS_BYTES {
        return Err(Failure::invalid(format!(
            "`instructions` must be 1 to {MAX_INSTRUCTIONS_BYTES} bytes"
        )));
    }
    let agent = required(args, "agent")?;
    fields::one_of("`agent`", agent, &fields::AGENTS).map_err(Failure::invalid)?;
    let language = optional(args, "language")?;
    if let Some(language) = language {
        fields::language(language).map_err(Failure::invalid)?;
    }
    let level = args
        .get("level")
        .and_then(Value::as_u64)
        .ok_or_else(|| Failure::invalid("`level` must be a whole number"))?;
    let card = card(args.get("card"))?;

    let projects = store.projects()?;
    let assigned = projects
        .get(project)
        .filter(|p| !p.exported)
        .ok_or_else(|| {
            Failure::new(
                "project_not_assigned",
                "this orchestrator does not manage the project",
            )
        })?;
    let environment = optional(args, "environment")?.unwrap_or(AUTOMATIC);
    if environment != AUTOMATIC && !assigned.environments.iter().any(|e| e == environment) {
        return Err(Failure::invalid(
            "`environment` is not one of the project's environments",
        ));
    }
    let top = (cx.matrix)()?.top_level();
    let level = u32::try_from(level)
        .ok()
        .filter(|l| (1..=top).contains(l))
        .ok_or_else(|| {
            Failure::new("unknown_level", format!("the matrix has levels 1 to {top}"))
        })?;

    let task = Task {
        format: FORMAT,
        id: (cx.new_id)().map_err(Failure::runtime)?,
        title,
        project: project.into(),
        kind: kind.into(),
        instructions: instructions.into(),
        level,
        agent: agent.into(),
        language: language.map(String::from),
        lane: "agent".into(),
        state: State::Waiting,
        waiting_reason: None,
        error: None,
        model: None,
        environment: environment.into(),
        branch: None,
        workspace: None,
        created_at: cx.now.into(),
        started_at: None,
        progress: Progress::default(),
        log: vec![crate::task::Entry {
            at: cx.now.into(),
            message: format!("created by {}", request.actor),
        }],
        result: None,
        attempts: Vec::new(),
        pull_request: None,
        card,
        review: None,
        revision: 0,
        approval: None,
        active: None,
        retried_from: 0,
        not_before: None,
        reviewing: None,
        tested: None,
        accepted: None,
        removal: None,
        test_log: Vec::new(),
        rule: None,
        report: Vec::new(),
    };
    store.save_task(&task)?;
    Ok(json!({ "task": task }))
}

fn approve(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    if store.switches.by_operator_account() {
        return Err(Failure::new(
            "not_permitted",
            "on this environment, only the operator account approves a level: send this request, \
             with `repo` (owner/repo), to `spillway-orchestrator rpc` under that account",
        ));
    }
    request.allow_args(&["task", "level", "by", "reason"])?;
    if request.actor != Actor::Operator {
        return Err(Failure::new(
            "not_permitted",
            "task.approve is for the operator",
        ));
    }
    let mut task = store.task(required(&request.args, "task")?)?;
    if matches!(task.state, State::Done | State::Failed) {
        return Err(Failure::new("invalid_state", "the task is over"));
    }
    let top = (cx.matrix)()?.top_level();
    let Asked { level, by, reason } = Asked::of(request)?;
    if !(1..=top).contains(&level) {
        return Err(Failure::new(
            "unknown_level",
            format!("the matrix has levels 1 to {top}"),
        ));
    }
    let on = store
        .projects()?
        .remove(&task.project)
        .map(|p| p.environments)
        .unwrap_or_default();
    let repo = scheduler::repository_of(cx.environments, &on, &task.project).ok_or_else(|| {
        Failure::runtime(
            "the repository of the task is not known: no environment of its project answers",
        )
    })?;
    let id = journal::approve(cx.journal, cx.time, &task.id, &repo, level, by, reason)
        .map_err(|why| Failure::new("journal_unavailable", why))?;
    task.approval = Some(id);
    task.not_before = None;
    note(&mut task, cx.now, format!("level {level} approved"));
    save(store, &mut task)?;
    Ok(json!({ "task": task }))
}

/// The operator's other answer to a task that waits for the top level: a lower one. Only an
/// explicit request does it, and only downwards; the pick itself never goes down.
fn lower_level(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    request.allow_args(&["task", "level"])?;
    if request.actor != Actor::Operator {
        return Err(Failure::new(
            "not_permitted",
            "task.lower-level is for the operator",
        ));
    }
    let mut task = store.task(required(&request.args, "task")?)?;
    if task.waiting_reason != Some(WaitingReason::Approval) {
        return Err(Failure::new(
            "invalid_state",
            "the task does not wait for an approval",
        ));
    }
    let matrix = (cx.matrix)()?;
    let top = matrix.top_level();
    let level = request
        .args
        .get("level")
        .and_then(Value::as_u64)
        .and_then(|l| u32::try_from(l).ok())
        .ok_or_else(|| Failure::invalid("`level` must be a whole number"))?;
    if level < 1 || level >= task.level || level >= top {
        return Err(Failure::invalid(
            "`level` must be under the level of the task and under the highest one",
        ));
    }
    // Both would send it back to the top level, and the operator would be asked again.
    if matrix.project_is_level_5_by_default(&task.project)
        || matrix.agent_is_level_5_by_default(&task.agent)
    {
        return Err(Failure::new(
            "invalid_state",
            "the project or the agent role uses the highest level by default",
        ));
    }
    let steps = scheduler::failures(&task) / matrix.parameters.max_failures.max(1) as u32;
    if level.saturating_add(steps) >= top {
        return Err(Failure::new(
            "invalid_state",
            "the failures of the task would take it back to the highest level",
        ));
    }
    let from = task.level;
    // It still waits to be started: the next look of the scheduler says for what.
    task.waiting_reason = None;
    task.level = level;
    task.approval = None;
    task.not_before = None;
    note(
        &mut task,
        cx.now,
        format!("level lowered from {from} to {level} by {}", request.actor),
    );
    save(store, &mut task)?;
    Ok(json!({ "task": task }))
}

fn stop(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    request.allow_args(&["task"])?;
    let task = store.task(required(&request.args, "task")?)?;
    task.clone().apply(Change::Fail("stopped".into()))?;
    let mut task = moving::halt(cx, task)?;
    task.apply(Change::Fail("stopped".into()))?;
    note(&mut task, cx.now, format!("stopped by {}", request.actor));
    save(store, &mut task)?;
    Ok(json!({ "task": task }))
}

fn retry(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    request.allow_args(&["task"])?;
    let mut task = store.task(required(&request.args, "task")?)?;
    task.apply(Change::Retry)?;
    task.retried_from = task.attempts.len();
    task.reviewing = None;
    task.not_before = None;
    note(&mut task, cx.now, format!("retried by {}", request.actor));
    save(store, &mut task)?;
    Ok(json!({ "task": task }))
}

fn save(store: &Store, task: &mut Task) -> Result<(), Failure> {
    task.revision += 1;
    store.save_task(task)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activation::Switches;
    use crate::environments::CallError;
    use crate::task::{sample, Attempt};

    struct NoEnvironment;

    impl Environments for NoEnvironment {
        fn call(&self, _: &str, _: &str, _: Value) -> Result<Value, CallError> {
            Err(CallError::Unreachable("none".into()))
        }
    }

    /// `one` and `two` only answer `provider.check` while both are asked; `off` never does.
    #[derive(Default)]
    struct Meeting(std::sync::Mutex<usize>, std::sync::Condvar);

    impl Environments for Meeting {
        fn call(&self, name: &str, command: &str, _: Value) -> Result<Value, CallError> {
            if name == "off" {
                return Err(CallError::Unreachable("none".into()));
            }
            if command == "environment.info" {
                return Ok(json!({"roles": ["dev"]}));
            }
            let mut asked = self.0.lock().unwrap();
            *asked += 1;
            self.1.notify_all();
            let limit = std::time::Duration::from_secs(5);
            let (asked, _) = self
                .1
                .wait_timeout_while(asked, limit, |asked| *asked < 2)
                .unwrap();
            if *asked < 2 {
                return Err(CallError::Unreachable("asked alone".into()));
            }
            let of = format!("{name}-model");
            Ok(json!({"providers": [{"provider": of, "configured": true, "responds": false}]}))
        }
    }

    #[test]
    fn the_providers_of_every_environment_are_asked_at_the_same_time() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            root: dir.path().join("state"),
            switches: Switches::Declared,
        };
        store.prepare().unwrap();
        let project = Project {
            environments: ["two", "off", "one"].map(String::from).into(),
            assigned_at: "2026-12-23T00:00:00Z".into(),
            max_attempts: None,
            session_timeout_seconds: None,
            exported: false,
            stopped_at: None,
        };
        store
            .save_projects(&[("demo".to_string(), project)].into())
            .unwrap();
        let answer = providers(&store, &Meeting::default(), true, None).unwrap();
        let listed = answer["providers"].as_array().unwrap();
        let names: Vec<_> = listed.iter().map(|p| &p["provider"]).collect();
        assert_eq!(names, ["one-model", "two-model"]);
        assert_eq!(answer["unreachable"], json!(["off"]));
    }

    /// Levels 1 to 5, one model each; `demo-top` is at level 5 by default.
    fn matrix() -> Matrix {
        let mut text = String::from("format = 1\n");
        for level in 1..=5 {
            let validation = if level == 5 {
                "validation = true\n"
            } else {
                ""
            };
            text += &format!(
                "[[levels]]\nnumber = {level}\nmeaning = \"m\"\n\
                 [[models]]\nid = \"p/m{level}@1\"\nprovider = \"p\"\naccess = \"free\"\n\
                 level = {level}\n{validation}"
            );
        }
        text += "[projects.demo-top]\ndefault_level_5 = true\n";
        Matrix::parse(&text).unwrap()
    }

    fn waiting() -> Task {
        let mut task = sample();
        task.level = 5;
        task.waiting_reason = Some(WaitingReason::Approval);
        task
    }

    /// The task after `task.lower-level`, or the code of the refusal and the task as kept.
    fn lower(task: Task, level: u32, actor: Actor) -> Result<Task, (String, Box<Task>)> {
        let folder = tempfile::tempdir().unwrap();
        let store = Store {
            root: folder.path().to_path_buf(),
            switches: Switches::Declared,
        };
        std::fs::create_dir(folder.path().join("tasks")).unwrap();
        store.save_task(&task).unwrap();
        let matrix = || Ok(matrix());
        let cx = Context {
            now: "2026-12-26T00:00:00Z",
            time: "2026-12-26T00:00:00Z".parse().unwrap(),
            new_id: &|| Ok("id".into()),
            matrix: &matrix,
            environments: &NoEnvironment,
            journal: &folder.path().join("attempts.jsonl"),
        };
        let request = Request {
            command: "task.lower-level".into(),
            args: json!({ "task": task.id, "level": level })
                .as_object()
                .unwrap()
                .clone(),
            actor,
        };
        let done = mutate(&store, &cx, &request);
        let kept = store.task(&task.id).unwrap();
        match done {
            Ok(_) => Ok(kept),
            Err(e) => Err((e.code.to_string(), Box::new(kept))),
        }
    }

    #[test]
    fn the_operator_lowers_a_task_that_waits_for_the_top_level() {
        let kept = lower(waiting(), 4, Actor::Operator).unwrap();
        assert_eq!(
            (kept.level, kept.waiting_reason, kept.state),
            (4, None, State::Waiting)
        );
        assert_eq!(kept.approval, None);
        assert!(kept.log[0].message.contains("lowered from 5 to 4"));
    }

    #[test]
    fn a_level_is_only_lowered_on_request_and_when_it_changes_something() {
        let refused = |task: Task, level, actor| {
            let before = task.level;
            let (code, kept) = lower(task, level, actor).unwrap_err();
            assert_eq!(kept.level, before);
            code
        };
        assert_eq!(refused(waiting(), 4, Actor::Orchestrator), "not_permitted");
        let mut free = waiting();
        free.waiting_reason = None;
        assert_eq!(refused(free, 4, Actor::Operator), "invalid_state");
        // Never upwards, nor at the top, nor under level 1.
        for level in [0, 5, 6] {
            assert_eq!(
                refused(waiting(), level, Actor::Operator),
                "invalid_request"
            );
        }
        let mut low = waiting();
        low.level = 2;
        assert_eq!(refused(low, 3, Actor::Operator), "invalid_request");
        let mut by_default = waiting();
        by_default.project = "demo-top".into();
        assert_eq!(refused(by_default, 4, Actor::Operator), "invalid_state");
        let mut failed = waiting();
        failed.attempts = vec![
            Attempt {
                number: 1,
                agent: "dev-back".into(),
                model: "p/m4@1".into(),
                level: 4,
                tests: Some("red".into()),
                outcome: Some("done".into()),
                journal_id: None,
                refused: false,
            };
            2
        ];
        assert_eq!(refused(failed.clone(), 4, Actor::Operator), "invalid_state");
        assert_eq!(lower(failed, 3, Actor::Operator).unwrap().level, 3);
    }
}
