//! What a project's definition at the base branch changes in the scheduling: which agents are
//! active, the default language, and whether the Spillway version it pins lets this
//! orchestrator assign its tasks. Read with `project.definition`.

use serde_json::{json, Value};
use spillway_common::repository::IsolationRequired;
use spillway_project::catalog;
use spillway_project::definition::RULES_PATH;

use super::Scheduler;
use crate::environments::CallError;

#[derive(Debug, Default)]
pub(super) struct Definition {
    pub language: Option<String>,
    /// `None`: no definition file, nothing is turned off.
    agents: Option<Vec<String>>,
    /// Why no task of the project can be assigned: the catalogue of this orchestrator is not
    /// known to be the project's.
    pub hold: Option<String>,
    pub commit: Option<String>,
    /// The rules file, and whether the answer says anything of it.
    pub rules: Option<String>,
    pub knows_rules: bool,
    /// The rules file is there and cannot be given.
    pub rules_omitted: bool,
    pub items: Option<Vec<catalog::Item>>,
    /// Its agents run in a sandbox or a container.
    isolated: bool,
}

impl Definition {
    pub fn active(&self, agent: &str) -> bool {
        self.agents
            .as_ref()
            .is_none_or(|a| a.iter().any(|k| k == agent))
    }

    /// Why no agent of the project may start there, asked before anything is recorded:
    /// `spillway-env` refuses it too. An environment that does not tell counts as a shared one.
    pub fn exposed(
        &self,
        project: &str,
        required: Option<IsolationRequired>,
        top_level: bool,
    ) -> Option<String> {
        let required = required.unwrap_or(IsolationRequired::TopLevel);
        (!self.isolated && required.applies(top_level)).then(|| required.refusal(project))
    }
}

pub(super) fn read(
    scheduler: &Scheduler<'_>,
    environment: &str,
    repository: &str,
    base: &str,
    fetch: bool,
) -> Result<Definition, String> {
    let mut args = json!({"project": repository, "base": base});
    if fetch {
        args["fetch"] = true.into();
    }
    let answer = scheduler
        .call(environment, "project.definition", args)
        .map_err(|e| match e {
            CallError::Unreachable(why) => format!("no answer: {why}"),
            CallError::Refused(e) => format!("{}: {}", e.code, e.message),
        })?;
    let known = Definition {
        hold: pin_hold(&answer, environment, spillway_common::version()),
        commit: answer["commit"].as_str().map(String::from),
        rules: answer["rules"].as_str().map(String::from),
        knows_rules: answer.get("rules").is_some(),
        rules_omitted: answer["omitted"]
            .as_array()
            .is_some_and(|o| o.iter().any(|path| path == RULES_PATH)),
        ..Definition::default()
    };
    let Some(text) = answer["definition"].as_str() else {
        return Ok(known);
    };
    let table: toml::Table = text
        .parse()
        .map_err(|_| "the project definition is not valid TOML".to_string())?;
    let value = serde_json::to_value(table).map_err(|e| e.to_string())?;
    let language = value["languages"][0]
        .as_str()
        .filter(|l| spillway_log::fields::language(l).is_ok())
        .map(String::from);
    let items = catalog::deduce(&value);
    let agents = items
        .iter()
        .filter(|item| item.active)
        .map(|item| item.key.to_string())
        .collect::<Vec<_>>();
    Ok(Definition {
        language,
        isolated: matches!(
            value["agents"]["isolation"].as_str(),
            Some("sandbox" | "container")
        ),
        agents: Some(agents),
        items: Some(items),
        ..known
    })
}

/// No lock file: the project pins nothing. Anything else that is not exactly `own` holds its
/// tasks, an answer that says nothing of the lock included.
fn pin_hold(answer: &Value, environment: &str, own: &str) -> Option<String> {
    match answer.get("lock") {
        Some(Value::Null) => None,
        Some(lock) => match lock["version"].as_str() {
            Some(pinned) if pinned == own => None,
            Some(pinned) => Some(format!(
                "the project pins Spillway {pinned}, this orchestrator is {own}: install \
                 Spillway {pinned} where the orchestrator runs"
            )),
            None => Some(
                "the Spillway version pinned in .spillway/lock.toml cannot be read at the base \
                 branch: restore the file there"
                    .into(),
            ),
        },
        None => Some(format!(
            "{environment} does not tell which Spillway version the project pins: update \
             spillway-env there to {own}"
        )),
    }
}
