//! Which projects a request of a remote orchestrator is about, and whether its key covers them.

use std::fs;

use serde_json::{json, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::request::Request;

use super::{context, project, rule_run, Context, Events};
use crate::machine::Machine;
use crate::settings::Settings;

fn refused() -> ContractError {
    ContractError::new(
        ErrorCode::NotPermitted,
        "this key does not cover this project: it is not named in its line of authorized_keys",
    )
}

fn text<'a>(request: &'a Request, name: &str) -> Result<&'a str, ContractError> {
    request
        .args
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ContractError::invalid(format!("`{name}` is required")))
}

/// The project of an earlier run of a rule.
fn of_run(context: &Context<'_>, id: &str) -> Result<Option<String>, ContractError> {
    let file = rule_run::project_file(context, id)?;
    match fs::read_to_string(file) {
        Ok(id) => Ok(Some(id)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(refused()),
    }
}

/// The projects a request is about. A command that is not listed here is refused.
fn concerned(context: &Context<'_>, request: &Request) -> Result<Vec<String>, ContractError> {
    let named = |name: &str| {
        // The same lookup as the command. Its error would name other projects.
        project::resolve(&context.root, text(request, name)?)
            .map(|p| p.id)
            .map_err(|_| refused())
    };
    match request.command.as_str() {
        "environment.info" | "provider.check" | "repo.list" | "workspace.list" => Ok(Vec::new()),
        "workspace.up" => Ok(vec![named("repo")?]),
        "project.definition" | "project.refs" => Ok(vec![named("project")?]),
        "rule.start" => {
            let mut projects = vec![named("project")?];
            // An id already used answers with that run.
            projects.extend(of_run(context, text(request, "id")?)?);
            Ok(projects)
        }
        // No such run: the command says so.
        "rule.show" => Ok(of_run(context, text(request, "id")?)?.into_iter().collect()),
        "agent.logs"
        | "agent.show"
        | "agent.start"
        | "agent.stop"
        | "workspace.changes"
        | "workspace.down"
        | "workspace.tests-show"
        | "workspace.tests-start" => Ok(vec![context.store.load(text(request, "slug")?)?.project]),
        _ => Err(refused()),
    }
}

/// The projects of this environment that `names` designate: `<project>`, if only one has this
/// name, or `<group>/<project>`.
pub struct Covered(Vec<String>);

impl Covered {
    /// Refused if the request is about a project that `names` do not designate.
    pub fn check(
        machine: &Machine,
        settings: Settings,
        names: &[String],
        request: &Request,
    ) -> Result<Self, ContractError> {
        let events = Events::new(false);
        let context = context(machine, settings, &events)?;
        let covered = Self(
            names
                .iter()
                .filter_map(|name| project::resolve(&context.root, name).ok())
                .map(|p| p.id)
                .collect(),
        );
        if concerned(&context, request)?
            .iter()
            .all(|id| covered.0.contains(id))
        {
            Ok(covered)
        } else {
            Err(refused())
        }
    }

    /// The answer without what it lists of the other projects.
    pub fn only(&self, mut answer: Value) -> Value {
        for list in ["repositories", "workspaces"] {
            if let Some(Value::Array(entries)) = answer.get_mut(list) {
                entries.retain(|e| self.0.iter().any(|id| e["project"] == json!(id)));
            }
        }
        answer
    }
}
