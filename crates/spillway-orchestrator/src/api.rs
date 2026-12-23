//! The `rpc` commands. Reads answer from the state files; mutations are for `serve`, the only
//! writer. Every value of a request is untrusted and checked here.

use serde::Serialize;
use serde_json::{json, Map, Value};
use spillway_common::contract::is_dns_label;
use spillway_common::envelope::{CONTRACT_MAX, CONTRACT_MIN};
use spillway_common::request::{Actor, Request};
use spillway_log::fields;
use spillway_routing::{is_project_id, Matrix};

use crate::error::Failure;
use crate::store::{Project, Store};
use crate::task::{Card, Progress, State, Task, FORMAT};

const READS: [&str; 5] = ["version", "status", "task.list", "task.show", "task.log"];
const MUTATIONS: [&str; 2] = ["project.assign", "task.create"];

const MAX_TITLE_CHARS: usize = 200;
const MAX_INSTRUCTIONS_BYTES: usize = 48 * 1024;
const MAX_ENVIRONMENTS: usize = 32;
const AUTOMATIC: &str = "automatic";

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

fn optional<'a>(args: &'a Map<String, Value>, name: &str) -> Result<Option<&'a str>, Failure> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(Failure::invalid(format!("`{name}` must be a string"))),
    }
}

fn required<'a>(args: &'a Map<String, Value>, name: &str) -> Result<&'a str, Failure> {
    optional(args, name)?.ok_or_else(|| Failure::invalid(format!("`{name}` is required")))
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

pub fn read(store: &Store, request: &Request) -> Result<Value, Failure> {
    let args = &request.args;
    match request.command.as_str() {
        "version" => {
            request.allow_args(&[])?;
            Ok(json!(version()))
        }
        "status" => {
            request.allow_args(&[])?;
            status(store)
        }
        "task.list" => {
            request.allow_args(&["project", "state"])?;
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
                .tasks()?
                .iter()
                .filter(|t| project.is_none_or(|p| t.project == p))
                .filter(|t| state.is_none_or(|s| t.state == s))
                .map(summary)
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
        _ => Err(Failure::new("internal", "this command is not a read")),
    }
}

fn status(store: &Store) -> Result<Value, Failure> {
    let since = store.running_since()?;
    let projects: Vec<_> = store
        .projects()?
        .into_iter()
        .map(|(name, p)| {
            json!({"project": name, "environments": p.environments, "assigned_at": p.assigned_at})
        })
        .collect();
    let tasks = store.tasks()?;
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
    }))
}

/// What a mutation takes from the machine.
pub struct Context<'a> {
    pub now: &'a str,
    pub new_id: &'a dyn Fn() -> Result<String, String>,
    /// The operator's matrix, as it is now.
    pub matrix: &'a dyn Fn() -> Result<Matrix, Failure>,
}

/// Run a mutation. Only `serve` calls this: there is one writer.
pub fn mutate(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    match request.command.as_str() {
        "project.assign" => assign(store, cx, request),
        "task.create" => create(store, cx, request),
        _ => Err(Failure::new("internal", "this command is not a mutation")),
    }
}

fn assign(store: &Store, cx: &Context, request: &Request) -> Result<Value, Failure> {
    request.allow_args(&["project", "environments"])?;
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
    let mut projects = store.projects()?;
    if projects.contains_key(project) {
        return Err(Failure::new(
            "project_already_assigned",
            "this orchestrator already manages the project",
        ));
    }
    let assigned = Project {
        environments,
        assigned_at: cx.now.into(),
    };
    projects.insert(project.into(), assigned.clone());
    store.save_projects(&projects)?;
    Ok(
        json!({"project": project, "environments": assigned.environments,
              "assigned_at": assigned.assigned_at}),
    )
}

fn card(value: Option<&Value>) -> Result<Option<Card>, Failure> {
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
    let assigned = projects.get(project).ok_or_else(|| {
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
    };
    store.save_task(&task)?;
    Ok(json!({ "task": task }))
}
